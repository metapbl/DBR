//! 하루 기록 분석: 차량 분류·정렬·불법 횟수와 노선별 시트의 셀 값·수식
//! (원본 【5-A】 = 대진여객운행분석기 v2.4 `process_excel`, `format_route_sheet`, `classify_car`).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::NaiveDateTime;

use crate::day::analysis_paths;
use crate::xlsx::{DATA_COLS, ReadError, Record, Source, read_done, write_analysis};

/// 노선 → (하루 운행 횟수, 교대 회차 0=없음). ini `[route_rules]`와 같은 값. 없는 노선은 불법 판정을 하지 않는다.
pub type RouteRules = HashMap<String, (usize, usize)>;

/// 시트 한 칸. 수식은 앞의 `=` 없이.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Text(String),
    Formula(String),
}

/// 노선 탭 하나.
#[derive(Debug)]
pub struct RouteSheet {
    /// 시트 이름 (노선 이름 앞 31자)
    pub name: String,
    /// 정렬된 기록 (2행부터)
    pub rows: Vec<Record>,
    /// 교대가 되는 차량 내 행 번호 (교대 회차×2+1)
    pub limit: Option<usize>,
    /// 불법 판정(H열)을 하는가 — 운행 횟수 기준이 있는 노선
    pub judge: bool,
    /// 바퀴 수 미달 차량번호
    pub short_cars: HashSet<String>,
}

#[derive(Debug)]
pub struct Analysis {
    /// 노선 탭 순서대로
    pub sheets: Vec<RouteSheet>,
    pub illegal: usize,
}

#[derive(Debug)]
pub enum AnalyzeError {
    BadTime(String),
    Empty,
    Read(ReadError),
    Write(rust_xlsxwriter::XlsxError),
    Rename(io::Error),
    /// `_분석완료`가 이미 있음 (덮어쓰지 않는다, D014)
    Exists(PathBuf),
}

impl fmt::Display for AnalyzeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadTime(t) => write!(f, "데이터시각을 읽지 못했습니다: {t}"),
            Self::Empty => write!(
                f,
                "원본 엑셀에 정해진 조건에 맞는 데이터가 한 건도 없습니다."
            ),
            Self::Read(e) => e.fmt(f),
            Self::Write(e) => write!(f, "분석 파일을 쓰지 못했습니다: {e}"),
            Self::Rename(e) => write!(f, "분석 파일 이름을 바꾸지 못했습니다: {e}"),
            Self::Exists(p) => write!(f, "이미 있는 파일이라 덮어쓰지 않습니다: {}", p.display()),
        }
    }
}

impl std::error::Error for AnalyzeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) => Some(e),
            Self::Write(e) => Some(e),
            Self::Rename(e) => Some(e),
            Self::BadTime(_) | Self::Empty | Self::Exists(_) => None,
        }
    }
}

impl From<ReadError> for AnalyzeError {
    fn from(e: ReadError) -> Self {
        Self::Read(e)
    }
}

impl From<rust_xlsxwriter::XlsxError> for AnalyzeError {
    fn from(e: rust_xlsxwriter::XlsxError) -> Self {
        Self::Write(e)
    }
}

/// `_완료` 파일을 분석해 옆에 `_분석완료` 파일을 만든다 (원본 【5-A】 `_start_day_analysis`의 분석 부분).
/// `~분석중_` 임시 파일에 다 쓴 뒤 이름을 바꾸고, 실패하면 임시 파일을 지운다. `_완료`는 읽기만 한다.
/// 반환: (`_분석완료` 경로, 불법 횟수).
///
/// # Errors
/// 읽기·분석·쓰기·이름 바꾸기 실패, `_분석완료`가 이미 있으면 `Exists`.
pub fn analyze_day_file(
    done: &Path,
    rules: &RouteRules,
    source: Option<&Source>,
) -> Result<(PathBuf, usize), AnalyzeError> {
    let (out, tmp) = analysis_paths(done);
    if out.exists() {
        return Err(AnalyzeError::Exists(out));
    }
    let result = (|| {
        let (records, widths) = read_done(done)?;
        let analysis = analyze(records, rules)?;
        write_analysis(&analysis, &widths, source, &tmp)?;
        fs::rename(&tmp, &out).map_err(AnalyzeError::Rename)?;
        Ok(analysis.illegal)
    })();
    if result.is_err() {
        // 임시 파일이 아직 안 생겼을 수도 있다 (원본도 지우기 실패는 무시)
        let _ = fs::remove_file(&tmp);
    }
    result.map(|illegal| (out, illegal))
}

