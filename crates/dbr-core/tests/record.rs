//! 실시간 저장·완료 전환이 파이썬판 v1.60(`fixtures/live/`, `tools/make_live_golden.py`로 생성)과 같은지(완료 파일은 한 파일, D092), 잠금·덮어쓰기 처리.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use calamine::{Data, FillPattern, Reader, Xlsx, open_workbook};
use chrono::NaiveDateTime;
use dbr_core::analyze::RouteRules;
use dbr_core::record::{Recorder, reanalyze};
use dbr_core::xlsx::{
    CRITERIA_SHEET, INFO_SHEET, Record, SOURCE_SHEET, Source, column_widths, read_done,
};

/// `tools/make_live_golden.py`의 `RECORDS`와 같다.
const RECORDS: [[&str; 5]; 4] = [
    [
        "2026-12-08 04:10:05",
        "운행시작",
        "정릉산장아파트 (08161)",
        "143",
        "서울74사1967",
    ],
    [
        "2026-12-08 22:30:00",
        "운행종료",
        "대진여객차고지 (08344)",
        "143",
        "서울74사1967",
    ],
    [
        "2026-12-09 02:59:59",
        "운행종료",
        "대진여객차고지 (08344)",
        "1113",
        "서울74사2001",
    ],
    [
        "2026-12-09 03:00:00",
        "운행시작",
        "정릉북한산국립공원입구 (08160)",
        "110A고려대",
        "서울74사2068",
    ],
];

fn record(r: [&str; 5]) -> Record {
    let [time, kind, stop, route, car] = r.map(str::to_owned);
    Record {
        time,
        kind,
        stop,
        route,
        car,
    }
}

fn source() -> Source {
    Source {
        routes: ["110A고려대", "143", "1113"].map(str::to_owned).to_vec(),
    }
}

fn at(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").expect("시각")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dbr-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("임시 폴더");
    dir
}

/// 시트마다 (이름, 칸 글자들, 열 폭, 첫 행 서식(굵게·채움색)). 빈 칸과 빈 문자열은 같게 본다.
type Sheets = Vec<(
    String,
    Vec<Vec<String>>,
    Vec<(u16, f64)>,
    Vec<(bool, Option<u32>)>,
)>;

fn sheets(path: &Path) -> Sheets {
    let mut wb: Xlsx<_> = open_workbook(path).expect("엑셀 열기");
    wb.sheet_names()
        .into_iter()
        .map(|name| {
            let range = wb.worksheet_range(&name).expect("시트");
            let cells = range
                .rows()
                .map(|row| row.iter().map(Data::to_string).collect())
                .collect();
            let widths = column_widths(path, &name).expect("열 폭");
            let styles = wb.worksheet_style(&name).expect("서식");
            let header = (0..5)
                .map(|c| {
                    let s = styles.get((0, c));
                    let bold = s
                        .and_then(|s| s.font.as_ref())
                        .is_some_and(calamine::Font::is_bold);
                    let fill = s
                        .and_then(|s| s.fill.as_ref())
                        .filter(|f| f.pattern == FillPattern::Solid)
                        .and_then(calamine::Fill::get_color)
                        .map(|c| c.to_argb() & 0x00FF_FFFF);
                    (bold, fill)
                })
                .collect();
            (name, cells, widths, header)
        })
        .collect()
}

/// 파이썬판 실시간 파일에서 부르지 않는 서비스 두 개(이름·주소 네 줄, D142)와 `수집 프로그램` 줄(D146)을 뺀 것
fn python_live(name: &str) -> Sheets {
    let mut all = sheets(&fixture(name));
    assert_eq!(all[0].0, SOURCE_SHEET);
    let rows = &mut all[0].1;
    let before = rows.len();
    rows.retain(|r| {
        !r[1].contains("15000314") && !r[1].contains("15000303") && r[0] != "수집 프로그램"
    });
    assert_eq!(before - rows.len(), 5);
    all
}

fn names(path: &Path) -> Vec<String> {
    sheets(path).into_iter().map(|(n, ..)| n).collect()
}

#[test]
fn record_live_file_matches_python() {
    let dir = temp_dir("record-live");
    let mut rec = Recorder::new(&dir, at("2026-12-09 03:30:00"), Some(source()));
    for r in RECORDS {
        rec.push(record(r));
    }
    assert!(rec.unsaved());
    rec.save(at("2026-12-09 03:30:00")).unwrap();
    assert!(!rec.unsaved());
    assert_eq!(
        rec.live_path(),
        dir.join("대진여객운행기록_20261209_033000.xlsx")
    );
    // 02:59:59는 전날(12-08) 시트, 03:00:00은 그날 시트
    assert_eq!(sheets(rec.live_path()), python_live("live/live.xlsx"));
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "임시 파일이 남으면 안 된다"
    );
}

