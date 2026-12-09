//! 노선 지도 (원본 【4】, F4). 선은 두 겹(D050), 버스는 일반·저상 아이콘 파일(D051).
//! 좌표 계산은 원본 【4-6】【4-14】와 같고, 그리기는 egui painter로 한다.

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_4;

use dbr_core::api::Item;
use dbr_core::judge::{Route, Stop};
use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Id, Pos2, Rect, RichText, Sense, Stroke,
    TextureHandle, Ui, Vec2, emath::Rot2, epaint::TextShape, pos2, vec2,
};

use crate::images;

// 원본 【2-8】 크기 (화면 점)
const STOPS_PER_ROW: usize = 15;
const CELL_W: f32 = 42.0;
const CELL_H: f32 = 70.0;
const PAD_X: f32 = 55.0;
const PAD_Y: f32 = 110.0;
const CIRCLE_R: f32 = 8.0;
const CIRCLE_R_SPECIAL: f32 = 13.0;
const TEXT_X_OFFSET: f32 = -1.0;
const FONT_CAP: f32 = 150.0;
const MIN_MAP_WIDTH: f32 = 600.0;
/// 선 두께 (원본 3px, D050 두 겹 모두)
const LINE: f32 = 3.0;
/// 버스 아이콘 크기 (D051 약 32px, 원본 25px)
const ICON: f32 = 32.0;
/// 도착 예정 표 높이 (원본 65px)
const TABLE_H: f32 = 65.0;
/// 회차 이후 선 어둡게 (원본 `darken_color(.., 0.58)`)
const AFTER_TURN: f64 = 0.58;
/// Qt 글자 상자의 안쪽 여백 (`QGraphicsTextItem` 문서 여백 4px). 원본 `setPos`는 이 상자 기준이다
const TEXT_MARGIN: f32 = 4.0;

/// 원본 pt → 화면 점 (96 DPI)
fn pt(size: f32) -> f32 {
    size * 96.0 / 72.0
}

/// 개수 → 좌표 계산용 수 (정류소·행 수는 몇백 이하)
fn f(n: usize) -> f32 {
    u16::try_from(n).map_or(f32::from(u16::MAX), f32::from)
}

/// 노선 종류 이름 (원본 【2-6】 `ROUTE_TYPE_LABEL`)
fn type_label(rtype: &str) -> &'static str {
    match rtype {
        "1" => "공항",
        "2" => "마을",
        "3" => "간선",
        "4" => "지선",
        "5" => "순환",
        "6" => "광역",
        "7" => "인천",
        "8" => "경기",
        "9" => "폐지",
        "0" => "공용",
        _ => "기타",
    }
}

/// 노선 색 (원본 【2-6】, 간선·지선·순환·광역은 D050 값)
pub fn route_color(rtype: &str) -> Color32 {
    match rtype {
        "1" => Color32::from_rgb(0xC8, 0xA0, 0x00),
        "2" => Color32::from_rgb(0x6D, 0xBF, 0x67),
        "3" => Color32::from_rgb(0x00, 0x68, 0xB7),
        "4" => Color32::from_rgb(0x53, 0xB3, 0x32),
        "5" => Color32::from_rgb(0xF2, 0xB7, 0x0A),
        "6" => Color32::from_rgb(0xE6, 0x00, 0x12),
        "7" | "8" => Color32::from_rgb(0x20, 0xB2, 0xAA),
        "9" => Color32::from_rgb(0x88, 0x88, 0x88),
        _ => Color32::from_rgb(0x33, 0x33, 0x33),
    }
}

/// 원본 【3-2】 `darken_color`: HSV 명도만 `factor`배 (파이썬 colorsys와 같은 계산)
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    reason = "colorsys처럼 같은 값 비교, 0~1 값을 원본 int(x*255)처럼 자른다"
)]
pub fn darken(color: Color32, factor: f64) -> Color32 {
    let [red, green, blue] = [color.r(), color.g(), color.b()].map(|c| f64::from(c) / 255.0);
    let (maxc, minc) = (red.max(green).max(blue), red.min(green).min(blue));
    let value = (maxc * factor).max(0.0);
    let rgb = if maxc == minc {
        (value, value, value)
    } else {
        // colorsys.rgb_to_hsv → hsv_to_rgb
        let range = maxc - minc;
        let sat = range / maxc;
        let (rc, gc, bc) = (
            (maxc - red) / range,
            (maxc - green) / range,
            (maxc - blue) / range,
        );
        let hue = if red == maxc {
            bc - gc
        } else if green == maxc {
            2.0 + rc - bc
        } else {
            4.0 + gc - rc
        };
        let hue = (hue / 6.0).rem_euclid(1.0);
        let sector = (hue * 6.0) as i32;
        let frac = hue * 6.0 - f64::from(sector);
        let low = value * (1.0 - sat);
        let fall = value * (1.0 - sat * frac);
        let rise = value * (1.0 - sat * (1.0 - frac));
        match sector % 6 {
            0 => (value, rise, low),
            1 => (fall, value, low),
            2 => (low, value, rise),
            3 => (low, fall, value),
            4 => (rise, low, value),
            _ => (value, low, fall),
        }
    };
    let byte = |c: f64| (c * 255.0) as u8;
    Color32::from_rgb(byte(rgb.0), byte(rgb.1), byte(rgb.2))
}

