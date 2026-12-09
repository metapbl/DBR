//! 엑셀 읽기·쓰기 (원본 【5-A】 `read_data_sheets`, `format_route_sheet`, 대진여객운행분석기 v2.4와 같다).

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use calamine::{Data, Reader, Xlsx, XlsxError, open_workbook};
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use rust_xlsxwriter::{
    ConditionalFormatFormula, Format, FormatAlign, FormatBorder, FormatPattern, Formula, Workbook,
};
use zip::ZipArchive;
use zip::result::ZipError;

use crate::analyze::{Analysis, Cell, RouteSheet};

/// 분석에 쓰는 원본 열 (A~E). 첫 행이 이 머리글로 시작하는 시트만 데이터로 읽는다.
pub const DATA_COLS: [&str; 5] = [
    "데이터시각",
    "운행시작/종료",
    "정류소이름(번호)",
    "노선",
    "차량번호",
];

/// 열 폭: (0부터 센 열 번호, 엑셀 문자 폭).
pub type Widths = Vec<(u16, f64)>;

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
    Zip(ZipError),
    Xml(quick_xml::Error),
    /// 시트의 XML 위치를 찾지 못함
    NoSheetPart(String),
    NoDataSheet,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Xlsx(e) => write!(f, "엑셀을 읽지 못했습니다: {e}"),
            Self::Zip(e) => write!(f, "엑셀 파일 구조를 읽지 못했습니다: {e}"),
            Self::Xml(e) => write!(f, "엑셀 XML을 읽지 못했습니다: {e}"),
            Self::NoSheetPart(s) => write!(f, "시트 '{s}'의 위치를 찾지 못했습니다."),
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
            Self::Zip(e) => Some(e),
            Self::Xml(e) => Some(e),
            Self::NoSheetPart(_) | Self::NoDataSheet => None,
        }
    }
}

impl From<XlsxError> for ReadError {
    fn from(e: XlsxError) -> Self {
        Self::Xlsx(e)
    }
}

impl From<ZipError> for ReadError {
    fn from(e: ZipError) -> Self {
        Self::Zip(e)
    }
}

impl From<quick_xml::Error> for ReadError {
    fn from(e: quick_xml::Error) -> Self {
        Self::Xml(e)
    }
}

/// `_완료` 파일의 데이터 시트를 시트 순서대로 합쳐 읽는다. 반환: (기록들, 첫 데이터 시트의 열 폭).
///
/// # Errors
/// 파일을 열거나 읽지 못하면 `Xlsx`·`Zip`·`Xml`·`NoSheetPart`, 데이터 시트가 없으면 `NoDataSheet`.
pub fn read_done(path: &Path) -> Result<(Vec<Record>, Widths), ReadError> {
    let mut wb: Xlsx<_> = open_workbook(path)?;
    let mut records = Vec::new();
    let mut first = None;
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
        first.get_or_insert(name);
        records.extend((1..=rows).map(|r| Record {
            time: cell(r, 0),
            kind: cell(r, 1),
            stop: cell(r, 2),
            route: cell(r, 3),
            car: cell(r, 4),
        }));
    }
    let first = first.ok_or(ReadError::NoDataSheet)?;
    Ok((records, column_widths(path, &first)?))
}

/// 시트의 열 폭 (`<cols>`). calamine이 열 폭을 읽지 않아 시트 XML에서 읽는다.
///
/// # Errors
/// 파일·XML을 읽지 못하거나 시트를 찾지 못하면 오류.
pub fn column_widths(path: &Path, sheet: &str) -> Result<Widths, ReadError> {
    Ok(xml_attrs(&sheet_xml(path, sheet)?, "col")?
        .iter()
        .filter_map(|a| {
            // 원본(openpyxl)처럼 열 묶음(min~max)의 폭은 첫 열에만 둔다
            let col = a.get("min")?.parse::<u16>().ok()?.checked_sub(1)?;
            Some((col, a.get("width")?.parse().ok()?))
        })
        .collect())
}

/// 시트 이름 → 그 시트의 XML 본문.
///
/// # Errors
/// 파일·XML을 읽지 못하거나 시트를 찾지 못하면 오류.
pub fn sheet_xml(path: &Path, sheet: &str) -> Result<String, ReadError> {
    let mut zip = ZipArchive::new(File::open(path).map_err(ZipError::Io)?)?;
    let id = xml_attrs(&zip_text(&mut zip, "xl/workbook.xml")?, "sheet")?
        .into_iter()
        .find(|a| a.get("name").is_some_and(|n| n == sheet))
        .and_then(|mut a| a.remove("id"));
    let target = xml_attrs(
        &zip_text(&mut zip, "xl/_rels/workbook.xml.rels")?,
        "Relationship",
    )?
    .into_iter()
    .find(|a| id.is_some() && a.get("Id") == id.as_ref())
    .and_then(|mut a| a.remove("Target"))
    .ok_or_else(|| ReadError::NoSheetPart(sheet.to_owned()))?;
    let part = target
        .strip_prefix('/')
        .map_or_else(|| format!("xl/{target}"), str::to_owned);
    zip_text(&mut zip, &part)
}

