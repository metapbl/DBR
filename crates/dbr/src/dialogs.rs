//! 대화상자. 지금은 인증키 창 (원본 【6-18】, F6, D045).

use eframe::egui::{self, Align, Button, Id, Layout, Modal, TextEdit, TextStyle};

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