#[test]
fn record_rollover_matches_python() {
    let dir = temp_dir("record-rollover");
    let mut rec = Recorder::new(&dir, at("2026-12-09 10:00:00"), Some(source()));
    for r in &RECORDS[..3] {
        rec.push(record(*r));
    }
    rec.save(at("2026-12-09 10:00:00")).unwrap();

    let done = rec
        .rollover(at("2026-12-09 10:00:05"), &RouteRules::new())
        .unwrap()
        .unwrap()
        .path;
    assert_eq!(done, dir.join("대진여객운행기록_20261208_완료.xlsx"));
    assert_eq!(rec.records(), &[] as &[Record]);
    assert!(rec.unsaved(), "넘긴 뒤 새 실시간 파일을 만들어야 한다");
    rec.save(at("2026-12-09 10:00:05")).unwrap();
    assert_eq!(
        rec.live_path(),
        dir.join("대진여객운행기록_20261209_100005.xlsx")
    );
    // 원자료 탭은 파이썬판 완료 파일의 날짜 시트와 같고 이름만 다르다, 앞에 노선 분석 탭·맨 뒤 출처와 판정 기준 (D092, D135)
    let mut got = sheets(&done);
    let tabs: Vec<&str> = got.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(
        tabs,
        ["143", "1113", "2026-12-08 전체데이터(시간순)", INFO_SHEET]
    );
    let mut raw = got.remove(2);
    raw.0 = "2026-12-08".into();
    assert_eq!(raw, sheets(&fixture("live/done.xlsx"))[1]);
    assert_eq!(sheets(rec.live_path()), python_live("live/live_empty.xlsx"));
    assert!(
        rec.rollover(at("2026-12-09 10:00:10"), &RouteRules::new())
            .unwrap()
            .is_none()
    );
}

#[test]
fn record_rollover_never_overwrites_done() {
    let dir = temp_dir("record-exists");
    let old = dir.join("대진여객운행기록_20261208_완료.xlsx");
    fs::write(&old, b"old").unwrap();
    let mut rec = Recorder::new(&dir, at("2026-12-09 10:00:00"), None);
    rec.push(record(RECORDS[0]));
    rec.save(at("2026-12-09 10:00:00")).unwrap();
    let done = rec
        .rollover(at("2026-12-09 10:00:05"), &RouteRules::new())
        .unwrap()
        .unwrap()
        .path;
    assert_eq!(done, dir.join("대진여객운행기록_20261208_완료_1.xlsx"));
    assert_eq!(fs::read(&old).unwrap(), b"old");
}

#[test]
fn record_rollover_without_live_file_keeps_past_days_only() {
    // 첫 저장이 모두 실패해 실시간 파일이 없는 채로 날짜가 바뀜
    let dir = temp_dir("record-no-live");
    let mut rec = Recorder::new(&dir, at("2026-12-09 02:50:00"), None);
    for r in RECORDS {
        rec.push(record(r));
    }
    let done = rec
        .rollover(at("2026-12-09 10:00:00"), &RouteRules::new())
        .unwrap()
        .unwrap()
        .path;
    assert_eq!(done, dir.join("대진여객운행기록_20261208_완료.xlsx"));
    assert!(names(&done).contains(&"2026-12-08 전체데이터(시간순)".to_owned()));
    assert_eq!(rec.records(), [record(RECORDS[3])]);
    rec.save(at("2026-12-09 10:00:00")).unwrap();
    assert_eq!(names(rec.live_path()), ["2026-12-09"]);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
}

