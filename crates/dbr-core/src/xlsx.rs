//! 엑셀 읽기·쓰기 (원본 【5-A】 `read_data_sheets`, `format_route_sheet`, 대진여객운행분석기 v2.4와 같다).

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use calamine::{Data, Range, Reader, Xlsx, XlsxError, open_workbook};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime};
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use rust_xlsxwriter::{
    ConditionalFormatFormula, Format, FormatAlign, FormatBorder, FormatPattern, FormatUnderline,
    Formula, IgnoreError, Url, Workbook,
};
use zip::ZipArchive;
use zip::result::ZipError;

use crate::analyze::{Analysis, Cell, Form, NO_END, NO_START, RouteSheet, Span, Trip};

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

impl Record {
    fn cells(&self) -> [&str; 5] {
        [&self.time, &self.kind, &self.stop, &self.route, &self.car]
    }
}

/// 도착 누락 관찰 시트 이름 (D093). 열은 데이터 시트와 같고 구분 칸이 "종점도착 누락", 정류소 머리글만 다르다 (D107).
pub const OBSERVED_SHEET: &str = "누락 관찰";
const OBSERVED_COLS: [&str; 5] = [
    DATA_COLS[0],
    DATA_COLS[1],
    "마지막으로 탐지된 정류소이름(번호)",
    DATA_COLS[3],
    DATA_COLS[4],
];

/// "출처 및 수집방법" 시트 이름 (원본 `_SRC_SHEET_NAME`).
pub const SOURCE_SHEET: &str = "출처 및 수집방법";

/// 출처 시트에 넣는 값 (원본 【6-40】 `_write_source_sheet`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// "수집 프로그램" 칸, 예: `DJ_Bus_Drive_Recorder v2.0.0`
    pub program: String,
    /// 선택 노선 이름들 (표시 순서)
    pub routes: Vec<String>,
}

/// `_완료` 노선 탭 맨 위 노선 정보 (D101). 기록 중 판정이 받은 값.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RouteInfo {
    /// 노선 종류 이름 (간선·지선 …). 바탕색도 이것으로
    pub kind: String,
    /// 노선 길이 km (응답 글자 그대로, 비면 모름)
    pub length: String,
    /// 정류소 수
    pub stops: usize,
    /// 기점·종점 "이름 (번호)"
    pub first: String,
    pub last: String,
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
        // 누락 관찰·노선 분석 탭(6번째 머리글이 있음)은 기록이 아니다
        if name == OBSERVED_SHEET
            || !cell(&range, 0, 5).is_empty()
            || (0..).zip(DATA_COLS).any(|(c, h)| cell(&range, 0, c) != h)
        {
            continue;
        }
        first.get_or_insert(name);
        records.extend(range_records(&range, rows));
    }
    let first = first.ok_or(ReadError::NoDataSheet)?;
    Ok((records, column_widths(path, &first)?))
}

/// 기록 파일의 `누락 관찰` 탭 (없으면 빈 목록, D093).
///
/// # Errors
/// 파일을 열거나 읽지 못하면 `Xlsx`.
pub fn read_observed(path: &Path) -> Result<Vec<Record>, ReadError> {
    let mut wb: Xlsx<_> = open_workbook(path)?;
    if !wb.sheet_names().iter().any(|n| n == OBSERVED_SHEET) {
        return Ok(Vec::new());
    }
    let range = wb.worksheet_range(OBSERVED_SHEET)?;
    Ok(range
        .end()
        .map_or_else(Vec::new, |(rows, _)| range_records(&range, rows)))
}

// shortcut: 숫자·날짜 칸은 Display 문자열로 읽는다(pandas와 표기가 다를 수 있음). 기록 프로그램은 모두 문자열로 쓴다.
fn cell(range: &Range<Data>, r: u32, c: u32) -> String {
    range
        .get_value((r, c))
        .map_or_else(String::new, Data::to_string)
}