struct Car {
    count: usize,
    starts: usize,
    first: NaiveDateTime,
}

/// 기록을 분석한다. 기준을 넘거나 시작/종료 짝이 안 맞는 차량은 빼고, 기준에 못 미친 차량은 "바퀴 수 미달"로 남긴다.
///
/// # Errors
/// 데이터시각 형식이 틀리면 `BadTime`, 남는 기록이 없으면 `Empty`.
pub fn analyze(records: Vec<Record>, rules: &RouteRules) -> Result<Analysis, AnalyzeError> {
    let trip = |route: &str| rules.get(route).map(|&(t, _)| (t * 2, t));
    let limit = |route: &str| {
        rules
            .get(route)
            .and_then(|&(_, s)| (s != 0).then_some(s * 2 + 1))
    };

    let mut rows = records
        .into_iter()
        .filter(|r| !r.time.is_empty() && !r.route.is_empty() && !r.car.is_empty())
        .map(|r| {
            // shortcut: "YYYY-MM-DD HH:MM:SS"만 읽는다(pandas to_datetime은 더 너그럽다). 기록 프로그램이 이 형식으로 쓴다.
            match NaiveDateTime::parse_from_str(&r.time, "%Y-%m-%d %H:%M:%S") {
                Ok(t) => Ok((t, r)),
                Err(_) => Err(AnalyzeError::BadTime(r.time)),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut cars: HashMap<String, HashMap<String, Car>> = HashMap::new();
    for (t, r) in &rows {
        let c = cars
            .entry(r.route.clone())
            .or_default()
            .entry(r.car.clone())
            .or_insert(Car {
                count: 0,
                starts: 0,
                first: *t,
            });
        c.count += 1;
        c.starts += usize::from(r.kind == "운행시작");
        c.first = c.first.min(*t);
    }
    let car = |r: &Record| &cars[&r.route][&r.car];
    let is_short = |r: &Record| trip(&r.route).is_some_and(|(n, _)| car(r).count < n);

    rows.retain(|(_, r)| {
        let c = car(r);
        trip(&r.route).is_none_or(|(n, s)| c.count < n || (c.count == n && c.starts == s))
    });
    if rows.is_empty() {
        return Err(AnalyzeError::Empty);
    }
    // 노선 안에서 첫 운행이 빠른 차량부터, 차량 안에서는 시각순 (안정 정렬: 같은 값은 원래 순서)
    rows.sort_by(|(ta, a), (tb, b)| {
        (&a.route, car(a).first, &a.car, ta).cmp(&(&b.route, car(b).first, &b.car, tb))
    });

    let mut illegal = 0;
    for g in rows.chunk_by(|(_, a), (_, b)| a.route == b.route && a.car == b.car) {
        let r = &g[0].1;
        if trip(&r.route).is_none() || is_short(r) {
            continue;
        }
        let n = g.len();
        let lim = limit(&r.route);
        let gaps: Vec<Option<i64>> = (0..n)
            .map(|k| {
                (k + 1 < n && lim != Some(k + 2)).then(|| (g[k + 1].0 - g[k].0).num_seconds() / 60)
            })
            .collect();
        for k in 0..n {
            if let (true, Some(gap)) = (g[k].1.kind == "운행종료", gaps[k]) {
                let prev = if k > 0 { gaps[k - 1].unwrap_or(0) } else { 0 };
                if (prev < 120 && gap < 10)
                    || ((120..240).contains(&prev) && gap < 15)
                    || (prev >= 240 && gap < 30)
                {
                    illegal += 1;
                }
            }
        }
    }

    let mut sheets: Vec<RouteSheet> = rows
        .chunk_by(|(_, a), (_, b)| a.route == b.route)
        .map(|g| {
            let name: String = g[0].1.route.chars().take(31).collect();
            // 원본은 시트 이름으로 기준·미달 차량을 찾는다
            let short_cars = cars.get(&name).map_or_else(HashSet::new, |cs| {
                cs.iter()
                    .filter(|(_, c)| trip(&name).is_some_and(|(n, _)| c.count < n))
                    .map(|(k, _)| k.clone())
                    .collect()
            });
            RouteSheet {
                limit: limit(&name),
                judge: trip(&name).is_some(),
                short_cars,
                rows: g.iter().map(|(_, r)| r.clone()).collect(),
                name,
            }
        })
        .collect();
    sheets.sort_by_cached_key(|s| route_sort_key(&s.name));
    Ok(Analysis { sheets, illegal })
}

/// 노선 탭 순서: 앞자리 숫자 크기순(110A → 143 → 1020 …), 숫자가 없으면 뒤로.
fn route_sort_key(route: &str) -> (bool, u64, String) {
    let digits = route.len() - route.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let num = route[..digits].parse().unwrap_or(u64::MAX);
    (
        digits == 0,
        if digits == 0 { 0 } else { num },
        route.to_owned(),
    )
}

impl RouteSheet {
    /// 1행(머리글)부터 모든 행의 A~H(판정 없으면 A~G) 칸.
    #[must_use]
    pub fn cells(&self) -> Vec<Vec<Cell>> {
        let text = |s: &str| {
            if s.is_empty() {
                Cell::Empty
            } else {
                Cell::Text(s.to_owned())
            }
        };
        let max_r = self.rows.len() + 1;
        let mut header: Vec<Cell> = DATA_COLS
            .iter()
            .chain(&["운행/휴식", "시간(분)"])
            .map(|h| text(h))
            .collect();
        if self.judge {
            header.push(Cell::Formula(format!(
                r#""불법 : " & COUNTIF(H2:H{max_r}, "불법")"#
            )));
        }
        let mut out = vec![header];
        for (idx, r) in self.rows.iter().enumerate() {
            let (i, next, prev) = (idx + 2, idx + 3, idx + 1);
            let last_of_car = self.rows.get(idx + 1).is_none_or(|x| x.car != r.car);
            let mut row: Vec<Cell> = [&r.time, &r.kind, &r.stop, &r.route, &r.car]
                .map(|v| text(v))
                .into();
            if self.short_cars.contains(&r.car) {
                row.push(Cell::Formula(format!(
                    r#"IF(G{i}="바퀴 수 미달", "", IF(B{i}="운행시작", "운행시간", IF(B{i}="운행종료", "휴식시간", "")))"#
                )));
                row.push(if last_of_car {
                    text("바퀴 수 미달")
                } else {
                    Cell::Formula(format!("INT((A{next}-A{i})*1440)"))
                });
                if self.judge {
                    row.push(Cell::Empty);
                }
            } else {
                row.push(Cell::Formula(format!(
                    r#"IF(OR(G{i}="교대", G{i}="운행 끝"), "", IF(B{i}="운행시작", "운행시간", IF(B{i}="운행종료", "휴식시간", "")))"#
                )));
                row.push(if i < max_r {
                    let gap = format!(r#"IF(E{next}<>E{i}, "운행 끝", INT((A{next}-A{i})*1440))"#);
                    Cell::Formula(match self.limit {
                        Some(l) => {
                            format!(r#"IF(COUNTIF($E$2:E{next}, E{next})={l}, "교대", {gap})"#)
                        }
                        None => gap,
                    })
                } else {
                    text("운행 끝")
                });
                if self.judge {
                    row.push(Cell::Formula(format!(
                        r#"IF(B{i}<>"운행종료", "", IF(OR(G{i}="", G{i}="교대", G{i}="운행 끝"), "", IF(OR(AND(N(G{prev}) < 120, G{i} < 10), AND(N(G{prev}) >= 120, N(G{prev}) < 240, G{i} < 15), AND(N(G{prev}) >= 240, G{i} < 30)), "불법", "정상")))"#
                    )));
                }
            }
            out.push(row);
        }
        out
    }
}
