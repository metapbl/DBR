//! 실시간 기록 파일 저장과 완료 전환 (원본 【6-35】~【6-39】).
//!
//! 자동 저장 한 번 = [`Recorder::rollover`] 뒤 [`Recorder::save`]. 기록 중지·창 닫기 때의 마지막 저장은 `save`만 (원본 【6-37】).
//! 완료 전환으로 생긴 `_완료` 파일은 [`spawn_analysis`]로 별도 스레드에서 분석한다 (원본 【6-38-1】).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

use chrono::{NaiveDate, NaiveDateTime};

use crate::analyze::{AnalyzeError, RouteRules, analyze_day_file};
use crate::day::{business_day, business_day_of, done_path, live_name};
use crate::xlsx::{Record, Source, write_live};

#[derive(Debug)]
pub enum SaveError {
    /// 임시 파일 쓰기 실패
    Write(rust_xlsxwriter::XlsxError),
    /// 실시간 파일로 바꾸지 못함 — 보통 엑셀로 열려 있음 (원본 `PermissionError`)
    Locked(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Write(e) => write!(f, "저장 오류: {e}"),
            Self::Locked(_) => write!(f, "엑셀 파일이 열려 있어 저장을 건너뜁니다."),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Write(e) => Some(e),
            Self::Locked(e) => Some(e),
        }
    }
}

/// 기록과 실시간 파일. 기록은 저장에 실패해도 메모리에 남아 다음 저장 때 함께 쓴다 (D047).
#[derive(Debug)]
pub struct Recorder {
    dir: PathBuf,
    live: PathBuf,
    records: Vec<Record>,
    /// 도착 누락 관찰 (D093), 기록과 같은 영업일 규칙
    observed: Vec<Record>,
    /// 완료 파일로 넘긴 영업일
    completed: HashSet<NaiveDate>,
    saved: usize,
    /// 출처 시트 (옵션을 끄면 `None`, 다음 저장부터 반영)
    pub source: Option<Source>,
}

impl Recorder {
    /// `dir`에 `now` 시각 이름의 실시간 파일로 기록을 시작한다. 파일은 첫 저장 때 생긴다.
    #[must_use]
    pub fn new(dir: &Path, now: NaiveDateTime, source: Option<Source>) -> Self {
        Self {
            dir: dir.to_owned(),
            live: dir.join(live_name(now)),
            records: Vec::new(),
            observed: Vec::new(),
            completed: HashSet::new(),
            saved: 0,
            source,
        }
    }

    #[must_use]
    pub fn live_path(&self) -> &Path {
        &self.live
    }

    #[must_use]
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn push(&mut self, record: Record) {
        self.records.push(record);
    }

    pub fn push_observed(&mut self, record: Record) {
        self.observed.push(record);
    }

    fn count(&self) -> usize {
        self.records.len() + self.observed.len()
    }

    /// 아직 파일에 쓰지 않은 기록이 있다 (원본 `_saved_record_count` 비교).
    #[must_use]
    pub fn unsaved(&self) -> bool {
        self.saved != self.count()
    }

