//! 대화상자: 인증키(원본 【6-18】), 갱신 주기(【6-42】), 예약(【6-44】【6-46】), 운행 횟수·교대(【6-20-4】), 확인 창.
//!
//! 원본의 경고 팝업은 창 안의 빨간 글씨로 보인다 (창 위에 창을 겹치지 않으려고).

use std::time::Duration;

use chrono::{Local, NaiveDate, NaiveDateTime};
use eframe::egui::{
    self, Align, Align2, Button, DragValue, Grid, Id, Key, Layout, Modal, TextEdit, TextStyle, Ui,
};

use crate::keys::{Keys, valid_key};

/// 인증키 창의 상태 줄
enum Status {
    Idle,
    /// 원본 "인증키 검증 중..."
    Checking,
    /// OS 보관소에 쓰는 중
    Saving,
    /// 빨간 글씨 (원본 `color: red`)
    Refused(String),
}

/// 인증키 창이 화면에 바라는 것
pub enum KeyAction {
    None,
    /// [입력]: 두 키를 확인한다
    Check,
    /// [삭제]를 확인했다
    Delete,
    Close,
}

/// 키를 담아 `Debug`를 두지 않는다 (D014)
pub struct KeyDialog {
    main: String,
    back: String,
    status: Status,
    /// [삭제]를 보인다: 보관소에 키가 있고 기록 중이 아니다
    can_delete: bool,
    confirm_delete: bool,
    /// [보기]: 키를 가리지 않는다. 기본은 가림 (화면 캡처·공유에 키가 찍히지 않게)
    show_keys: bool,
}

impl KeyDialog {
    /// 원본처럼 지금 키를 입력란에 채운다 (입력창에만 표시, 보안 정책 §2)
    pub fn new(keys: &Keys, can_delete: bool) -> Self {
        Self {
            main: keys.main.clone(),
            back: keys.back.clone(),
            status: Status::Idle,
            can_delete,
            confirm_delete: false,
            show_keys: false,
        }
    }

    /// 입력한 키 (앞뒤 공백 제거, 원본 `strip()`)
    pub fn keys(&self) -> Keys {
        Keys {
            main: self.main.trim().to_owned(),
            back: self.back.trim().to_owned(),
        }
    }

    pub fn refuse(&mut self, message: String) {
        self.status = Status::Refused(message);
    }

    pub fn saving(&mut self) {
        self.status = Status::Saving;
    }

    /// 확인을 기다리는 중 (작업 스레드의 결과를 받을 차례)
    pub fn checking(&self) -> bool {
        matches!(self.status, Status::Checking)
    }

    pub fn show(&mut self, ctx: &egui::Context) -> KeyAction {
        let mut action = KeyAction::None;
        let busy = matches!(self.status, Status::Checking | Status::Saving);
        let response = Modal::new(Id::unique("key_dialog")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.horizontal(|ui| {
                ui.heading("인증키 입력");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.toggle_value(&mut self.show_keys, "보기");
                });
            });
            ui.add_space(4.0);
            let hide = !self.show_keys;
            for (label, text) in [
                ("메인 인증키 (64자리, 필수)", &mut self.main),
                ("보조 인증키 (64자리 또는 공란)", &mut self.back),
            ] {
                ui.label(label);
                ui.add_enabled(
                    !busy,
                    TextEdit::singleline(text)
                        .password(hide)
                        .font(TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );
            }
            match &self.status {
                Status::Idle => ui.label(""),
                Status::Checking => ui.weak("인증키 검증 중..."),
                Status::Saving => ui.weak("OS 보관소에 저장 중..."),
                Status::Refused(m) => ui.colored_label(ui.visuals().error_fg_color, m),
            };
            ui.horizontal(|ui| {
                if self.can_delete && ui.add_enabled(!busy, Button::new("삭제")).clicked() {
                    self.confirm_delete = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("취소").clicked() {
                        action = KeyAction::Close;
                    }
                    let ready = !busy && valid_key(&self.main, &self.back);
                    if ui.add_enabled(ready, Button::new("입력")).clicked() {
                        self.status = Status::Checking;
                        action = KeyAction::Check;
                    }
                });
            });
        });
        if response.should_close() && !self.confirm_delete {
            action = KeyAction::Close;
        }
        if self.confirm_delete {
            let confirm = Modal::new(Id::unique("key_delete")).show(ctx, |ui| {
                ui.label("OS 보관소에 저장된 인증키를 삭제할까요?");
                ui.label("삭제하면 인증키를 다시 입력할 때까지 기록을 시작할 수 없습니다.");
                ui.horizontal(|ui| {
                    if ui.button("삭제").clicked() {
                        self.confirm_delete = false;
                        self.status = Status::Saving;
                        action = KeyAction::Delete;
                    }
                    if ui.button("취소").clicked() {
                        self.confirm_delete = false;
                    }
                });
            });
            if confirm.should_close() {
                self.confirm_delete = false;
            }
        }
        action
    }
}