/// 구간 속도 색 (원본 【4-13】 경계 10·20 km/h, 색은 D050: 라이트·다크에서 3:1 이상).
/// 속도가 없으면(음수) `None`
pub fn speed_color(speed: Option<f64>, dark: bool) -> Option<Color32> {
    let speed = speed.filter(|s| *s >= 0.0)?;
    let [red, yellow, green] = if dark {
        [
            Color32::from_rgb(0xFF, 0x5C, 0x5C),
            Color32::from_rgb(0xFF, 0xD2, 0x3F),
            Color32::from_rgb(0x3D, 0xDC, 0x84),
        ]
    } else {
        [
            Color32::from_rgb(0xD7, 0x26, 0x3D),
            Color32::from_rgb(0xC7, 0x77, 0x00),
            Color32::from_rgb(0x1A, 0x8F, 0x3C),
        ]
    };
    Some(if speed < 10.0 {
        red
    } else if speed < 20.0 {
        yellow
    } else {
        green
    })
}

/// 배치 (원본 【4-6】 `_calc_layout`): 한 행 정류소 수, 칸 크기, 글자 pt
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub per_row: usize,
    pub cell_w: f32,
    pub cell_h: f32,
    pub font: f32,
}

pub fn grid(n: usize, view_w: f32, view_h: f32) -> Grid {
    let usable_w = view_w.max(MIN_MAP_WIDTH) - PAD_X * 2.0 - 20.0;
    let usable_h = view_h - PAD_Y - 60.0;
    if n == 0 || usable_w <= 0.0 || usable_h <= 0.0 {
        return Grid {
            per_row: STOPS_PER_ROW,
            cell_w: CELL_W,
            cell_h: CELL_H,
            font: 6.0,
        };
    }
    // 원본 max(5, int(usable_w // CELL_W)) → 최대 15 → 정류소 수 이하
    let fit = (1..=STOPS_PER_ROW)
        .rev()
        .find(|k| f(*k) * CELL_W <= usable_w)
        .unwrap_or(0);
    let per_row = fit.max(5).min(n);
    let cell_w = usable_w / f(per_row);
    let rows = n.div_ceil(per_row);
    let cell_h = (usable_h / f(rows)).min(cell_w).max(CELL_H);
    let font = if cell_w <= CELL_W {
        6.0
    } else if cell_w >= FONT_CAP {
        10.0
    } else {
        (6.0 + (cell_w - CELL_W) / (FONT_CAP - CELL_W) * 4.0).floor()
    };
    Grid {
        per_row,
        cell_w,
        cell_h,
        font,
    }
}

/// 정류소 좌표: 뱀 모양, 짝수 행 왼→오·홀수 행 오→왼 (원본 【4-14】 ③)
pub fn coords(n: usize, g: &Grid) -> Vec<Pos2> {
    (0..n)
        .map(|i| {
            let (row, col) = (i / g.per_row, i % g.per_row);
            let col = if row.is_multiple_of(2) {
                col
            } else {
                g.per_row - 1 - col
            };
            pos2(PAD_X + f(col) * g.cell_w, PAD_Y + f(row) * g.cell_h)
        })
        .collect()
}

/// 선 하나 (그리기 명령)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub from: Pos2,
    pub to: Pos2,
    pub color: Color32,
}

/// 정류소 사이 선 (D050): 아래 노선 색(회차 이후 어둡게), 속도가 있으면 바로 붙은 위쪽
/// (행을 넘는 세로 구간은 바깥쪽)에 속도 색. 구간 i의 속도는 순번 i+2 (원본 `_speed_color(i + 2)`)
pub fn lines(
    at: &[Pos2],
    g: &Grid,
    turn: Option<usize>,
    speeds: &HashMap<i64, f64>,
    route: Color32,
    dark: bool,
) -> Vec<Line> {
    let dimmed = darken(route, AFTER_TURN);
    let mut out = Vec::new();
    for i in 0..at.len().saturating_sub(1) {
        let (a, b) = (at[i], at[i + 1]);
        let row = i / g.per_row;
        let (to, shift) = if row == (i + 1) / g.per_row {
            (b, vec2(0.0, -LINE))
        } else {
            let out = if row.is_multiple_of(2) { LINE } else { -LINE };
            (pos2(a.x, b.y), vec2(out, 0.0))
        };
        let color = if turn.is_some_and(|t| i >= t) {
            dimmed
        } else {
            route
        };
        out.push(Line { from: a, to, color });
        let seq = i64::try_from(i + 2).unwrap_or(i64::MAX);
        if let Some(color) = speed_color(speeds.get(&seq).copied(), dark) {
            out.push(Line {
                from: a + shift,
                to: to + shift,
                color,
            });
        }
    }
    out
}

