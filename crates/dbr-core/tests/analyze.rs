//! `_완료` → 분석 값이 대진여객운행분석기 v2.4 결과(`fixtures/analysis/*_분석완료.xlsx`)와 셀 단위로 같은지 (D004).

use std::path::PathBuf;

use calamine::{Data, Reader, Xlsx, open_workbook};
use dbr_core::analyze::{Cell, RouteRules, analyze};
use dbr_core::xlsx::read_done;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/analysis")
        .join(name)
}

/// 기준 파일을 만들 때 쓴 v2.4 규칙 = 기록 프로그램 기본값 (하루 운행 횟수, 교대 회차)
fn default_rules() -> RouteRules {
    [
        ("110A고려대", (6, 3)),
        ("110B국민대", (6, 3)),
        ("143", (4, 2)),
        ("162", (6, 3)),
        ("1020", (10, 5)),
        ("1113", (14, 7)),
    ]
    .into_iter()
    .map(|(r, v)| (r.to_owned(), v))
    .collect()
}

/// 기준 파일의 시트별 칸 (수식이 있으면 수식, 없으면 값)
fn golden(name: &str) -> Vec<(String, Vec<Vec<Cell>>)> {
    let mut wb: Xlsx<_> = open_workbook(fixture(name)).expect("기준 파일 열기");
    wb.sheet_names()
        .into_iter()
        .map(|sheet| {
            let values = wb.worksheet_range(&sheet).expect("값 읽기");
            let formulas = wb.worksheet_formula(&sheet).expect("수식 읽기");
            // 수식만 있는 칸은 값 범위에 안 잡히므로 두 범위 중 큰 끝을 쓴다
            let (vr, vc) = values.end().expect("빈 시트");
            let (fr, fc) = formulas.end().unwrap_or((0, 0));
            let (rows, cols) = (vr.max(fr), vc.max(fc));
            let grid = (0..=rows)
                .map(|r| {
                    (0..=cols)
                        .map(|c| match formulas.get_value((r, c)) {
                            Some(f) if !f.is_empty() => Cell::Formula(f.clone()),
                            _ => match values.get_value((r, c)) {
                                None | Some(Data::Empty) => Cell::Empty,
                                Some(v) => Cell::Text(v.to_string()),
                            },
                        })
                        .collect()
                })
                .collect();
            (sheet, grid)
        })
        .collect()
}

#[test]
fn analyze_values_match_v24_golden() {
    for (day, illegal) in [("20261202", 1), ("20261205", 30), ("20261206", 2)] {
        let records = read_done(&fixture(&format!("대진여객운행기록_{day}_완료.xlsx"))).unwrap();
        let got = analyze(records, &default_rules()).unwrap();
        let want = golden(&format!("대진여객운행기록_{day}_분석완료.xlsx"));
        let names: Vec<_> = got.sheets.iter().map(|s| s.name.as_str()).collect();
        let want_names: Vec<_> = want.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, want_names, "{day} 시트 순서");
        for (sheet, (name, grid)) in got.sheets.iter().zip(&want) {
            let cells = sheet.cells();
            assert_eq!(cells.len(), grid.len(), "{day} {name} 행 수");
            for (r, (a, b)) in cells.iter().zip(grid).enumerate() {
                assert_eq!(a, b, "{day} {name} {}행", r + 1);
            }
        }
        assert_eq!(got.illegal, illegal, "{day} 불법 횟수");
    }
}

#[test]
fn analyze_values_route_without_trip_count_has_no_h_column() {
    let records = read_done(&fixture("대진여객운행기록_20261202_완료.xlsx")).unwrap();
    let mut rules = default_rules();
    rules.remove("143");
    let got = analyze(records, &rules).unwrap();
    let sheet = got.sheets.iter().find(|s| s.name == "143").unwrap();
    assert!(!sheet.judge && sheet.short_cars.is_empty());
    assert!(sheet.cells().iter().all(|row| row.len() == 7));
    assert!(
        got.sheets
            .iter()
            .filter(|s| s.name != "143")
            .all(|s| s.cells()[0].len() == 8)
    );
}