/// 갱신 주기 입력값 검사 (원본 【6-42】 `ok`)
pub fn parse_interval(text: &str) -> Result<u64, &'static str> {
    let value: i64 = text.trim().parse().ok().ok_or("숫자를 입력해주세요.")?;
    u64::try_from(value)
        .ok()
        .filter(|v| *v >= 10)
        .ok_or("갱신주기는 10초 이상이어야 합니다.")
}

/// 예약 시각 검사: 년·월·일·시·분 (원본 【6-44】【6-46】 `ok`)
pub fn check_schedule(
    fields: &[String; 5],
    now: NaiveDateTime,
) -> Result<NaiveDateTime, &'static str> {
    let bad = "올바른 날짜/시간을 입력해주세요.";
    let mut n = [0_u32; 5];
    for (v, f) in n.iter_mut().zip(fields) {
        *v = f.trim().parse().ok().ok_or(bad)?;
    }
    let year = i32::try_from(n[0]).ok().ok_or(bad)?;
    let target = NaiveDate::from_ymd_opt(year, n[1], n[2])
        .and_then(|d| d.and_hms_opt(n[3], n[4], 0))
        .ok_or(bad)?;
    if target <= now {
        return Err("현재 시각 이후로 설정해야 합니다.");
    }
    Ok(target)
}

/// 운행 횟수·교대 검사: (노선, 하루 운행 횟수, 교대 회차), 0은 없음 (원본 【6-20-4】 `ok`)
pub fn check_rules(rows: &[(String, usize, usize)]) -> Result<(), String> {
    for (name, trips, shift) in rows {
        if *shift > 0 && *trips == 0 {
            return Err(format!(
                "[{name}] 교대를 넣으려면 하루 운행 횟수도 입력해주세요."
            ));
        }
        if *shift > 0 && shift >= trips {
            return Err(format!(
                "[{name}] 교대 회차는 하루 운행 횟수보다 작아야 합니다."
            ));
        }
    }
    Ok(())
}

/// 대화상자 하나의 결과
pub enum Outcome<T> {
    Open,
    Ok(T),
    Close,
}

/// 경고 줄 (빨간 글씨)
fn error_line(ui: &mut Ui, error: Option<&str>) {
    if let Some(e) = error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
}

/// [확인]·[취소] 같은 두 단추 줄. 누른 쪽: `Some(true)` 앞 단추
fn ok_cancel(ui: &mut Ui, ok: &str, cancel: &str) -> Option<bool> {
    let mut pressed = None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui.button(cancel).clicked() {
            pressed = Some(false);
        }
        if ui.button(ok).clicked() {
            pressed = Some(true);
        }
    });
    pressed
}

/// 갱신 주기 창 (원본 【6-42】)
pub struct IntervalDialog {
    text: String,
    error: Option<&'static str>,
    /// 입력란에 글자 커서를 둔다 (열 때, 경고 뒤 — Enter가 커서를 빼므로)
    focus: bool,
}

impl IntervalDialog {
    pub fn new(interval: u64) -> Self {
        Self {
            text: interval.to_string(),
            error: None,
            focus: true,
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome<u64> {
        let mut pressed = None;
        let response = Modal::new(Id::unique("interval_dialog")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("갱신주기 설정");
            ui.label("갱신주기(초)를 입력하세요 (10초 이상):");
            let edit = ui.add(TextEdit::singleline(&mut self.text).align(Align2::CENTER_CENTER));
            if std::mem::take(&mut self.focus) {
                edit.request_focus();
            }
            if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                pressed = Some(true);
            }
            error_line(ui, self.error);
            pressed = ok_cancel(ui, "확인", "취소").or(pressed);
        });
        match pressed {
            Some(true) => match parse_interval(&self.text) {
                Ok(v) => Outcome::Ok(v),
                Err(e) => {
                    self.error = Some(e);
                    self.focus = true;
                    Outcome::Open
                }
            },
            Some(false) => Outcome::Close,
            None if response.should_close() => Outcome::Close,
            None => Outcome::Open,
        }
    }
}