/// 원본 `float(x)` 실패하면 0
fn number(text: &str) -> f32 {
    text.trim().parse().unwrap_or(0.0)
}

fn text<'a>(item: &'a Item, tag: &str) -> &'a str {
    item.get(tag).map_or("", String::as_str)
}

/// 지도에 놓인 버스 (원본 【4-14】 ⑥ `bus_draw_list`)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// 위치 조회 항목 순서
    pub index: usize,
    pub at: Pos2,
    /// 지난 정류소 위치 (도착 예정 표 정렬)
    pub from: usize,
    pub ratio: f32,
    /// 번호 글자 밀어내기
    pub shift: f32,
}

/// 버스 위치: 지난 정류소와 다음 정류소 사이를 구간 거리 비율로 나누고, 같은 줄에서
/// 번호 글자가 겹치면 오른쪽으로 민다 (원본 【4-14】 ⑥). 정류소를 못 찾은 버스는 뺀다
pub fn place(stations: &[Stop], at: &[Pos2], g: &Grid, buses: &[Item]) -> Vec<Placed> {
    let n = stations.len();
    let mut placed: Vec<Placed> = buses
        .iter()
        .enumerate()
        .filter_map(|(index, bus)| {
            let last = text(bus, "lastStnId");
            let from = stations.iter().position(|s| s.id == last)?;
            let to = if from + 1 < n { from + 1 } else { from };
            let gone = number(text(bus, "sectDist")) * 1000.0;
            let span = number(&stations[to].dist);
            let ratio = if span > 0.0 && to != from {
                (gone / span).min(1.0)
            } else {
                0.0
            };
            let (a, b) = (at[from], at[to]);
            let at = if from / g.per_row == to / g.per_row {
                pos2(a.x + (b.x - a.x) * ratio, a.y)
            } else {
                pos2(a.x, a.y + (b.y - a.y) * ratio)
            };
            Some(Placed {
                index,
                at,
                from,
                ratio,
                shift: 0.0,
            })
        })
        .collect();
    let y_step = 12.0 + g.font;
    let sep = 15.0 + (g.font - 6.0) * 3.0;
    // 원본 round()는 반올림이 짝수 쪽이다
    let line = |p: &Placed| (p.at.y / y_step).round_ties_even();
    let mut order: Vec<usize> = (0..placed.len()).collect();
    order.sort_by(|&a, &b| {
        line(&placed[a])
            .total_cmp(&line(&placed[b]))
            .then(placed[a].at.x.total_cmp(&placed[b].at.x))
    });
    let mut prev: Option<(f32, f32)> = None;
    for i in order {
        let key = line(&placed[i]);
        let x = placed[i].at.x;
        let shift = match prev {
            Some((k, px)) if k.total_cmp(&key).is_eq() && x - px < sep => sep - (x - px),
            _ => 0.0,
        };
        placed[i].shift = shift;
        prev = Some((key, x + shift));
    }
    placed
}

/// 원본 【3-3】 `truncate_name`
fn short_name(name: &str) -> String {
    if name.chars().count() <= 8 {
        name.to_owned()
    } else {
        name.chars().take(7).chain("..".chars()).collect()
    }
}

/// 원본 【3-4】 `fmt_bus_no`: "1234사5678" → "서울 1234 사 5678", 그 밖은 "서울 {번호}"
pub fn plate(raw: &str) -> String {
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if let Some((a, b)) = raw.trim().split_once('사')
        && digits(a)
        && digits(b)
    {
        return format!("서울 {a} 사 {b}");
    }
    format!("서울 {raw}")
}

/// 원본 【3-5】 `format_remain_time`
pub fn remain(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 {
        format!("{h}시간 {m}분 {s}초")
    } else if m > 0 {
        format!("{m}분 {s}초")
    } else {
        format!("{s}초")
    }
}

/// 번호판에서 "서울"을 뺀 번호 (원본 `rpn`)
fn car(bus: &Item) -> String {
    text(bus, "plainNo").replace("서울", "").trim().to_owned()
}

fn is_last(bus: &Item) -> bool {
    text(bus, "islastyn") == "1"
}

fn is_low(bus: &Item) -> bool {
    text(bus, "busType") == "1"
}

/// 말풍선 글 (원본 【4-14】 ⑥ `tip`). 혼잡도 태그는 API 철자 `congetion`
pub fn tip(bus: &Item, rtype: &str, secs: u64) -> String {
    let code = text(bus, "congetion").trim();
    let crowd = if rtype == "6" {
        match code {
            "" | "0" | "99" => String::new(),
            _ => code
                .parse::<i64>()
                .map_or_else(|_| String::new(), |n| format!("잔여{n}석")),
        }
    } else {
        match code {
            "3" => "여유",
            "4" => "보통",
            "5" => "혼잡",
            _ => "",
        }
        .to_owned()
    };
    let mut parts = plate(&car(bus));
    if !crowd.is_empty() {
        parts += "  ";
        parts += &crowd;
    }
    if is_low(bus) {
        parts += "  ( 저상 )";
    }
    if is_last(bus) {
        parts += "  [ 막차 ]";
    }
    format!("{parts}\n종점도착까지 남은 시간 : {}", remain(secs))
}