#[test]
fn record_observed_sheet_follows_business_day() {
    // 도착 누락은 맨 뒤 "누락 관찰" 시트, 영업일이 지나면 그날 기록과 함께 완료 파일로 (D093)
    let dir = temp_dir("record-observed");
    let mut rec = Recorder::new(&dir, at("2026-12-09 03:30:00"), None);
    for r in RECORDS {
        rec.push(record(r));
    }
    let obs = |time| {
        record([
            time,
            "종점도착 누락",
            "C (01003) · 3번째 정류소",
            "143",
            "서울74사1234",
        ])
    };
    rec.push_observed(obs("2026-12-09 02:40:00"));
    rec.push_observed(obs("2026-12-09 03:20:00"));
    rec.save(at("2026-12-09 03:30:00")).unwrap();
    assert_eq!(
        names(rec.live_path()),
        ["2026-12-08", "2026-12-09", "누락 관찰"]
    );
    assert_eq!(read_done(rec.live_path()).unwrap().0.len(), RECORDS.len());
    // 영업일이 바뀌는 갱신에서 닫힌 도착 누락은 아직 저장 전이다
    rec.push_observed(obs("2026-12-09 02:59:00"));
    let done = rec
        .rollover(at("2026-12-09 10:00:00"), &RouteRules::new())
        .unwrap()
        .unwrap()
        .path;
    rec.save(at("2026-12-09 10:00:00")).unwrap();
    let observed = |path: &Path| {
        let all = sheets(path);
        let (_, cells, ..) = all.into_iter().find(|(n, ..)| n == "누락 관찰").unwrap();
        cells
            .into_iter()
            .skip(1)
            .map(|r| r[0].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        observed(&done),
        ["2026-12-09 02:40:00", "2026-12-09 02:59:00"]
    );
    assert_eq!(
        names(&done),
        [
            "143",
            "1113",
            "2026-12-08 전체데이터(시간순)",
            "누락 관찰",
            CRITERIA_SHEET
        ]
    );
    assert_eq!(observed(rec.live_path()), ["2026-12-09 03:20:00"]);
    assert!(!rec.unsaved());
}

#[test]
fn reanalyze_writes_new_v2_file_and_keeps_original() {
    // 기록 파일 다시 분석 (D105): 원래 파일은 그대로, 마지막 영업일 이름의 `_완료_v2`(있으면 `_v2_1`)
    let dir = temp_dir("record-reanalyze");
    let mut rec = Recorder::new(&dir, at("2026-12-09 03:30:00"), None);
    for r in RECORDS {
        rec.push(record(r));
    }
    rec.push_observed(record([
        "2026-12-09 02:40:00",
        "종점도착 누락",
        "C (01003) · 3번째 정류소",
        "143",
        "서울74사1967",
    ]));
    rec.save(at("2026-12-09 03:30:00")).unwrap();
    let before = fs::read(rec.live_path()).unwrap();
    let done = reanalyze(rec.live_path(), &RouteRules::new(), &HashMap::new(), None).unwrap();
    assert_eq!(
        done.path,
        dir.join("대진여객운행기록_20261209_완료_v2.xlsx")
    );
    assert_eq!(
        fs::read(rec.live_path()).unwrap(),
        before,
        "원래 파일 그대로"
    );
    assert_eq!(
        names(&done.path),
        [
            "110A고려대",
            "143",
            "1113",
            "2026-12-08 전체데이터(시간순)",
            "2026-12-09 전체데이터(시간순)",
            "누락 관찰",
            CRITERIA_SHEET
        ]
    );
    let again = reanalyze(rec.live_path(), &RouteRules::new(), &HashMap::new(), None).unwrap();
    assert_eq!(
        again.path,
        dir.join("대진여객운행기록_20261209_완료_v2_1.xlsx")
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn record_stop_column_fits_korean_text() {
    // 한글은 2칸으로 잰다: 38자(한글 19자) → 한글 2칸 57 + 여유 4 = 61 (원본 덧셈 38 + 15 = 53보다 넓다)
    let dir = temp_dir("record-stop-width");
    let mut rec = Recorder::new(&dir, at("2026-12-09 10:00:00"), None);
    rec.push(record(RECORDS[3]));
    rec.push_observed(record([
        "2026-12-09 10:00:00",
        "종점도착 누락",
        "창경궁.서울대학교병원 (01002) · 14번째 정류소 · 기록 중지",
        "143",
        "서울74사1234",
    ]));
    rec.save(at("2026-12-09 10:00:00")).unwrap();
    let width = |sheet: &str| {
        column_widths(rec.live_path(), sheet)
            .unwrap()
            .into_iter()
            .find(|(c, _)| *c == 2)
            .unwrap()
            .1
    };
    assert!((width("누락 관찰") - 61.0).abs() < 1e-9);
    // 관찰 탭은 정류소 머리글만 다르다 (D107)
    let all = sheets(rec.live_path());
    let head = |sheet: &str| all.iter().find(|(n, ..)| n == sheet).unwrap().1[0][2].clone();
    assert_eq!(head("누락 관찰"), "마지막으로 탐지된 정류소이름(번호)");
    assert_eq!(head("2026-12-09"), "정류소이름(번호)");
}

#[test]
fn record_source_sheet_option() {
    let dir = temp_dir("record-source");
    let mut rec = Recorder::new(&dir, at("2026-12-09 10:00:00"), Some(source()));
    rec.push(record(RECORDS[3]));
    rec.save(at("2026-12-09 10:00:00")).unwrap();
    assert_eq!(names(rec.live_path()), [SOURCE_SHEET, "2026-12-09"]);
    rec.source = None;
    rec.save(at("2026-12-09 10:00:01")).unwrap();
    assert_eq!(names(rec.live_path()), ["2026-12-09"]);
}

#[test]
fn record_rollover_writes_one_day_file() {
    // 03:00 넘긴 첫 저장: 출처·원자료·노선 분석 탭이 든 _완료 하나, 실시간 파일은 지운다 (D092)
    let dir = temp_dir("record-day-file");
    let mut rec = Recorder::new(&dir, at("2026-12-09 02:00:00"), Some(source()));
    for r in &RECORDS[..3] {
        rec.push(record(*r));
    }
    rec.save(at("2026-12-09 02:00:00")).unwrap();
    let live = rec.live_path().to_owned();
    rec.push(record(RECORDS[3]));
    let rules: RouteRules = [("143", (1, 1))].map(|(r, v)| (r.to_owned(), v)).into();
    let done = rec
        .rollover(at("2026-12-09 03:00:30"), &rules)
        .unwrap()
        .unwrap();
    // 04:10~22:30을 쉬지 않고 한 바퀴: 근로기준법 불법 1
    assert_eq!(done.analysis.unwrap(), (0, 1));
    assert_eq!(
        names(&done.path),
        ["143", "1113", "2026-12-08 전체데이터(시간순)", INFO_SHEET]
    );
    // 분석 탭은 기록으로 읽지 않는다
    assert_eq!(read_done(&done.path).unwrap().0.len(), 3);
    assert!(!live.exists(), "실시간 파일은 지운다");
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "임시·옮긴 파일이 남으면 안 된다"
    );
    // 한 탭에 왼쪽 출처·유의사항, 오른쪽 판정 기준 (D135). 수집 대상은 선택 노선이 아니라 이 파일에 기록된 노선 (D136)
    let info = sheets(&done.path).pop().unwrap().1;
    let find = |col: usize, name: &str| {
        let row = info.iter().position(|r| r[col] == name);
        row.unwrap_or_else(|| panic!("{name} 없음"))
    };
    assert_eq!(info[0][0], INFO_SHEET);
    assert_eq!(
        info[find(0, "제공처")][1],
        "공공데이터포털  https://www.data.go.kr"
    );
    assert_eq!(
        info[find(0, "수집 대상")][1],
        "대진여객 기록 노선 2개 (143·1113)"
    );
    assert!(find(0, "■ 출처 표시") < find(0, "■ 수집 방법"));
    // 데이터셋은 실제로 부르는 두 서비스만 (D142)
    let datasets = info.iter().flatten().filter(|c| c.contains("openapi.do"));
    assert_eq!(datasets.count(), 2);
    assert!(find(0, "■ 수집 방법") < find(0, "수집 API"));
    assert!(find(0, "수집 API") < find(0, "■ 유의사항"));
    assert!(
        find(3, "■ 여객자동차운수사업법 판정 (바퀴마다)") < find(3, "■ 근로기준법 판정 (근무마다)")
    );
    // 오늘 기록은 새 실시간 파일로
    rec.save(at("2026-12-09 03:00:30")).unwrap();
    assert_eq!(read_done(rec.live_path()).unwrap().0, [record(RECORDS[3])]);
}

#[test]
fn record_rollover_analysis_failure_keeps_raw_tabs() {
    // 모든 차량이 운행 횟수를 넘어 분석할 기록이 없음 → 원자료 탭만 남기고 분석 실패를 알린다
    let dir = temp_dir("record-analysis-fail");
    let mut rec = Recorder::new(&dir, at("2026-12-09 02:00:00"), None);
    for r in &RECORDS[..3] {
        rec.push(record(*r));
    }
    rec.save(at("2026-12-09 02:00:00")).unwrap();
    let rules: RouteRules = [("143", (0, 1)), ("1113", (0, 1))]
        .map(|(r, v)| (r.to_owned(), v))
        .into();
    let done = rec
        .rollover(at("2026-12-09 03:00:30"), &rules)
        .unwrap()
        .unwrap();
    assert!(done.analysis.is_err());
    assert_eq!(names(&done.path), ["2026-12-08 전체데이터(시간순)"]);
    assert_eq!(read_done(&done.path).unwrap().0.len(), 3);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}

/// 엑셀처럼 다른 프로그램이 지우기·바꾸기를 막고 연다.
#[cfg(windows)]
fn lock(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .expect("잠금")
}

#[cfg(windows)]
#[test]
fn record_locked_file_skips_save_and_catches_up() {
    let dir = temp_dir("record-locked");
    let mut rec = Recorder::new(&dir, at("2026-12-09 10:00:00"), None);
    rec.push(record(RECORDS[3]));
    rec.save(at("2026-12-09 10:00:00")).unwrap();
    let guard = lock(rec.live_path());
    rec.push(record(RECORDS[3]));
    let err = rec.save(at("2026-12-09 10:00:30")).unwrap_err();
    assert!(
        matches!(err, dbr_core::record::SaveError::Locked(_)),
        "{err:?}"
    );
    assert_eq!(err.to_string(), "엑셀 파일이 열려 있어 저장을 건너뜁니다.");
    assert!(rec.unsaved());
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "임시 파일이 남으면 안 된다"
    );
    drop(guard);
    rec.save(at("2026-12-09 10:01:00")).unwrap();
    assert_eq!(read_done(rec.live_path()).unwrap().0.len(), 2);
}

#[cfg(windows)]
#[test]
fn record_rollover_rename_failure_retries_next_time() {
    let dir = temp_dir("record-rename");
    let mut rec = Recorder::new(&dir, at("2026-12-09 10:00:00"), None);
    rec.push(record(RECORDS[0]));
    rec.save(at("2026-12-09 10:00:00")).unwrap();
    let live = rec.live_path().to_owned();
    let guard = lock(&live);
    assert!(
        rec.rollover(at("2026-12-09 10:00:05"), &RouteRules::new())
            .is_err()
    );
    assert_eq!(rec.live_path(), live);
    assert_eq!(rec.records().len(), 1);
    drop(guard);
    let done = rec
        .rollover(at("2026-12-09 10:00:10"), &RouteRules::new())
        .unwrap()
        .unwrap()
        .path;
    assert_eq!(read_done(&done).unwrap().0.len(), 1);
    assert_eq!(rec.records(), &[] as &[Record]);
    assert!(!live.exists());
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "옮긴 실시간 파일이 남으면 안 된다"
    );
}