/// 예약 창: 시작 또는 중지 (원본 【6-44】【6-46】)
pub struct ScheduleDialog {
    start: bool,
    fields: [String; 5],
    error: Option<&'static str>,
}

impl ScheduleDialog {
    /// 입력란은 지금 시각으로 채운다
    pub fn new(start: bool, now: NaiveDateTime) -> Self {
        let f = |fmt: &str| now.format(fmt).to_string();
        Self {
            start,
            fields: [f("%Y"), f("%m"), f("%d"), f("%H"), f("%M")],
            error: None,
        }
    }

    pub fn start(&self) -> bool {
        self.start
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome<NaiveDateTime> {
        let now = Local::now().naive_local();
        // 현재 시각 줄을 1초마다 고친다
        ctx.request_repaint_after(Duration::from_secs(1));
        let (title, what) = if self.start {
            ("예약 기록 시작", "시작")
        } else {
            ("예약 기록 중지", "중지")
        };
        let mut pressed = None;
        let response = Modal::new(Id::unique("schedule_dialog")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(title);
            ui.label(format!("현재 시각: {}", now.format("%Y-%m-%d %H:%M:%S")));
            ui.label(format!("기록을 {what}할 시각을 입력하세요:"));
            ui.horizontal(|ui| {
                for (text, (unit, width)) in self.fields.iter_mut().zip([
                    ("년", 52.0),
                    ("월", 32.0),
                    ("일", 32.0),
                    ("시", 32.0),
                    ("분", 32.0),
                ]) {
                    ui.add(
                        TextEdit::singleline(text)
                            .desired_width(width)
                            .align(Align2::CENTER_CENTER),
                    );
                    ui.label(unit);
                }
            });
            error_line(ui, self.error);
            pressed = ok_cancel(ui, "확인", "취소");
        });
        match pressed {
            Some(true) => match check_schedule(&self.fields, Local::now().naive_local()) {
                Ok(at) => Outcome::Ok(at),
                Err(e) => {
                    self.error = Some(e);
                    Outcome::Open
                }
            },
            Some(false) => Outcome::Close,
            None if response.should_close() => Outcome::Close,
            None => Outcome::Open,
        }
    }
}

/// 운행 횟수·교대 창 (원본 【6-20-4】). 값 0은 "없음"
pub struct RulesDialog {
    rows: Vec<(String, usize, usize)>,
    error: Option<String>,
}

impl RulesDialog {
    /// 체크한 노선 이름과 지금 규칙
    pub fn new(names: &[String], rules: &[(String, (usize, usize))]) -> Self {
        let rows = names
            .iter()
            .map(|n| {
                let (t, s) = rules
                    .iter()
                    .find(|(r, _)| r == n)
                    .map_or((0, 0), |(_, v)| *v);
                (n.clone(), t, s)
            })
            .collect();
        Self { rows, error: None }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Outcome<Vec<(String, usize, usize)>> {
        let mut pressed = None;
        let response = Modal::new(Id::unique("rules_dialog")).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading("운행 횟수 · 교대 설정");
            ui.label("노선마다 하루 운행 횟수와 교대 시점(몇 회 운행 후 교대)을 입력하세요.");
            ui.label("모르면 '없음'으로 두세요. 그 노선은 불법 판정을 하지 않습니다.");
            ui.add_space(4.0);
            let none = |v: f64, _| {
                if v < 0.5 {
                    "없음".to_owned()
                } else {
                    format!("{v}")
                }
            };
            Grid::new("rules_grid")
                .striped(true)
                .num_columns(3)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    ui.strong("노선");
                    ui.strong("하루 운행 횟수");
                    ui.strong("교대 (몇 회 운행 후)");
                    ui.end_row();
                    for (name, trips, shift) in &mut self.rows {
                        ui.label(name.as_str());
                        ui.add(DragValue::new(trips).range(0..=50).custom_formatter(none));
                        ui.add(DragValue::new(shift).range(0..=50).custom_formatter(none));
                        ui.end_row();
                    }
                });
            error_line(ui, self.error.as_deref());
            pressed = ok_cancel(ui, "확인", "취소");
        });
        match pressed {
            Some(true) => match check_rules(&self.rows) {
                Ok(()) => Outcome::Ok(self.rows.clone()),
                Err(e) => {
                    self.error = Some(e);
                    Outcome::Open
                }
            },
            Some(false) => Outcome::Close,
            None if response.should_close() => Outcome::Close,
            None => Outcome::Open,
        }
    }
}