/// 도착 예정 표에 넣을 버스 (원본 【4-15】): 종점에 가까운 순, 막차는 맨 오른쪽 한 대,
/// 표 너비에 들어가는 만큼. `placed`의 위치들
pub fn arrivals(placed: &[Placed], buses: &[Item], table_w: f32) -> Vec<usize> {
    let mut sorted: Vec<usize> = (0..placed.len()).collect();
    sorted.sort_by(|&a, &b| {
        (placed[b].from, placed[b].ratio)
            .partial_cmp(&(placed[a].from, placed[a].ratio))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let width = if table_w < 200.0 { 700.0 } else { table_w };
    let room = (width - 160.0).max(100.0);
    let max_cols = (1..=64)
        .take_while(|k| f(*k) * 100.0 <= room)
        .count()
        .max(1);
    let last = sorted
        .iter()
        .copied()
        .find(|&i| is_last(&buses[placed[i].index]));
    let normal = sorted
        .iter()
        .copied()
        .filter(|&i| !is_last(&buses[placed[i].index]));
    match last {
        Some(l) => normal.take(max_cols - 1).chain([l]).collect(),
        None => normal.take(max_cols).collect(),
    }
}

/// 화면 배율에 맞는 아이콘 (D051): 1.5배 미만이면 32px, 그 이상이면 64px
pub fn icon_index(pixels_per_point: f32) -> usize {
    usize::from(pixels_per_point >= 1.5)
}

/// 노선 하나의 지도 자료
pub struct RouteMap {
    pub route: Route,
    speeds: HashMap<i64, f64>,
    buses: Vec<Item>,
    /// 버스별 종점까지 남은 초 (1초마다 줄어든다, 원본 `_bus_seconds`)
    secs: Vec<u64>,
}

impl RouteMap {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            speeds: HashMap::new(),
            buses: Vec::new(),
            secs: Vec::new(),
        }
    }

    /// 원본 `set_sect_speeds`·`update_buses`
    pub fn update(&mut self, speeds: HashMap<i64, f64>, buses: Vec<Item>) {
        self.speeds = speeds;
        self.secs = buses
            .iter()
            .map(|b| text(b, "lastStTm").trim().parse().unwrap_or(0))
            .collect();
        self.buses = buses;
    }

    /// 원본 `_slot_clear_map`: 버스만 지운다
    pub fn clear(&mut self) {
        self.buses.clear();
        self.secs.clear();
    }

    /// 원본 【4-16】 `_tick_countdown`
    pub fn tick(&mut self) {
        for s in &mut self.secs {
            *s = s.saturating_sub(1);
        }
    }
}

/// 버스 아이콘 그림 (일반·저상 × 32·64px)
pub struct Icons {
    bus: [TextureHandle; 2],
    low: [TextureHandle; 2],
}