#[test]
fn moved_departure_is_saved_in_time_order() {
    let dir = temp_dir("record-moved");
    let rec_at = |time: &str, car: &str| Record {
        time: time.into(),
        kind: "운행시작".into(),
        stop: "A (01001)".into(),
        route: "143".into(),
        car: car.into(),
    };
    let mut rec = Recorder::new(&dir, at("2026-12-09 10:00:00"), None);
    for (t, c) in [("10:00:00", "1"), ("10:05:00", "2"), ("10:30:00", "3")] {
        rec.push(rec_at(&format!("2026-12-09 {t}"), c));
    }
    rec.save(at("2026-12-09 10:30:00")).unwrap();
    assert!(!rec.unsaved());
    rec.replace(
        &rec_at("2026-12-09 10:00:00", "1"),
        rec_at("2026-12-09 10:25:00", "1"),
    );
    assert!(rec.unsaved(), "고친 시각을 다시 저장해야 한다");
    let want = [
        rec_at("2026-12-09 10:05:00", "2"),
        rec_at("2026-12-09 10:25:00", "1"),
        rec_at("2026-12-09 10:30:00", "3"),
    ];
    assert_eq!(rec.records(), want);
    rec.save(at("2026-12-09 10:31:00")).unwrap();
    assert!(!rec.unsaved());
    let (saved, _) = dbr_core::xlsx::read_done(rec.live_path()).unwrap();
    assert_eq!(saved, want);
    // 떠나지 않은 출발은 파일에서도 지운다 (D147)
    rec.remove(&want[1]);
    assert!(rec.unsaved(), "지운 뒤 다시 저장해야 한다");
    rec.save(at("2026-12-09 10:32:00")).unwrap();
    let (saved, _) = dbr_core::xlsx::read_done(rec.live_path()).unwrap();
    assert_eq!(saved, [want[0].clone(), want[2].clone()]);
}
