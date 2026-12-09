//! 운행 판정 (원본 【6-19】 노선 준비, 【6-34】 `_process_routes`, 【6-35】 `_record`).
//!
//! 갱신마다 [`Judge::step`]을 부른다. 출발: 버스의 마지막 정류소가 1~4번째 정류소면 운행시작 (30분 안 중복 없음).
//! 도착: 운행 중으로 등록된 버스가 종점에 있으면 운행종료. 운행 시간이 끝난 노선은 첫차 5분 전까지 위치를 묻지 않는다.

use std::collections::HashMap;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};

use crate::api::{Client, Endpoint, Item, Reply};
use crate::xlsx::Record;

/// 노선 검색에서 고르는 운수사 (원본 `CORP_NAME`).
pub const CORP_NAME: &str = "대진여객";

/// 판정이 알리는 일. 화면은 이것으로 로그·기록 표를 만든다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// 운행 기록 한 행. `status`: 로그·기록 표에 쓰는 "[정류소(번호) 출발]" 같은 설명
    Record { record: Record, status: String },
    /// 운행이 끝나 첫차 `first` 5분 전까지 위치 조회를 멈춘다
    Suspended { route: String, first: String },
    /// 모든 인증키가 호출 한도를 넘었다 (하루 1회)
    LimitWarning,
    /// 날짜가 바뀌어 호출 현황을 넘기고 조회 정지를 풀었다
    NewDay,
    /// 노선 검색 실패: 저장된 선택 노선으로 대신한다
    RouteListFailed,
    /// 선택했지만 검색에 없는 노선 이름들
    RoutesGone(Vec<String>),
    /// 정류소 목록을 못 받아 이 노선은 출발·도착을 판정하지 못한다
    NoStations { route: String },
    /// 위치 조회가 실패해(깨진 응답·타임아웃 등) 이번 갱신에서 이 노선을 건너뛴다 (PRD F2, 원본은 로그 없이 건너뜀)
    Skipped { route: String },
}

/// 정류소 하나: 이름, 정류소 번호(arsId), 정류소 ID(station, 위치 응답의 `lastStnId`와 비교).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stop {
    name: String,
    ars: String,
    id: String,
}

/// 판정에 쓰는 노선 정보 (원본 `_load_route_detail`의 반환 중 판정에 쓰는 것).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub name: String,
    pub id: String,
    /// 정류소 수, 목록을 못 받으면 100 (도착 조회 구간 끝)
    stop_count: usize,
    /// 1~4번째 정류소 (출발 판정)
    departs: [Stop; 4],
    /// 종점 (도착 판정)
    last: Stop,
    /// 첫차·막차 "HH:MM"
    first_bus: Option<String>,
    last_bus: Option<String>,
}

/// 하루 종일 도는 판정 상태.
#[derive(Debug)]
pub struct Judge {
    route_list: Vec<(String, String)>,
    routes: Vec<Route>,
    /// (도착이면 true, 노선 ID, 차량번호) → 마지막 기록 시각 (30분 중복 방지)
    last_logs: HashMap<(bool, String, String), NaiveDateTime>,
    /// 운행 중인 버스 (노선 ID, 차량번호) → 등록·출발 시각
    departed: HashMap<(String, String), NaiveDateTime>,
    /// 노선 ID → 위치 조회를 다시 할 시각
    suspend_until: HashMap<String, NaiveDateTime>,
    last_date: NaiveDate,
    events: Vec<Event>,
}

impl Judge {
    #[must_use]
    pub fn new(now: NaiveDateTime) -> Self {
        Self {
            route_list: Vec::new(),
            routes: Vec::new(),
            last_logs: HashMap::new(),
            departed: HashMap::new(),
            suspend_until: HashMap::new(),
            last_date: now.date(),
            events: Vec::new(),
        }
    }

    /// 노선 검색으로 찾은 대진여객 노선 (ID, 이름), 노선 번호 순 ([노선목록] 메뉴).
    #[must_use]
    pub fn route_list(&self) -> &[(String, String)] {
        &self.route_list
    }