impl Icons {
    pub fn load(ctx: &egui::Context) -> Self {
        let texture = |name: &str, png: &[u8]| {
            let image = eframe::icon_data::from_png_bytes(png).unwrap_or_default();
            let size = [image.width as usize, image.height as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
            ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
        };
        Self {
            bus: [
                texture("bus_32", images::BUS[0]),
                texture("bus_64", images::BUS[1]),
            ],
            low: [
                texture("bus_low_32", images::BUS_LOW[0]),
                texture("bus_low_64", images::BUS_LOW[1]),
            ],
        }
    }
}

/// 굵은 글꼴 (없으면 보통 글꼴로 등록돼 있다, `app::load_fonts`)
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Qt 글자 상자 왼쪽 위 `origin`에 -45° 돌린 글자 (원본 `setRotation(-45)` + `setPos`)
fn slanted(ui: &Ui, origin: Pos2, text: &str, font: FontId, color: Color32) {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let turn = Rot2::from_angle(-FRAC_PI_4);
    let pos = origin + turn * Vec2::splat(TEXT_MARGIN);
    painter.add(TextShape::new(pos, galley, color).with_angle(-FRAC_PI_4));
}

/// 선·↓·정류소 원과 이름 (원본 【4-14】 ④⑤⑦)
fn paint_route(ui: &Ui, map: &RouteMap, layout: &Grid, at: &[Pos2], origin: Vec2) {
    let painter = ui.painter();
    let visuals = ui.visuals();
    let (text_color, weak) = (visuals.text_color(), visuals.weak_text_color());
    let stations = &map.route.stations;
    let n = stations.len();
    let rows = n.div_ceil(layout.per_row);
    let color = route_color(&map.route.rtype);
    let dimmed = darken(color, AFTER_TURN);
    let turn = stations.iter().position(|s| s.turn);
    let dark = visuals.dark_mode;
    for line in lines(at, layout, turn, &map.speeds, color, dark) {
        painter.line_segment(
            [line.from + origin, line.to + origin],
            Stroke::new(LINE, line.color),
        );
    }
    // 행을 넘는 곳의 ↓ (원본 【4-14】 ⑦)
    for row in 0..rows - 1 {
        let (y, next) = (
            PAD_Y + f(row) * layout.cell_h,
            PAD_Y + f(row + 1) * layout.cell_h,
        );
        let x = if row.is_multiple_of(2) {
            PAD_X + f(layout.per_row - 1) * layout.cell_w - 3.0
        } else {
            PAD_X - 22.0
        };
        let last = ((row + 1) * layout.per_row - 1).min(n - 1);
        let arrow = if turn.is_some_and(|t| last >= t) {
            dimmed
        } else {
            color
        };
        painter.text(
            pos2(x + TEXT_MARGIN, f32::midpoint(y, next) - 10.0 + TEXT_MARGIN) + origin,
            Align2::LEFT_TOP,
            "↓",
            bold(pt(11.0)),
            arrow,
        );
    }
    for (i, (stop, spot)) in stations.iter().zip(at).enumerate() {
        let p = *spot + origin;
        let special = if stop.turn {
            Some("회차")
        } else if i == 0 {
            Some("출발")
        } else if i == n - 1 {
            Some("종점")
        } else {
            None
        };
        let (label, label_color, font, r) = if let Some(word) = special {
            // 원본: 흰 원에 노선 색 굵은 글자 (D050 노선 색)
            painter.circle(p, CIRCLE_R_SPECIAL, Color32::WHITE, Stroke::new(2.0, color));
            (
                word.to_owned(),
                color,
                bold(pt(layout.font + 1.0)),
                CIRCLE_R_SPECIAL,
            )
        } else {
            let ring = if turn.is_some_and(|t| i > t) {
                dimmed
            } else {
                color
            };
            painter.circle(
                p,
                CIRCLE_R,
                visuals.extreme_bg_color,
                Stroke::new(2.0, ring),
            );
            let font = FontId::proportional(pt(layout.font));
            ((i + 1).to_string(), text_color, font, CIRCLE_R)
        };
        painter.text(p, Align2::CENTER_CENTER, label, font.clone(), label_color);
        let name_color = if special.is_some() { label_color } else { weak };
        slanted(
            ui,
            pos2(p.x + TEXT_X_OFFSET, p.y - r - 2.0),
            &short_name(&stop.name),
            font,
            name_color,
        );
    }
}

/// 버스 아이콘·번호·[막차]와 말풍선 (원본 【4-14】 ⑥, 【4-3】; 클릭 고정은 F11)
fn paint_buses(
    ui: &Ui,
    map: &RouteMap,
    icons: &Icons,
    placed: &[Placed],
    layout: &Grid,
    response: &egui::Response,
    pinned: &mut Option<String>,
) {
    let painter = ui.painter();
    let text_color = ui.visuals().text_color();
    let origin = response.rect.min.to_vec2();
    let icon = icon_index(ui.ctx().pixels_per_point());
    let route = &map.route;
    let mut hovered = None;
    let hover_at = response.hover_pos();
    for b in placed {
        let bus = &map.buses[b.index];
        let p = b.at + origin;
        let rect = Rect::from_center_size(p, Vec2::splat(ICON));
        let texture = if is_low(bus) {
            &icons.low[icon]
        } else {
            &icons.bus[icon]
        };
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        slanted(
            ui,
            pos2(p.x - 2.0 + b.shift, p.y - 18.0),
            &car(bus),
            bold(pt(layout.font + 3.0)),
            text_color,
        );
        if is_last(bus) {
            painter.text(
                pos2(p.x - 18.0 + b.shift + TEXT_MARGIN, p.y + 7.0 + TEXT_MARGIN),
                Align2::LEFT_TOP,
                "[막차]",
                bold(pt(layout.font + 2.0)),
                text_color,
            );
        }
        if hover_at.is_some_and(|q| rect.contains(q)) {
            hovered = Some(*b);
        }
    }
    if response.clicked() {
        *pinned = hovered.map(|b| text(&map.buses[b.index], "vehId").to_owned());
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        *pinned = None;
    }
    let bubble = |id: &str, b: &Placed, at: Pos2| {
        let words = tip(&map.buses[b.index], &route.rtype, map.secs[b.index]);
        egui::Area::new(Id::unique(("bus_tip", id)))
            .order(egui::Order::Tooltip)
            .fixed_pos(at + vec2(12.0, 12.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(words));
            });
    };
    let pinned_bus = pinned.as_ref().and_then(|id| {
        placed
            .iter()
            .find(|b| text(&map.buses[b.index], "vehId") == id)
    });
    if let Some(b) = pinned_bus {
        bubble("pinned", b, b.at + origin);
    }
    if let (Some(b), Some(q)) = (hovered, hover_at)
        && pinned_bus.is_none_or(|p| p.index != b.index)
    {
        bubble("hover", &b, q);
    }
}