/// 예·아니오 확인 창 (원본 `QMessageBox.question`, 기본은 아니오). `Some(true)`: 예
pub fn confirm(ctx: &egui::Context, title: &str, text: &str) -> Option<bool> {
    let mut answer = None;
    let response = Modal::new(Id::unique("confirm")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.heading(title);
        ui.label(text);
        ui.add_space(4.0);
        answer = ok_cancel(ui, "예", "아니오");
    });
    answer.or_else(|| response.should_close().then_some(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialogs_parse_interval_like_original() {
        assert_eq!(parse_interval("25"), Ok(25));
        assert_eq!(parse_interval(" 10 "), Ok(10));
        assert_eq!(
            parse_interval("9"),
            Err("갱신주기는 10초 이상이어야 합니다.")
        );
        assert_eq!(
            parse_interval("-30"),
            Err("갱신주기는 10초 이상이어야 합니다.")
        );
        assert_eq!(parse_interval("abc"), Err("숫자를 입력해주세요."));
        assert_eq!(parse_interval("1.5"), Err("숫자를 입력해주세요."));
        assert_eq!(parse_interval(""), Err("숫자를 입력해주세요."));
    }

    #[test]
    fn dialogs_check_schedule_rejects_past_and_bad_dates() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 9)
            .and_then(|d| d.and_hms_opt(10, 30, 20))
            .expect("시각");
        let f = |v: [&str; 5]| v.map(str::to_owned);
        let later = NaiveDate::from_ymd_opt(2026, 12, 9)
            .and_then(|d| d.and_hms_opt(10, 31, 0))
            .expect("시각");
        assert_eq!(
            check_schedule(&f(["2026", "12", "09", "10", "31"]), now),
            Ok(later)
        );
        assert_eq!(
            check_schedule(&f([" 2026", "12", "9", "10 ", "31"]), now),
            Ok(later)
        );
        let past = Err("현재 시각 이후로 설정해야 합니다.");
        // 지금 분(초는 0)은 지난 시각
        assert_eq!(
            check_schedule(&f(["2026", "12", "09", "10", "30"]), now),
            past
        );
        assert_eq!(
            check_schedule(&f(["2025", "12", "09", "11", "00"]), now),
            past
        );
        let bad = Err("올바른 날짜/시간을 입력해주세요.");
        assert_eq!(
            check_schedule(&f(["2027", "02", "30", "10", "00"]), now),
            bad
        );
        assert_eq!(
            check_schedule(&f(["2027", "01", "01", "24", "00"]), now),
            bad
        );
        assert_eq!(
            check_schedule(&f(["2027", "01", "01", "가", "00"]), now),
            bad
        );
        assert_eq!(
            check_schedule(&f(["2027", "01", "01", "-1", "00"]), now),
            bad
        );
    }

    #[test]
    fn dialogs_check_rules_like_original() {
        let r = |rows: &[(&str, usize, usize)]| {
            let rows: Vec<_> = rows
                .iter()
                .map(|(n, t, s)| ((*n).to_owned(), *t, *s))
                .collect();
            check_rules(&rows)
        };
        assert_eq!(r(&[("143", 6, 3), ("162", 0, 0), ("1162", 5, 0)]), Ok(()));
        assert_eq!(
            r(&[("143", 6, 3), ("162", 0, 2)]),
            Err("[162] 교대를 넣으려면 하루 운행 횟수도 입력해주세요.".to_owned())
        );
        assert_eq!(
            r(&[("143", 6, 6)]),
            Err("[143] 교대 회차는 하루 운행 횟수보다 작아야 합니다.".to_owned())
        );
        assert_eq!(
            r(&[("143", 4, 7)]),
            Err("[143] 교대 회차는 하루 운행 횟수보다 작아야 합니다.".to_owned())
        );
    }
}