    /// 판정하는 노선들.
    #[must_use]
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    /// 노선 준비 (원본 【6-19】). `selected`: 기록할 노선 (ID, 이름).
    pub fn init_routes(&mut self, api: &mut Client, selected: &[(String, String)]) -> Vec<Event> {
        let mut found: Vec<(String, String)> = Vec::new();
        for q in '0'..='9' {
            let Reply::Items(items) =
                self.fetch(api, Endpoint::Srch, &[("strSrch", &q.to_string())])
            else {
                continue;
            };
            for it in &items {
                if !text(it, "corpNm").contains(CORP_NAME) {
                    continue;
                }
                let id = text(it, "busRouteId").trim();
                if id.is_empty() {
                    continue;
                }
                let name = Some(text(it, "busRouteNm"))
                    .filter(|n| !n.is_empty())
                    .unwrap_or(id)
                    .trim()
                    .to_owned();
                // 같은 ID가 다시 나오면 이름만 바꾸고 자리는 처음 것 (원본 dict)
                match found.iter_mut().find(|(r, _)| r == id) {
                    Some(entry) => entry.1 = name,
                    None => found.push((id.to_owned(), name)),
                }
            }
        }
        if found.is_empty() {
            self.events.push(Event::RouteListFailed);
            found = selected.to_vec();
        } else {
            found.sort_by_key(|(_, name)| route_sort_key(name));
        }
        let gone: Vec<String> = selected
            .iter()
            .filter(|(id, _)| !found.iter().any(|(r, _)| r == id))
            .map(|(_, name)| name.clone())
            .collect();
        if !gone.is_empty() {
            self.events.push(Event::RoutesGone(gone));
        }
        self.routes = found
            .iter()
            .filter(|(id, _)| selected.iter().any(|(s, _)| s == id))
            .map(|(id, name)| self.load_route(api, name, id))
            .collect();
        self.route_list = found;
        std::mem::take(&mut self.events)
    }

    /// 노선 하나의 정류소·첫차·막차 (원본 【6-19-1】). 호출이 실패해도 기본값으로 계속한다.
    fn load_route(&mut self, api: &mut Client, name: &str, id: &str) -> Route {
        let items = match self.fetch(api, Endpoint::Slst, &[("busRouteId", id)]) {
            Reply::Items(items) => items,
            Reply::NoData | Reply::Failed { .. } => Vec::new(),
        };
        let mut stations: Vec<(u64, Stop)> = Vec::new();
        for it in &items {
            let field = |tag: &str| text(it, tag).trim().to_owned();
            let seq = field("seq");
            let seq = if !seq.is_empty() && seq.bytes().all(|b| b.is_ascii_digit()) {
                seq.parse().unwrap_or(u64::MAX)
            } else {
                stations.len() as u64 + 1
            };
            let name = field("stationNm");
            stations.push((
                seq,
                Stop {
                    name: if name.is_empty() { "?".into() } else { name },
                    ars: field("arsId"),
                    id: field("station"),
                },
            ));
        }
        stations.sort_by_key(|(seq, _)| *seq);
        let (mut first_bus, mut last_bus) = (None, None);
        if let Reply::Items(info) = self.fetch(api, Endpoint::Rinf, &[("busRouteId", id)]) {
            first_bus = first_text(&info, "firstBusTm")
                .filter(|s| !s.is_empty())
                .map(format_hhmm);
            last_bus = first_text(&info, "lastBusTm")
                .filter(|s| !s.is_empty())
                .map(format_hhmm);
        }
        if stations.is_empty() {
            self.events.push(Event::NoStations {
                route: name.to_owned(),
            });
        }
        let at = |i: Option<usize>| i.and_then(|i| stations.get(i)).map(|(_, s)| s);
        // 1·2번째·종점은 번호가 비어도 "?", 3·4번째는 정류소가 있으면 그대로 (원본과 같게)
        let named = |s: Option<&Stop>| Stop {
            name: s.map_or("?", |s| &s.name).to_owned(),
            ars: s
                .map(|s| s.ars.as_str())
                .filter(|a| !a.is_empty())
                .unwrap_or("?")
                .to_owned(),
            id: s.map_or_default(|s| s.id.clone()),
        };
        let plain = |s: Option<&Stop>| {
            s.cloned().unwrap_or(Stop {
                name: "?".into(),
                ars: "?".into(),
                id: String::new(),
            })
        };
        let n = stations.len();
        Route {
            name: name.to_owned(),
            id: id.to_owned(),
            stop_count: if n == 0 { 100 } else { n },
            departs: [
                named(at(Some(0))),
                named(at(Some(1))),
                plain(at(Some(2))),
                plain(at(Some(3))),
            ],
            last: named(at(n.checked_sub(1))),
            first_bus,
            last_bus,
        }
    }