/// 노선 지도와 도착 예정 표를 그린다. `pinned`: 클릭해 고정한 말풍선의 차량 ID
pub fn show(ui: &mut Ui, map: &RouteMap, icons: &Icons, pinned: &mut Option<String>) {
    let text_color = ui.visuals().text_color();
    let route = &map.route;
    let stations = &route.stations;
    let n = stations.len();
    let view = ui.available_size();
    let map_h = (view.y - TABLE_H).max(CELL_H);
    let layout = grid(n, view.x, map_h);
    let rows = n.div_ceil(layout.per_row).max(1);
    let total_w = PAD_X * 2.0 + f(layout.per_row - 1) * layout.cell_w + 20.0;
    let total_h = if n == 0 {
        200.0
    } else {
        PAD_Y + f(rows - 1) * layout.cell_h + 60.0
    };
    let at = coords(n, &layout);
    let placed = place(stations, &at, &layout, &map.buses);
    egui::ScrollArea::both()
        .id_salt("route_map")
        .max_height(map_h)
        .auto_shrink(false)
        .show(ui, |ui| {
            // 지도 밖 빈 곳을 눌러도 말풍선이 닫히게 보이는 영역 전체를 받는다
            let size = vec2(total_w, total_h).max(ui.available_size());
            let (response, painter) = ui.allocate_painter(size, Sense::click());
            let origin = response.rect.min.to_vec2();
            let info = format!(
                "[{}] {} | 총 {n}개 정류소 | 노선 총 길이 약 {}km | 현재 운행중인 버스 {}대",
                type_label(&route.rtype),
                route.name,
                if route.length.is_empty() {
                    "?"
                } else {
                    &route.length
                },
                map.buses.len(),
            );
            painter.text(
                pos2(total_w / 2.0, 10.0 + TEXT_MARGIN) + origin,
                Align2::CENTER_TOP,
                info,
                bold(pt(11.0)),
                text_color,
            );
            if n == 0 {
                painter.text(
                    pos2(total_w / 2.0, 110.0 + TEXT_MARGIN) + origin,
                    Align2::CENTER_TOP,
                    "정류소 정보가 없습니다.",
                    FontId::proportional(pt(11.0)),
                    text_color,
                );
                return;
            }
            paint_route(ui, map, &layout, &at, origin);
            paint_buses(ui, map, icons, &placed, &layout, &response, pinned);
        });
    arrival_table(ui, map, &placed);
}