/// 2행부터 `rows`행까지 A~E열을 기록으로
fn range_records(range: &Range<Data>, rows: u32) -> Vec<Record> {
    (1..=rows)
        .map(|r| Record {
            time: cell(range, r, 0),
            kind: cell(range, r, 1),
            stop: cell(range, r, 2),
            route: cell(range, r, 3),
            car: cell(range, r, 4),
        })
        .collect()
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

/// 노선 종류 바탕색: 프로그램 노선 목록·지도 색(`dbr` map.rs, D080·D082)과 같은 값. 마을은 지선 색 (D081)
fn kind_fill(kind: &str) -> u32 {
    match kind {
        "광역" => 0xC0_53_49,
        "간선" => 0x3A_7A_BB,
        "지선" | "마을" => 0x40_91_50,
        "순환" => 0xA9_83_1E,
        "공항" => 0x93_63_C4,
        "경기" | "인천" => 0x27_86_7E,
        "폐지" => 0x79_79_79,
        _ => 0x69_7B_8E,
    }
}

/// 바퀴 탭 행: 0 날짜, 1~2 노선 정보, 3 빈 행, 4 머리글, 5부터 바퀴 (D103)
const TRIP_TOP: u32 = 5;

/// 노선 분석 탭을 바퀴당 한 행으로 쓴다 (D103, D104). 시각은 첫 영업일 0시부터 지난 시간(`[hh]:mm:ss`).
fn write_trip_sheets(
    wb: &mut Workbook,
    analysis: &Analysis,
) -> Result<(), rust_xlsxwriter::XlsxError> {
    const WEEK: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
    const NAMES: [&str; 8] = [
        "차량번호",
        "출발시각",
        "첫 정류소",
        "도착시각",
        "마지막 정류소",
        "운행(분)",
        "휴식(분)",
        "불법",
    ];
    let (first_day, last_day) = analysis.days;
    let day = |d: NaiveDate| {
        format!(
            "{d} ({})",
            WEEK[d.weekday().num_days_from_monday() as usize]
        )
    };
    let title = if first_day == last_day {
        day(first_day)
    } else {
        format!("{} ~ {}", day(first_day), day(last_day))
    };
    let center = Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let header = center
        .clone()
        .set_bold()
        .set_pattern(FormatPattern::Solid)
        .set_background_color(HEADER_FILL)
        .set_border(FormatBorder::Thin)
        .set_border_top(FormatBorder::Medium)
        .set_border_bottom(FormatBorder::Medium);
    // 정류소 열 폭: 모든 노선 탭의 첫·마지막 정류소 중 가장 긴 것 (탭마다 같은 폭)
    let stop_w = analysis
        .sheets
        .iter()
        .map(|s| {
            let info = s.info.clone().unwrap_or_default();
            let trips = s.trips();
            let stops = trips
                .iter()
                .flat_map(|t| [t.start.stop.as_str(), t.end.stop.as_str()]);
            stop_width(stops.chain([info.first.as_str(), info.last.as_str()]))
        })
        .fold(0.0, f64::max);
    for sheet in &analysis.sheets {
        let ws = wb.add_worksheet();
        ws.set_name(&sheet.name)?;
        let trips = sheet.trips();
        let last = TRIP_TOP + u32::try_from(trips.len()).unwrap_or(u32::MAX - TRIP_TOP) - 1;
        let width = if sheet.judge { 7 } else { 6 };
        let big = center
            .clone()
            .set_bold()
            .set_font_size(14)
            .set_pattern(FormatPattern::Solid)
            .set_background_color(HEADER_FILL)
            .set_border(FormatBorder::Medium);
        ws.merge_range(0, 0, 0, width, &title, &big)?;
        ws.set_row_height(0, 24)?;
        // 엑셀 행 번호(1부터): 첫 바퀴·마지막 바퀴
        write_trip_banner(ws, sheet, TRIP_TOP + 1, last + 1)?;
        for (c, h) in (0u16..=width).zip(NAMES) {
            let mut f = header.clone();
            if c == 0 {
                f = f.set_border_left(FormatBorder::Medium);
            }
            if c == width {
                f = f.set_border_right(FormatBorder::Medium);
            }
            ws.write_string_with_format(TRIP_TOP - 1, c, h, &f)?;
        }
        write_trip_rows(ws, &trips, first_day.and_time(NaiveTime::MIN), width)?;
        if sheet.judge {
            let illegal = Format::new()
                .set_pattern(FormatPattern::Solid)
                .set_background_color(ILLEGAL)
                .set_font_color(0xFF_FF_FF)
                .set_bold();
            ws.add_conditional_format(
                TRIP_TOP,
                5,
                last,
                7,
                &ConditionalFormatFormula::new()
                    .set_rule(Formula::new(format!(r#"$H{}="불법""#, TRIP_TOP + 1)))
                    .set_stop_if_true(true)
                    .set_format(illegal),
            )?;
        }
        // 누락 근처 수식에 초록 삼각형이 뜨지 않게
        ws.ignore_error_range(TRIP_TOP, 5, last, width, IgnoreError::FormulaDiffers)?;
        // 출발·도착시각 14: `도착 API 누락`이 잘리지 않는 폭. 휴식 열 11: 위 `평균운행시간` 제목, 불법 열이 없으면 13: `바퀴 수 미달`
        let rest_w = if sheet.judge { 11.0 } else { 13.0 };
        let widths = [16.0, 14.0, stop_w, 14.0, stop_w, 9.0, rest_w, 10.0];
        for (c, w) in (0u16..).zip(widths) {
            set_width(ws, c, w)?;
        }
        ws.set_freeze_panes(TRIP_TOP, 0)?;
    }
    Ok(())
}

/// 바퀴 행들: 출발·도착 시각(`base`부터 지난 날 수)·정류소, 운행·휴식·판정, 차량번호 병합. `width`: 마지막 열.
fn write_trip_rows(
    ws: &mut rust_xlsxwriter::Worksheet,
    trips: &[Trip<'_>],
    base: NaiveDateTime,
    width: u16,
) -> Result<(), rust_xlsxwriter::XlsxError> {
    let center = Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let time_fmt = center.clone().set_num_format("[hh]:mm:ss");
    let left = Format::new().set_align(FormatAlign::VerticalCenter);
    let mut row = TRIP_TOP;
    for (k, car) in trips
        .chunk_by(|a, b| a.start.car == b.start.car)
        .enumerate()
    {
        let top = row;
        let bottom = top + u32::try_from(car.len()).unwrap_or(1) - 1;
        // 교대 뒤(오후) 바퀴인지
        let mut pm = false;
        for t in car {
            // 선 기준: 칸은 가는 선, 표 바깥과 차 묶음 경계는 굵은 선 (D106)
            let edge = |f: &Format, c: u16| {
                let mut f = f.clone().set_border(FormatBorder::Thin);
                if pm {
                    f = f
                        .set_pattern(FormatPattern::Solid)
                        .set_background_color(PM_FILL);
                }
                if row == top {
                    f = f.set_border_top(FormatBorder::Medium);
                }
                if row == bottom {
                    f = f.set_border_bottom(FormatBorder::Medium);
                }
                if c == 1 {
                    f = f.set_border_left(FormatBorder::Medium);
                }
                if c == width {
                    f = f.set_border_right(FormatBorder::Medium);
                }
                f
            };
            for (c, rec, missing) in [(1, t.start, NO_START), (3, t.end, NO_END)] {
                match NaiveDateTime::parse_from_str(&rec.time, "%Y-%m-%d %H:%M:%S") {
                    #[expect(clippy::cast_precision_loss, reason = "몇 날의 초, f64에 정확히 든다")]
                    Ok(at) => ws.write_number_with_format(
                        row,
                        c,
                        (at - base).num_seconds() as f64 / 86_400.0,
                        &edge(&time_fmt, c),
                    )?,
                    Err(_) => ws.write_string_with_format(row, c, missing, &edge(&center, c))?,
                };
                ws.write_string_with_format(row, c + 1, &rec.stop, &edge(&left, c + 1))?;
            }
            // 교대·운행 끝·바퀴 수 미달은 판정이 없으니 휴식·불법 칸을 합쳐 적는다 (D106)
            let joined = width == 7 && matches!(t.rest, Span::Shift | Span::End | Span::Short);
            for (c, cell) in (5u16..=width).zip(trip_cells(t, row + 1)) {
                if joined && c >= 6 {
                    if let Cell::Text(x) = cell {
                        ws.merge_range(row, 6, row, 7, &x, &edge(&center, 7))?;
                    }
                    continue;
                }
                match cell {
                    Cell::Formula(x) => {
                        ws.write_formula_with_format(row, c, Formula::new(x), &edge(&center, c))?
                    }
                    // 글자(교대·운행 끝·확인 불가·판정 불가)는 가운데
                    Cell::Text(x) => ws.write_string_with_format(row, c, &x, &edge(&center, c))?,
                    Cell::Empty => ws.write_blank(row, c, &edge(&center, c))?,
                };
            }
            row += 1;
            pm |= t.rest == Span::Shift;
        }
        // 차량번호: 그 차 바퀴 행 병합, 아래 줄에 바퀴 수
        let car_fmt = center
            .clone()
            .set_text_wrap()
            .set_pattern(FormatPattern::Solid)
            .set_background_color(CAR_FILLS[k % 2])
            .set_border(FormatBorder::Medium);
        let name = &car[0].start.car;
        if bottom > top {
            ws.merge_range(top, 0, bottom, 0, name, &car_fmt)?;
        }
        let bold = Format::new().set_bold();
        let small = Format::new().set_font_size(9);
        let count = format!("{}바퀴", car.len());
        ws.write_rich_string_with_format(
            top,
            0,
            &[(&bold, name.as_str()), (&small, "\n"), (&small, &count)],
            &car_fmt,
        )?;
    }
    Ok(())
}

/// 바퀴 하나의 운행·휴식·판정 칸 (엑셀 행 `r`). 수식은 같은 행·다음 행 시각을 읽어 고친 시각을 따라간다.
fn trip_cells(t: &Trip<'_>, r: u32) -> [Cell; 3] {
    // 초로 반올림한 뒤 분으로 내림: 날짜 숫자 소수 오차로 1분 모자라지 않게 (D103)
    let span = |s: Span, from: String, to: String| match s {
        Span::Minutes(_) => Cell::Formula(format!("INT(ROUND(({to}-{from})*86400,0)/60)")),
        Span::Unknown => Cell::Text("확인 불가".into()),
        Span::Shift => Cell::Text("교대".into()),
        Span::End => Cell::Text("운행 끝".into()),
        Span::Short => Cell::Text("바퀴 수 미달".into()),
    };
    let verdict = match (t.verdict, t.run) {
        (None, _) => Cell::Empty,
        (Some(_), _) if t.rest == Span::Unknown => Cell::Text("판정 불가".into()),
        (Some(_), Span::Minutes(_)) => Cell::Formula(format!(
            r#"IF(OR(AND(F{r}<120, G{r}<10), AND(F{r}>=120, F{r}<240, G{r}<15), AND(F{r}>=240, G{r}<30)), "불법", "정상")"#
        )),
        // 앞 운행시간을 모르면 10분 미만만 불법 확정 (D093③)
        (Some(_), _) => Cell::Formula(format!(r#"IF(G{r}<10, "불법", "판정 불가")"#)),
    };
    [
        span(t.run, format!("B{r}"), format!("D{r}")),
        span(t.rest, format!("D{r}"), format!("B{}", r + 1)),
        verdict,
    ]
}

/// 정류소 열 폭: 가장 긴 값(한글 2칸) + 4, 최소 16
fn stop_width<'a>(texts: impl Iterator<Item = &'a str>) -> f64 {
    let w = texts.map(text_width).max().unwrap_or(0) + 4;
    #[expect(clippy::cast_precision_loss, reason = "열 폭은 255 이하")]
    let w = w.max(16) as f64;
    w
}

/// 불법 빨강 (v2.4 조건부 서식과 같은 색)
const ILLEGAL: u32 = 0xC0_00_00;
/// 바퀴 탭 차량번호 칸: 홀수째·짝수째 차 (D106)
const CAR_FILLS: [u32; 2] = [WORK_FILL, 0xBD_D7_EE];
/// 바퀴 탭 교대 뒤(오후) 바퀴 행 (D106)
const PM_FILL: u32 = FIRST_FILL;

/// 바퀴 탭 2~3행 노선 정보 (D103): 위 이름표·아래 값, 열마다 굵은 테두리. A2:A3 노선 이름·B2:B3 종류(노선 색 바탕),
/// C 기점·D 노선 길이·E 종점·F 정류소 수·G 평균운행시간·H 불법 횟수(0 녹색·1회 이상 빨강). 정보가 없으면(그날 체크를 푼 노선) 값 칸은 빈 칸.
/// `r1`·`rn`: 첫·마지막 바퀴의 엑셀 행 번호.
fn write_trip_banner(
    ws: &mut rust_xlsxwriter::Worksheet,
    sheet: &RouteSheet,
    r1: u32,
    rn: u32,
) -> Result<(), rust_xlsxwriter::XlsxError> {
    let info = sheet.info.clone().unwrap_or_default();
    let medium = FormatBorder::Medium;
    let big = |size: u8| {
        Format::new()
            .set_bold()
            .set_font_size(size)
            .set_font_color(0xFF_FF_FF)
            .set_pattern(FormatPattern::Solid)
            .set_background_color(kind_fill(&info.kind))
            .set_align(FormatAlign::Center)
            .set_align(FormatAlign::VerticalCenter)
            .set_shrink()
            .set_border(medium)
    };
    let label = Format::new()
        .set_font_size(9)
        .set_font_color(0x59_59_59)
        .set_pattern(FormatPattern::Solid)
        .set_background_color(WORK_FILL)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_border_top(medium)
        .set_border_bottom(FormatBorder::Thin)
        .set_border_left(medium)
        .set_border_right(medium);
    let value = Format::new()
        .set_bold()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_shrink()
        .set_border_bottom(medium)
        .set_border_left(medium)
        .set_border_right(medium);
    ws.set_row_height(1, 18)?;
    ws.set_row_height(2, 21)?;
    ws.merge_range(1, 0, 2, 0, &sheet.name, &big(20))?;
    ws.merge_range(1, 1, 2, 1, &info.kind, &big(14))?;
    let length = if info.length.is_empty() {
        String::new()
    } else {
        format!("{} km", info.length)
    };
    let stops = if info.stops == 0 {
        String::new()
    } else {
        format!("{}개", info.stops)
    };
    for (c, name, v) in [
        (2, "기점", &info.first),
        (3, "노선 길이", &length),
        (4, "종점", &info.last),
        (5, "정류소", &stops),
    ] {
        ws.write_string_with_format(1, c, name, &label)?;
        ws.write_string_with_format(2, c, v, &value)?;
    }
    ws.write_string_with_format(1, 6, "평균운행시간", &label)?;
    ws.write_formula_with_format(
        2,
        6,
        Formula::new(format!(r#"IFERROR(ROUND(AVERAGE(F{r1}:F{rn}), 0), "")"#)),
        &value.clone().set_num_format(r#"0"분""#),
    )?;
    if sheet.judge {
        ws.write_string_with_format(1, 7, "불법", &label)?;
        ws.write_formula_with_format(
            2,
            7,
            Formula::new(format!(r#"COUNTIF(H{r1}:H{rn}, "불법")"#)),
            &value
                .clone()
                .set_num_format(r#"0"회""#)
                .set_font_color(0x1E_7B_34),
        )?;
        ws.add_conditional_format(
            2,
            7,
            2,
            7,
            &ConditionalFormatFormula::new()
                .set_rule("$H$3>0")
                .set_format(Format::new().set_font_color(ILLEGAL)),
        )?;
    }
    Ok(())
}

/// 분석 결과를 노선별 탭으로 쓴다 (원본 【5-A】 v2.4). `widths`는 첫 데이터 시트의 열 폭.
fn write_route_sheets(
    wb: &mut Workbook,
    analysis: &Analysis,
    widths: &[(u16, f64)],
) -> Result<(), rust_xlsxwriter::XlsxError> {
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
        // 정류소 순번("… · 23번째")·"판정 불가"가 잘리지 않는 폭 (D093)
        let stop = widths
            .iter()
            .find(|&&(c, _)| c == 2)
            .map_or(0.0, |&(_, w)| w);
        set_width(ws, 2, stop.max(42.0))?;
        set_width(ws, 6, 13.0)?; // "바퀴 수 미달"이 잘리지 않는 폭
        if sheet.judge {
            set_width(ws, 7, 10.0)?;
        }
        if sheet.rows.iter().any(crate::analyze::is_missing) {
            // 누락 행 근처의 다른 수식에 초록 삼각형이 뜨지 않게
            ws.ignore_error_range(1, 5, last_row, last_col, IgnoreError::FormulaDiffers)?;
        }
    }
    Ok(())
}

/// 실시간·완료 기록 파일을 쓴다 (원본 【6-39】 `_core_excel_save`의 쓰기, 【6-41】 `_axs`).
/// 탭 순서: 노선별 분석 탭(`analysis`, `_완료`, D092) → `sheets`(시트 이름, 기록들) → 관찰이 있으면 [`OBSERVED_SHEET`] (D093).
/// 출처는 분석 탭이 있으면 맨 뒤(D101), 없으면(실시간 파일) 원본처럼 맨 앞. 기록이 없는 시트는 머리글만 쓰고 꾸미지 않는다(원본 빈 표).
///
/// # Errors
/// 시트 이름·쓰기 오류.
pub fn write_live(
    sheets: &[(String, Vec<&Record>)],
    observed: &[&Record],
    analysis: Option<&Analysis>,
    source: Option<&Source>,
    path: &Path,
) -> Result<(), rust_xlsxwriter::XlsxError> {
    let mut wb = Workbook::new();
    // 실시간 파일은 원본처럼 출처가 맨 앞
    if let (Some(src), None) = (source, analysis) {
        write_source_sheet(&mut wb, src)?;
    }
    if let Some(analysis) = analysis {
        // 첫 데이터 시트의 열 폭을 이어받는다 (원본 v2.4는 원본 파일의 열 폭을 복사)
        let first = sheets
            .iter()
            .find(|(_, rows)| !rows.is_empty())
            .map_or_else(Vec::new, |(_, rows)| data_widths(rows, DATA_COLS));
        match analysis.form {
            Form::V24 => write_route_sheets(&mut wb, analysis, &first)?,
            Form::Trips => write_trip_sheets(&mut wb, analysis)?,
        }
    }
    let header = Format::new()
        .set_bold()
        .set_font_size(11)
        .set_pattern(FormatPattern::Solid)
        .set_background_color(0x00DD_EBF7)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let observed = (!observed.is_empty()).then_some((OBSERVED_SHEET, observed));
    let all = sheets.iter().map(|(n, r)| (n.as_str(), r.as_slice()));
    for (name, rows) in all.chain(observed) {
        let ws = wb.add_worksheet();
        ws.set_name(name)?;
        let cols = if name == OBSERVED_SHEET {
            OBSERVED_COLS
        } else {
            DATA_COLS
        };
        for (c, h) in (0u16..).zip(cols) {
            if rows.is_empty() {
                ws.write_string(0, c, h)?;
            } else {
                ws.write_string_with_format(0, c, h, &header)?;
            }
        }
        for (r, rec) in (1u32..).zip(rows) {
            for (c, v) in (0u16..).zip(rec.cells()) {
                ws.write_string(r, c, v)?;
            }
        }
        if rows.is_empty() {
            continue;
        }
        for (c, w) in data_widths(rows, cols) {
            set_width(ws, c, w)?;
        }
    }
    if let (Some(src), Some(_)) = (source, analysis) {
        write_source_sheet(&mut wb, src)?;
    }
    wb.save(path)
}

/// 기록 시트 A~E열 폭 (원본 _axs의 cw: 열별 덧셈, 운행시작/종료는 분석 파일과 같은 18 고정).
fn data_widths(rows: &[&Record], cols: [&str; 5]) -> Widths {
    (0u16..)
        .zip(cols)
        .map(|(c, h)| {
            let i = usize::from(c);
            let longest = rows
                .iter()
                .map(|r| r.cells()[i].chars().count())
                .chain([h.chars().count()])
                .max()
                .unwrap_or(0);
            let width = match c {
                0 => longest + 1,
                1 => 18,
                // 한글이 많으면 원본 덧셈보다 넓게 (순번·`기록 중지`가 붙은 칸, D101)
                2 => rows
                    .iter()
                    .map(|r| text_width(&r.stop))
                    .fold(text_width(h), usize::max)
                    .saturating_add(4)
                    .max(longest + 15),
                3 => longest + 8,
                _ => longest + 5,
            };
            #[expect(clippy::cast_precision_loss, reason = "열 폭은 255 이하")]
            (c, width as f64)
        })
        .collect()
}

/// 엑셀 열 폭 단위로 잰 글자 폭: 한글·한자 등 넓은 글자는 2, 나머지는 1.
fn text_width(s: &str) -> usize {
    s.chars().map(|c| if c >= '\u{1100}' { 2 } else { 1 }).sum()
}

/// 출처 시트를 지금 위치(맨 뒤, D101)에 쓴다. URL이 든 칸에는 링크를 건다.
fn write_source_sheet(wb: &mut Workbook, src: &Source) -> Result<(), rust_xlsxwriter::XlsxError> {
    let target = format!(
        "대진여객 선택 노선 {}개 ({})",
        src.routes.len(),
        src.routes.join("·")
    );
    let rows = [
        ("■ 출처 표시", ""),
        ("출처", "서울특별시(미래첨단교통과)"),
        ("제공처", "공공데이터포털"),
        ("", "https://www.data.go.kr"),
        (
            "이용허락범위",
            "공공누리 제1유형(출처표시) / 제3자 권리 포함 : 저작권 표시",
        ),
        (
            "이용 데이터셋",
            "서울특별시_버스위치정보조회 서비스 (15000332)",
        ),
        ("", "https://www.data.go.kr/data/15000332/openapi.do"),
        ("", "서울특별시_버스도착정보조회 서비스 (15000314)"),
        ("", "https://www.data.go.kr/data/15000314/openapi.do"),
        ("", "서울특별시_정류소정보조회 서비스 (15000303)"),
        ("", "https://www.data.go.kr/data/15000303/openapi.do"),
        ("", "서울특별시_노선정보조회 서비스 (15000193)"),
        ("", "https://www.data.go.kr/data/15000193/openapi.do"),
        ("", ""),
        ("■ 수집 방법", ""),
        ("수집 프로그램", src.program.as_str()),
        ("수집 대상", target.as_str()),
        ("소스 코드", "https://github.com/metapbl/DBR"),
        ("", ""),
        ("■ 유의사항", ""),
        (
            "",
            "실시간 API 응답을 기록한 것으로 통신 상태에 따라 누락·오차가 있을 수 있습니다.",
        ),
        (
            "",
            "본 자료를 외부에 제공·공표할 때에는 위 출처를 함께 표기하시기 바랍니다.",
        ),
    ];
    let bold = Format::new().set_bold();
    let link = Format::new()
        .set_font_color(0x0005_63C1)
        .set_underline(FormatUnderline::Single);
    let ws = wb.add_worksheet();
    ws.set_name(SOURCE_SHEET)?;
    for (r, (a, b)) in (0u32..).zip(rows) {
        if a.starts_with('■') {
            ws.write_string_with_format(r, 0, a, &bold)?;
        } else if !a.is_empty() {
            ws.write_string(r, 0, a)?;
        }
        if let Some(url) = find_url(b) {
            ws.write_url_with_format(r, 1, Url::new(url).set_text(b), &link)?;
        } else if !b.is_empty() {
            ws.write_string(r, 1, b)?;
        }
    }
    set_width(ws, 0, 18.0)?;
    set_width(ws, 1, 78.0)
}

/// 글자 안의 첫 URL (원본 정규식 `https?://\S+`).
fn find_url(text: &str) -> Option<&str> {
    let start = ["http://", "https://"]
        .iter()
        .filter_map(|p| text.find(p))
        .min()?;
    let rest = &text[start..];
    Some(rest.split(char::is_whitespace).next().unwrap_or(rest))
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