    /// 갱신 한 번 (원본 【6-34】). `now`: 이 갱신의 시각.
    pub fn step(&mut self, api: &mut Client, now: NaiveDateTime) -> Vec<Event> {
        if now.date() != self.last_date {
            self.last_date = now.date();
            self.suspend_until.clear();
            api.new_day();
            self.events.push(Event::NewDay);
        }
        self.departed.retain(|_, t| now - *t < TimeDelta::hours(6));
        // D030: 30분 지난 중복 방지 기록은 원본에서도 없는 것과 같다
        self.last_logs
            .retain(|_, t| now - *t < TimeDelta::minutes(30));
        let routes = std::mem::take(&mut self.routes);
        for route in &routes {
            self.step_route(api, route, now);
        }
        self.routes = routes;
        std::mem::take(&mut self.events)
    }

    fn step_route(&mut self, api: &mut Client, route: &Route, now: NaiveDateTime) {
        let rid = route.id.as_str();
        if let Some(until) = self.suspend_until.get(rid) {
            if now < *until {
                return;
            }
            self.suspend_until.remove(rid);
        }
        let buses = match self.fetch(api, Endpoint::Pos1, &[("busRouteId", rid)]) {
            Reply::Failed { .. } => {
                self.events.push(Event::Skipped {
                    route: route.name.clone(),
                });
                return;
            }
            Reply::NoData => Vec::new(),
            Reply::Items(items) => items,
        };
        if buses.is_empty() {
            self.suspend_if_closed(api, route, now);
        } else {
            self.departures(route, &buses, now);
            // 구간 속도: 지도용 (원본도 판정에는 쓰지 않는다)
            self.fetch(api, Endpoint::Slst, &[("busRouteId", rid)]);
        }
        let end = route.stop_count.to_string();
        let params = [
            ("busRouteId", rid),
            ("startOrd", "1"),
            ("endOrd", end.as_str()),
        ];
        let arrived = match self.fetch(api, Endpoint::Pos2, &params) {
            Reply::Items(items) => items,
            Reply::NoData => {
                // 원본 fetch_api는 POS2 결과 없음이면 첫차를 묻는다 (값은 쓰지 않음)
                self.fetch(api, Endpoint::Rinf, &[("busRouteId", rid)]);
                return;
            }
            Reply::Failed { .. } => {
                self.events.push(Event::Skipped {
                    route: route.name.clone(),
                });
                return;
            }
        };
        for bus in &arrived {
            let (stn, car) = (text(bus, "lastStnId"), text(bus, "plainNo"));
            if route.last.id.is_empty() || stn != route.last.id {
                continue;
            }
            let key = (rid.to_owned(), car.to_owned());
            if !self.departed.contains_key(&key) {
                continue;
            }
            let log_key = (true, rid.to_owned(), car.to_owned());
            if self.last_logs.contains_key(&log_key) {
                continue;
            }
            let status = format!("[{}({}) 도착]", route.last.name, route.last.ars);
            self.record(true, bus, route, &route.last, status, now);
            self.last_logs.insert(log_key, now);
            self.departed.remove(&key);
        }
    }

    /// 출발 판정 (원본 【6-34】 POS1 버스 있음).
    fn departures(&mut self, route: &Route, buses: &[Item], now: NaiveDateTime) {
        for bus in buses {
            let (stn, car) = (text(bus, "lastStnId"), text(bus, "plainNo"));
            if py_int(text(bus, "lastStTm")) <= 0 {
                continue;
            }
            let key = (route.id.clone(), car.to_owned());
            self.departed.entry(key.clone()).or_insert(now);
            let Some(nth) = route
                .departs
                .iter()
                .position(|s| !s.id.is_empty() && s.id == stn)
            else {
                continue;
            };
            let log_key = (false, route.id.clone(), car.to_owned());
            if self.last_logs.contains_key(&log_key) {
                continue;
            }
            let stop = &route.departs[nth];
            let status = if nth == 0 {
                format!("[{}({}) 출발]", stop.name, stop.ars)
            } else {
                format!(
                    "[{}({}) 출발 - {}번째 정류소 감지]",
                    stop.name,
                    stop.ars,
                    nth + 1
                )
            };
            self.record(false, bus, route, stop, status, now);
            self.last_logs.insert(log_key, now);
            self.departed.insert(key, now);
        }
    }