/// zip 안 파일 하나를 글자로 읽는다.
///
/// # Errors
/// 없거나 읽지 못하면 `Zip`.
pub fn zip_text(zip: &mut ZipArchive<File>, name: &str) -> Result<String, ReadError> {
    let mut s = String::new();
    zip.by_name(name)?
        .read_to_string(&mut s)
        .map_err(ZipError::Io)?;
    Ok(s)
}

/// XML에서 이름(접두어 뺀)이 `tag`인 요소들의 속성 (키도 접두어 뺀 이름).
fn xml_attrs(xml: &str, tag: &str) -> Result<Vec<HashMap<String, String>>, quick_xml::Error> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        let event = reader.read_event()?;
        if let Event::Start(e) | Event::Empty(e) = &event
            && e.local_name().as_ref() == tag
        {
            let mut attrs = HashMap::new();
            for a in e.attributes() {
                let a = a?;
                attrs.insert(
                    a.key.local_name().as_ref().to_owned(),
                    a.normalized_value(XmlVersion::Implicit1_0)?.into_owned(),
                );
            }
            out.push(attrs);
        } else if matches!(event, Event::Eof) {
            return Ok(out);
        }
    }
}

const HEADER_FILL: u32 = 0xDD_EB_F7;
const WORK_FILL: u32 = 0xD9_D9_D9;
const REST_FILL: u32 = 0xF2_F2_F2;
const FIRST_FILL: u32 = 0xFF_F2_CC;

/// 칸 하나의 서식. 테두리는 [왼쪽, 오른쪽, 위, 아래].
#[derive(Clone, Default)]
struct Style {
    bold: bool,
    fill: Option<u32>,
    right: bool,
    num: Option<String>,
    border: [Option<FormatBorder>; 4],
}

impl Style {
    fn format(&self) -> Format {
        let mut f = Format::new()
            .set_align(if self.right {
                FormatAlign::Right
            } else {
                FormatAlign::Center
            })
            .set_align(FormatAlign::VerticalCenter);
        if self.bold {
            f = f.set_bold();
        }
        if let Some(c) = self.fill {
            f = f.set_pattern(FormatPattern::Solid).set_background_color(c);
        }
        if let Some(n) = &self.num {
            f = f.set_num_format(n);
        }
        let [left, right, top, bottom] = self.border;
        for (side, set) in [
            (
                left,
                Format::set_border_left as fn(Format, FormatBorder) -> Format,
            ),
            (right, Format::set_border_right),
            (top, Format::set_border_top),
            (bottom, Format::set_border_bottom),
        ] {
            if let Some(s) = side {
                f = set(f, s);
            }
        }
        f
    }
}

fn style(j: usize, row: &mut [Option<Style>; 8]) -> &mut Style {
    row[j].get_or_insert_with(Style::default)
}