    /// 지난 영업일 기록이 있으면 실시간 파일에 지난 영업일 기록·도착 누락만 다시 써서 `_완료`로 이름을 바꾸고
    /// 새 실시간 파일로 넘어간다 (원본 【6-38】은 이름만 바꾼다).
    /// 바꾼 완료 파일 경로를 돌려준다. 이어서 [`save`](Self::save)를 불러 새 실시간 파일을 만든다.
    ///
    /// 첫 저장이 모두 실패해 실시간 파일이 없으면 지난 영업일 기록만으로 완료 파일을 쓴다 (원본은 이때 기록을 버린다).
    ///
    /// # Errors
    /// 이름 바꾸기·쓰기 실패(파일 사용 중 등). 아무것도 바꾸지 않으므로 다음 저장 때 다시 시도한다 (D047).
    pub fn rollover(&mut self, now: NaiveDateTime) -> io::Result<Option<PathBuf>> {
        let today = business_day_of(now);
        let new: BTreeSet<NaiveDate> = self
            .records
            .iter()
            .chain(&self.observed)
            .filter_map(|r| business_day(&r.time))
            .filter(|d| *d != today && !self.completed.contains(d))
            .collect();
        let Some(&last) = new.last() else {
            return Ok(None);
        };
        // 원본처럼 마지막 날짜 이름 하나로 봉인 (같은 이름이 있으면 _완료_n, 덮어쓰지 않음)
        let done = done_path(&self.dir, last);
        let past = |r: &&Record| business_day(&r.time).is_some_and(|d| new.contains(&d));
        let records: Vec<&Record> = self.records.iter().filter(past).collect();
        let observed: Vec<&Record> = self.observed.iter().filter(past).collect();
        // 지난 영업일 것만 쓴다: 이번 갱신에서 닫힌 도착 누락(03:00 전 시각)도 아직 파일에 없을 수 있다 (D093)
        let dest = if self.live.exists() {
            &self.live
        } else {
            &done
        };
        self.write(&records, &observed, now, dest)
            .map_err(|e| match e {
                SaveError::Write(x) => io::Error::other(x),
                SaveError::Locked(e) => e,
            })?;
        if dest == &self.live {
            fs::rename(&self.live, &done)?;
        }
        self.completed.extend(new);
        let completed = &self.completed;
        let keep = |r: &Record| business_day(&r.time).is_none_or(|d| !completed.contains(&d));
        self.records.retain(keep);
        self.observed.retain(keep);
        self.live = self.dir.join(live_name(now));
        self.saved = usize::MAX; // 새 실시간 파일은 기록이 없어도 만든다 (원본: 빈 오늘 시트)
        Ok(Some(done))
    }

    /// 기록을 영업일별 시트로 실시간 파일에 쓴다 (원본 【6-39】). 임시 이름에 쓴 뒤 바꾼다 (D014).
    /// 기록이 없으면 오늘 영업일 이름의 빈 시트를 쓴다.
    ///
    /// # Errors
    /// 쓰기 실패, 또는 실시간 파일이 열려 있어 바꾸지 못함. 기록은 남아 다음 저장 때 함께 쓴다.
    pub fn save(&mut self, now: NaiveDateTime) -> Result<(), SaveError> {
        let records: Vec<&Record> = self.records.iter().collect();
        let observed: Vec<&Record> = self.observed.iter().collect();
        self.write(&records, &observed, now, &self.live)?;
        self.saved = self.count();
        Ok(())
    }

    /// 기록을 영업일별 시트로 `dest`에 쓴다: 임시 이름에 쓴 뒤 바꾼다.
    fn write(
        &self,
        records: &[&Record],
        observed: &[&Record],
        now: NaiveDateTime,
        dest: &Path,
    ) -> Result<(), SaveError> {
        let mut groups: BTreeMap<String, Vec<&Record>> = BTreeMap::new();
        for &r in records {
            // 시각 형식이 틀리면 원본처럼 "Unknown" 시트 (숫자로 시작하는 날짜 뒤에 온다)
            let name =
                business_day(&r.time).map_or_else(|| "Unknown".to_owned(), |d| d.to_string());
            groups.entry(name).or_default().push(r);
        }
        if groups.is_empty() {
            groups.insert(business_day_of(now).to_string(), Vec::new());
        }
        let sheets: Vec<_> = groups.into_iter().collect();
        let name = dest.file_name().unwrap_or_default().to_string_lossy();
        let tmp = self.dir.join(format!("~저장중_{name}"));
        let result = write_live(&sheets, observed, self.source.as_ref(), &tmp)
            .map_err(SaveError::Write)
            .and_then(|()| fs::rename(&tmp, dest).map_err(SaveError::Locked));
        if result.is_err() {
            // 임시 파일이 안 생겼을 수도 있다
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

/// 완료 파일을 별도 스레드에서 분석해 `_분석완료`를 만든다 (원본 【6-38-1】). 실패해도 완료 파일은 남는다.
/// 프로그램을 닫을 때 끝나기를 기다리려면 돌려준 핸들을 `join`한다 (원본은 데몬이 아닌 스레드).
#[must_use]
pub fn spawn_analysis(
    done: PathBuf,
    rules: RouteRules,
    source: Option<Source>,
) -> JoinHandle<Result<(PathBuf, usize), AnalyzeError>> {
    thread::spawn(move || analyze_day_file(&done, &rules, source.as_ref()))
}