    /// 버스가 없을 때: 운행 시간(첫차 5분 전 ~ 막차 30분 뒤) 밖이면 첫차 5분 전까지 위치 조회를 멈춘다.
    fn suspend_if_closed(&mut self, api: &mut Client, route: &Route, now: NaiveDateTime) {
        if in_service(route, now) {
            return;
        }
        let first = match &route.first_bus {
            Some(f) if !f.is_empty() => Some(f.clone()),
            _ => self.first_bus_time(api, &route.id),
        };
        let Some(first) = first.filter(|f| !f.is_empty()) else {
            self.suspend_until
                .insert(route.id.clone(), now + TimeDelta::minutes(30));
            return;
        };
        let Some(hm) = parse_hm(&first) else {
            self.suspend_until
                .insert(route.id.clone(), now + TimeDelta::minutes(30));
            return;
        };
        let mut base = now.date().and_time(hm);
        if base <= now {
            base += TimeDelta::days(1);
        }
        let resume = base - TimeDelta::minutes(5);
        if resume > now {
            self.suspend_until.insert(route.id.clone(), resume);
            self.events.push(Event::Suspended {
                route: route.name.clone(),
                first,
            });
        } else {
            self.suspend_until
                .insert(route.id.clone(), now + TimeDelta::minutes(1));
        }
    }

    /// 첫차 시각 조회 (원본 【6-23】).
    fn first_bus_time(&mut self, api: &mut Client, rid: &str) -> Option<String> {
        if rid.is_empty() {
            return None;
        }
        match self.fetch(api, Endpoint::Rinf, &[("busRouteId", rid)]) {
            Reply::Items(info) => first_text(&info, "firstBusTm")
                .filter(|s| !s.is_empty())
                .map(format_hhmm),
            Reply::NoData | Reply::Failed { .. } => None,
        }
    }

    /// 운행 기록 (원본 【6-35】).
    fn record(
        &mut self,
        arrival: bool,
        bus: &Item,
        route: &Route,
        stop: &Stop,
        status: String,
        now: NaiveDateTime,
    ) {
        let record = Record {
            time: format_datetm(bus.get("dataTm").map(String::as_str), now),
            kind: if arrival {
                "운행종료"
            } else {
                "운행시작"
            }
            .to_owned(),
            stop: format!("{} ({})", stop.name, stop.ars),
            route: route.name.clone(),
            car: text(bus, "plainNo").to_owned(),
        };
        self.events.push(Event::Record { record, status });
    }

    fn fetch(&mut self, api: &mut Client, endpoint: Endpoint, params: &[(&str, &str)]) -> Reply {
        let reply = api.fetch(endpoint, params);
        if matches!(reply, Reply::Failed { warn_limit: true }) {
            self.events.push(Event::LimitWarning);
        }
        reply
    }
}

/// 원본 `findtext(tag) or ""`.
fn text<'a>(item: &'a Item, tag: &str) -> &'a str {
    item.get(tag).map_or("", String::as_str)
}

/// 원본 `findtext(".//tag")`: 그 요소가 처음 나오는 항목의 글자.
fn first_text(items: &[Item], tag: &str) -> Option<String> {
    items.iter().find_map(|it| it.get(tag)).cloned()
}

/// 운행 시간 안인지 (원본: 첫·막차를 못 읽으면 밖으로 본다).
fn in_service(route: &Route, now: NaiveDateTime) -> bool {
    let (Some(first), Some(last)) = (&route.first_bus, &route.last_bus) else {
        return false;
    };
    let (Some(f), Some(l)) = (parse_hm(first), parse_hm(last)) else {
        return false;
    };
    let start = now.date().and_time(f) - TimeDelta::minutes(5);
    let mut end = now.date().and_time(l) + TimeDelta::minutes(30);
    if end < start {
        end += TimeDelta::days(1);
    }
    start <= now && now <= end
}

/// "H:MM"·"HH:MM" (원본 `strptime("%H:%M")`).
fn parse_hm(s: &str) -> Option<NaiveTime> {
    let (h, m) = s.split_once(':')?;
    let digits = |p: &str| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) {
        return None;
    }
    NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, 0)
}