/// 노선 탭 하나의 칸별 서식 (원본 `format_route_sheet`, `apply_medium_border`). `None`은 손대지 않은 칸.
fn sheet_styles(sheet: &RouteSheet) -> Vec<[Option<Style>; 8]> {
    let last_col = if sheet.judge { 8 } else { 7 };
    let header = Style {
        bold: true,
        fill: Some(HEADER_FILL),
        ..Style::default()
    };
    let mut grid: Vec<[Option<Style>; 8]> = vec![Default::default(); sheet.rows.len() + 1];
    for c in &mut grid[0][..last_col] {
        *c = Some(header.clone());
    }
    let (mut start, mut car_count, mut trip) = (1, 0, 0);
    for (idx, r) in sheet.rows.iter().enumerate() {
        let i = idx + 1;
        car_count += 1;
        for (j, c) in grid[i][..last_col].iter_mut().enumerate() {
            *c = Some(Style {
                right: j >= 6,
                ..Style::default()
            });
        }
        let row = &mut grid[i];
        if i == start {
            trip = 0;
            for j in 0..5 {
                style(j, row).fill = Some(FIRST_FILL);
            }
        }
        if r.kind == "운행시작" {
            // 값은 "운행시작" 그대로 두고 표시만 "운행시작 (n회)"
            trip += 1;
            style(1, row).num = Some(format!(r#"@" ({trip}회)""#));
        }
        let fill = match r.kind.as_str() {
            "운행시작" => Some(WORK_FILL),
            "운행종료" => Some(REST_FILL),
            _ => None,
        };
        if fill.is_some() {
            for j in 5..last_col {
                style(j, row).fill = fill;
            }
        }
        let short = sheet.short_cars.contains(&r.car);
        if !short && sheet.limit.is_some_and(|l| car_count == l - 1) {
            // 원본은 판정 없는 탭에서도 H열까지 그린다
            for j in 0..8 {
                style(j, row).border[3] = Some(FormatBorder::Thin);
            }
        }
        if sheet.rows.get(idx + 1).is_none_or(|x| x.car != r.car) {
            for j in 0..last_col {
                style(j, &mut grid[start]).border[2] = Some(FormatBorder::Medium);
                style(j, &mut grid[i]).border[3] = Some(FormatBorder::Medium);
            }
            for row in &mut grid[start..=i] {
                style(0, row).border[0] = Some(FormatBorder::Medium);
                style(last_col - 1, row).border[1] = Some(FormatBorder::Medium);
            }
            start = i + 1;
            car_count = 0;
        }
    }
    grid
}

/// 분석 결과를 노선별 탭으로 쓴다. `widths`는 원본 첫 데이터 시트의 열 폭.
///
/// # Errors
/// 시트 이름·쓰기 오류.
pub fn write_analysis(
    analysis: &Analysis,
    widths: &[(u16, f64)],
    path: &Path,
) -> Result<(), rust_xlsxwriter::XlsxError> {
    let mut wb = Workbook::new();
    for sheet in &analysis.sheets {
        let ws = wb.add_worksheet();
        ws.set_name(&sheet.name)?;
        let styles = sheet_styles(sheet);
        for (r, (cells, styles)) in sheet.cells().iter().zip(&styles).enumerate() {
            let r = row_num(r)?;
            for (c, style) in (0u16..).zip(styles) {
                let format = style.as_ref().map(Style::format);
                match (cells.get(usize::from(c)), &format) {
                    (Some(Cell::Text(t)), Some(f)) => ws.write_string_with_format(r, c, t, f)?,
                    (Some(Cell::Text(t)), None) => ws.write_string(r, c, t)?,
                    (Some(Cell::Formula(t)), Some(f)) => {
                        ws.write_formula_with_format(r, c, Formula::new(t), f)?
                    }
                    (Some(Cell::Formula(t)), None) => ws.write_formula(r, c, Formula::new(t))?,
                    (_, Some(f)) => ws.write_blank(r, c, f)?,
                    (_, None) => ws,
                };
            }
        }
        // F2:H(판정 없으면 G)마지막 행
        let (last_row, last_col) = (row_num(sheet.rows.len())?, if sheet.judge { 7 } else { 6 });
        let white = Format::new()
            .set_pattern(FormatPattern::Solid)
            .set_background_color(0xFF_FF_FF);
        ws.add_conditional_format(
            1,
            5,
            last_row,
            last_col,
            &ConditionalFormatFormula::new()
                .set_rule(r#"OR($G2="교대", $G2="운행 끝", $G2="바퀴 수 미달")"#)
                .set_stop_if_true(true)
                .set_format(white),
        )?;
        if sheet.judge {
            let illegal = Format::new()
                .set_pattern(FormatPattern::Solid)
                .set_background_color(0xC0_00_00)
                .set_font_color(0xFF_FF_FF)
                .set_bold();
            ws.add_conditional_format(
                1,
                5,
                last_row,
                7,
                &ConditionalFormatFormula::new()
                    .set_rule(r#"$H2="불법""#)
                    .set_stop_if_true(true)
                    .set_format(illegal),
            )?;
        }
        for &(col, w) in widths {
            set_width(ws, col, w)?;
        }
        set_width(ws, 1, 18.0)?; // 기록 프로그램(운행시작/종료 18 고정)과 같은 폭, "운행시작 (n회)" 표시 공간
        set_width(ws, 6, 13.0)?; // "바퀴 수 미달"이 잘리지 않는 폭
    }
    wb.save(path)
}

fn row_num(r: usize) -> Result<u32, rust_xlsxwriter::XlsxError> {
    u32::try_from(r).map_err(|_too_many| rust_xlsxwriter::XlsxError::RowColumnLimitError)
}

/// 파일에 적히는 폭이 원본(openpyxl)처럼 `width` 그대로가 되게 픽셀로 준다 (1문자 = 7px).
fn set_width(
    ws: &mut rust_xlsxwriter::Worksheet,
    col: u16,
    width: f64,
) -> Result<(), rust_xlsxwriter::XlsxError> {
    // shortcut: 1/7 단위가 아닌 폭은 가장 가까운 1/7로 적힌다. 기록 프로그램은 정수 폭만 쓴다.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "열 폭은 0~255 문자"
    )]
    let px = (width * 7.0).round() as u32;
    ws.set_column_width_pixels(col, px)?;
    Ok(())
}