/// 종점 도착 예정 표 (원본 【4-15】, 글자는 9pt 이상 F11)
fn arrival_table(ui: &mut Ui, map: &RouteMap, placed: &[Placed]) {
    let cols = arrivals(placed, &map.buses, ui.available_width());
    ui.allocate_ui(vec2(ui.available_width(), TABLE_H), |ui| {
        if cols.is_empty() {
            return;
        }
        egui::Grid::new("arrivals")
            .striped(true)
            .spacing([0.0, 4.0])
            .show(ui, |ui| {
                let cell = |ui: &mut Ui, w: f32, t: RichText| {
                    ui.add_sized([w, 22.0], egui::Label::new(t));
                };
                cell(
                    ui,
                    160.0,
                    RichText::new("종점 도착 예정 버스 번호").strong(),
                );
                for &i in &cols {
                    let bus = &map.buses[placed[i].index];
                    let name = if is_last(bus) {
                        format!("{} (막차)", car(bus))
                    } else {
                        car(bus)
                    };
                    cell(ui, 100.0, RichText::new(name).strong());
                }
                ui.end_row();
                cell(ui, 160.0, RichText::new("종점 도착까지 남은 시간").strong());
                for &i in &cols {
                    cell(ui, 100.0, RichText::new(remain(map.secs[placed[i].index])));
                }
                ui.end_row();
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 기준값의 정류소: S0..S39, 구간 거리 300 + (i*37)%200 m (첫 정류소는 빈 값)
    fn stations() -> Vec<Stop> {
        (0..40)
            .map(|i: u64| Stop {
                seq: i + 1,
                name: format!("정류소{i}"),
                id: format!("S{i}"),
                dist: if i == 0 {
                    String::new()
                } else {
                    (300 + (i * 37) % 200).to_string()
                },
                ..Stop::default()
            })
            .collect()
    }

    fn bus(last: &str, sect: &str) -> Item {
        [("lastStnId", last), ("sectDist", sect)]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect()
    }

    fn buses() -> Vec<Item> {
        [
            ("S3", "0.15"),
            ("S3", "0.2"),
            ("S14", "0.1"),
            ("S39", "0.3"),
            ("S20", "0.5"),
            ("X", "0.1"),
            ("S4", "abc"),
            ("S16", "0.05"),
        ]
        .into_iter()
        .map(|(l, s)| bus(l, s))
        .collect()
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn map_layout_is_a_snake_of_15_per_row() {
        // 원본 【4-6】 기준값: tools 없이 원본 식을 파이썬으로 돌린 값 (넓은 창 1000x600)
        let g = grid(40, 1000.0, 600.0);
        assert_eq!(g.per_row, 15);
        assert!(near(g.cell_w, 58.0) && near(g.cell_h, 70.0) && near(g.font, 6.0));
        let at = coords(40, &g);
        let expect = [
            (0, 55.0, 110.0),
            (1, 113.0, 110.0),
            (14, 867.0, 110.0),
            (15, 867.0, 180.0),
            (29, 55.0, 180.0),
            (30, 55.0, 250.0),
            (39, 577.0, 250.0),
        ];
        for (i, x, y) in expect {
            assert!(near(at[i].x, x) && near(at[i].y, y), "{i}: {:?}", at[i]);
        }
        // 짝수 행은 왼→오, 홀수 행은 오→왼
        assert!(at[0].x < at[1].x && at[15].x > at[16].x && at[30].x < at[31].x);
        // 좁은 창 (420x300 → 최소 600 폭)
        let g = grid(40, 420.0, 300.0);
        assert_eq!(g.per_row, 11);
        assert!(near(g.cell_w, 42.727_272));
        let at = coords(40, &g);
        assert!(near(at[14].x, 354.090_9) && near(at[39].x, 225.909_09) && near(at[39].y, 320.0));
    }

    /// (항목 순서, x, y, 지난 정류소, 비율, 밀어내기)
    type Expect = (usize, f32, f32, usize, f32, f32);

    #[test]
    fn map_buses_interpolate_and_push_apart_like_original() {
        // (항목 순서, x, y, 지난 정류소, 비율, 밀어내기) — 원본 【4-14】 ⑥ 파이썬 기준값
        let cases: [(f32, f32, &[Expect]); 2] = [
            (
                1000.0,
                600.0,
                &[
                    (0, 248.419_64, 110.0, 3, 0.334_821, 0.0),
                    (1, 254.892_86, 110.0, 3, 0.446_429, 8.526_786),
                    (2, 867.0, 125.384_61, 14, 0.219_78, 0.0),
                    (3, 577.0, 250.0, 39, 0.0, 0.0),
                    (4, 519.0, 180.0, 20, 1.0, 0.0),
                    (6, 287.0, 110.0, 4, 0.0, 0.0),
                    (7, 800.185_4, 180.0, 16, 0.151_976, 0.0),
                ],
            ),
            (
                420.0,
                300.0,
                &[
                    (0, 197.487_83, 110.0, 3, 0.334_821, 0.0),
                    (1, 202.256_5, 110.0, 3, 0.446_429, 10.231_331),
                    (2, 344.700_3, 180.0, 14, 0.219_78, 0.0),
                    (3, 225.909_09, 320.0, 39, 0.0, 0.0),
                    (4, 55.0, 180.0, 20, 1.0, 0.0),
                    (6, 225.909_09, 110.0, 4, 0.0, 1.578_734),
                    (7, 262.142_86, 180.0, 16, 0.151_976, 0.0),
                ],
            ),
        ];
        let st = stations();
        for (w, h, expect) in cases {
            let g = grid(40, w, h);
            let placed = place(&st, &coords(40, &g), &g, &buses());
            assert_eq!(placed.len(), expect.len(), "정류소 없는 버스(X)는 빠진다");
            for (p, &(index, x, y, from, ratio, shift)) in placed.iter().zip(expect) {
                assert_eq!((p.index, p.from), (index, from));
                assert!(
                    near(p.at.x, x)
                        && near(p.at.y, y)
                        && near(p.ratio, ratio)
                        && near(p.shift, shift),
                    "{w}: {p:?}"
                );
            }
        }
    }

    #[test]
    fn map_lines_are_route_color_with_speed_color_on_top() {
        let g = grid(40, 1000.0, 600.0);
        let at = coords(40, &g);
        let route = route_color("3");
        // 구간 0(순번 2) 빠름, 구간 1 정보 없음(-1), 구간 14(행 넘김, 순번 16) 느림
        let speeds = HashMap::from([(2, 25.0), (3, -1.0), (16, 5.0)]);
        let all = lines(&at, &g, Some(19), &speeds, route, false);
        assert_eq!(all.len(), 39 + 2, "속도 있는 두 구간만 두 겹");
        // 구간 0: 노선 색 + 바로 위(3px) 초록
        assert_eq!(
            all[0],
            Line {
                from: at[0],
                to: at[1],
                color: route
            }
        );
        assert_eq!(all[1].color, speed_color(Some(25.0), false).expect("초록"));
        assert_eq!(
            (all[1].from, all[1].to),
            (at[0] - vec2(0.0, LINE), at[1] - vec2(0.0, LINE))
        );
        // 구간 1: 노선 색만
        assert_eq!(
            all[2],
            Line {
                from: at[1],
                to: at[2],
                color: route
            }
        );
        // 구간 14: 짝수 행 끝의 세로 구간, 속도 선은 바깥쪽(오른쪽)
        let i = all.iter().position(|l| l.from == at[14]).expect("구간 14");
        assert_eq!(all[i].to, pos2(at[14].x, at[15].y));
        assert_eq!(all[i + 1].from, at[14] + vec2(LINE, 0.0));
        assert_eq!(
            all[i + 1].color,
            speed_color(Some(5.0), false).expect("빨강")
        );
        // 회차(19) 이후 노선 선은 어둡게
        let after = all.iter().find(|l| l.from == at[19]).expect("구간 19");
        assert_eq!(after.color, darken(route, AFTER_TURN));
        assert!(
            all.iter()
                .filter(|l| l.from == at[18])
                .all(|l| l.color == route)
        );
    }

    #[test]
    fn map_colors_match_original_rules() {
        // 원본 【4-13】 경계: 10 미만 빨강, 20 미만 노랑, 그 이상 초록, 음수는 없음
        for dark in [false, true] {
            let c = |s| speed_color(Some(s), dark);
            assert_eq!(c(0.0), c(9.99));
            assert_ne!(c(9.99), c(10.0));
            assert_eq!(c(10.0), c(19.99));
            assert_ne!(c(19.99), c(20.0));
            assert_eq!(c(20.0), c(80.0));
            assert_eq!(c(-1.0), None);
            assert_eq!(speed_color(None, dark), None);
        }
        // 원본 darken_color(.., 0.58) 파이썬 기준값
        for (rgb, dim) in [
            ("#0068B7", "#003C6A"),
            ("#53B332", "#30671C"),
            ("#E60012", "#85000A"),
            ("#F2B70A", "#8C6A05"),
            ("#333333", "#1D1D1D"),
        ] {
            let c = |hex: &str| Color32::from_hex(hex).expect("색");
            assert_eq!(darken(c(rgb), AFTER_TURN), c(dim), "{rgb}");
        }
        assert_eq!(route_color("3"), Color32::from_rgb(0x00, 0x68, 0xB7));
        assert_eq!(route_color("?"), route_color("0"));
    }

    #[test]
    fn map_icon_follows_screen_scale() {
        assert_eq!(icon_index(1.0), 0);
        assert_eq!(icon_index(1.25), 0);
        assert_eq!(icon_index(2.0), 1);
        assert_eq!(images::BUS.len(), 2);
    }

    #[test]
    fn map_texts_match_original_formats() {
        assert_eq!(plate("1234사5678"), "서울 1234 사 5678");
        assert_eq!(plate("74사1234"), "서울 74 사 1234");
        assert_eq!(plate("1234"), "서울 1234");
        assert_eq!(remain(3661), "1시간 1분 1초");
        assert_eq!(remain(125), "2분 5초");
        assert_eq!(remain(45), "45초");
        assert_eq!(short_name("정릉4동주민센터.경국사"), "정릉4동주민센..");
        assert_eq!(short_name("고려대앞"), "고려대앞");
        let mut b = bus("S1", "0");
        for (k, v) in [
            ("plainNo", "서울74사1234"),
            ("congetion", "5"),
            ("busType", "1"),
            ("islastyn", "1"),
        ] {
            b.insert(k.into(), v.into());
        }
        assert_eq!(
            tip(&b, "3", 125),
            "서울 74 사 1234  혼잡  ( 저상 )  [ 막차 ]\n종점도착까지 남은 시간 : 2분 5초"
        );
        b.insert("congetion".into(), "12".into());
        assert!(tip(&b, "6", 0).starts_with("서울 74 사 1234  잔여12석"));
        b.insert("congetion".into(), "99".into());
        assert!(tip(&b, "6", 0).starts_with("서울 74 사 1234  ( 저상 )"));
    }

    #[test]
    fn map_arrivals_put_nearest_first_and_last_bus_at_end() {
        let st = stations();
        let g = grid(40, 1000.0, 600.0);
        let mut list = buses();
        list[0].insert("islastyn".into(), "1".into());
        let placed = place(&st, &coords(40, &g), &g, &list);
        // 표 너비 560 → 버스 4칸: 정류소 39, 20, 16 다음 막차(항목 0)
        let cols = arrivals(&placed, &list, 560.0);
        let order: Vec<usize> = cols.iter().map(|&i| placed[i].index).collect();
        assert_eq!(order, [3, 4, 7, 0]);
        let mut tick = RouteMap::new(Route::default());
        tick.update(
            HashMap::new(),
            vec![[("lastStTm".to_owned(), "2".to_owned())].into()],
        );
        tick.tick();
        tick.tick();
        tick.tick();
        assert_eq!(tick.secs, [0]);
    }
}