/// 원본 【3-6】 `format_hhmm`: "20240101042500" → "04:25", "0425" → "04:25", 4자 미만은 그대로.
fn format_hhmm(raw: String) -> String {
    let c: Vec<char> = raw.chars().collect();
    let part = |a: usize, b: usize| {
        c.get(a..b.min(c.len()))
            .map_or(String::new(), |s| s.iter().collect())
    };
    match c.len() {
        0..4 => raw,
        14.. => format!("{}:{}", part(8, 10), part(10, 12)),
        _ => format!("{}:{}", part(0, 2), part(2, 4)),
    }
}

/// 원본 【3-7】 `format_datetm`: 14·12자리 → "YYYY-MM-DD HH:MM:SS", 그 밖에는 지금 시각.
fn format_datetm(raw: Option<&str>, now: NaiveDateTime) -> String {
    let raw = raw.unwrap_or("").trim();
    let c: Vec<char> = raw.chars().collect();
    let s = |a: usize, b: usize| c[a..b].iter().collect::<String>();
    match c.len() {
        14 => format!(
            "{}-{}-{} {}:{}:{}",
            s(0, 4),
            s(4, 6),
            s(6, 8),
            s(8, 10),
            s(10, 12),
            s(12, 14)
        ),
        12 => format!(
            "{}-{}-{} {}:{}:00",
            s(0, 4),
            s(4, 6),
            s(6, 8),
            s(8, 10),
            s(10, 12)
        ),
        _ => now.format("%Y-%m-%d %H:%M:%S").to_string(),
    }
}

/// 원본 `int(text or "0")`, 실패하면 0: 앞뒤 공백·부호 허용.
fn py_int(s: &str) -> i64 {
    let s = s.trim();
    if s.is_empty() {
        return 0;
    }
    s.parse().unwrap_or(0)
}

/// 원본 `_route_sort_key`: 앞자리 숫자 크기순, 숫자로 시작하지 않으면 뒤로.
fn route_sort_key(name: &str) -> (bool, u64, String) {
    let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse() {
        Ok(n) => (false, n, name.to_owned()),
        Err(_) => (true, 0, name.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_entries_are_dropped() {
        let at = |m| {
            NaiveDate::from_ymd_opt(2026, 12, 9)
                .unwrap()
                .and_hms_opt(14, m, 0)
                .unwrap()
        };
        let mut judge = Judge::new(at(0));
        let key = |car: &str| (false, "R1".to_owned(), car.to_owned());
        judge.last_logs.insert(key("old"), at(0));
        judge.last_logs.insert(key("new"), at(1));
        let mut api = Client::new("http://127.0.0.1:9", "", "", crate::api::TIMEOUT);
        assert_eq!(judge.step(&mut api, at(30)), []);
        assert_eq!(judge.last_logs.keys().collect::<Vec<_>>(), [&key("new")]);
    }

    #[test]
    fn helpers_match_original() {
        assert_eq!(format_hhmm("20240101042500".into()), "04:25");
        assert_eq!(format_hhmm("0425".into()), "04:25");
        assert_eq!(format_hhmm("425".into()), "425");
        let now = NaiveDate::from_ymd_opt(2026, 12, 9)
            .unwrap()
            .and_hms_opt(14, 3, 7)
            .unwrap();
        assert_eq!(
            format_datetm(Some("20261209140102"), now),
            "2026-12-09 14:01:02"
        );
        assert_eq!(
            format_datetm(Some("202612091401"), now),
            "2026-12-09 14:01:00"
        );
        assert_eq!(format_datetm(Some(""), now), "2026-12-09 14:03:07");
        assert_eq!(format_datetm(None, now), "2026-12-09 14:03:07");
        assert_eq!(format_datetm(Some("2026"), now), "2026-12-09 14:03:07");
        assert_eq!(py_int(" 12 "), 12);
        assert_eq!(py_int("-3"), -3);
        assert_eq!(py_int("x"), 0);
        let mut names = vec!["성북05", "1113", "110A고려대", "143", "110B국민대"];
        names.sort_by_key(|n| route_sort_key(n));
        assert_eq!(names, ["110A고려대", "110B국민대", "143", "1113", "성북05"]);
        assert_eq!(parse_hm("4:25"), NaiveTime::from_hms_opt(4, 25, 0));
        assert_eq!(parse_hm("24:00"), None);
        assert_eq!(parse_hm("0425"), None);
    }
}
