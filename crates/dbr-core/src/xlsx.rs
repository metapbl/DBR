//! 엑셀 읽기 (원본 【5-A】 `read_data_sheets`, 대진여객운행분석기 v2.4와 같다).

use std::fmt;
use std::path::Path;

use calamine::{Data, Reader, Xlsx, XlsxError, open_workbook};

/// 분석에 쓰는 원본 열 (A~E). 첫 행이 이 머리글로 시작하는 시트만 데이터로 읽는다.
pub const DATA_COLS: [&str; 5] = [
    "데이터시각",
    "운행시작/종료",
    "정류소이름(번호)",
    "노선",
    "차량번호",
];

/// 기록 한 행 (A~E열). 빈 칸은 빈 문자열.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub time: String,
    pub kind: String,
    pub stop: String,
    pub route: String,
    pub car: String,
}

#[derive(Debug)]
pub enum ReadError {
    Xlsx(XlsxError),
    NoDataSheet,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Xlsx(e) => write!(f, "엑셀을 읽지 못했습니다: {e}"),
            Self::NoDataSheet => write!(
                f,
                "분석할 데이터 시트가 없습니다.\n(필요한 열: {})",
                DATA_COLS.join(", ")
            ),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Xlsx(e) => Some(e),
            Self::NoDataSheet => None,
        }
    }
}

impl From<XlsxError> for ReadError {
    fn from(e: XlsxError) -> Self {
        Self::Xlsx(e)
    }
}

/// `_완료` 파일의 데이터 시트를 시트 순서대로 합쳐 읽는다.
///
/// # Errors
/// 파일을 열거나 읽지 못하면 `Xlsx`, 데이터 시트가 없으면 `NoDataSheet`.
pub fn read_done(path: &Path) -> Result<Vec<Record>, ReadError> {
    let mut wb: Xlsx<_> = open_workbook(path)?;
    let mut records = Vec::new();
    let mut found = false;
    for name in wb.sheet_names() {
        let range = wb.worksheet_range(&name)?;
        let Some((rows, _)) = range.end() else {
            continue;
        };
        // shortcut: 숫자·날짜 칸은 Display 문자열로 읽는다(pandas와 표기가 다를 수 있음). 기록 프로그램은 모두 문자열로 쓴다.
        let cell = |r: u32, c: u32| {
            range
                .get_value((r, c))
                .map_or_else(String::new, Data::to_string)
        };
        if (0..).zip(DATA_COLS).any(|(c, h)| cell(0, c) != h) {
            continue;
        }
        found = true;
        records.extend((1..=rows).map(|r| Record {
            time: cell(r, 0),
            kind: cell(r, 1),
            stop: cell(r, 2),
            route: cell(r, 3),
            car: cell(r, 4),
        }));
    }
    if found {
        Ok(records)
    } else {
        Err(ReadError::NoDataSheet)
    }
}
