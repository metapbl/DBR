//! 메인 창: 메뉴, 기록 표, 로그, 작업 스레드와 주고받기 (원본 【6-1】【6-3】~【6-6】, F11).
//!
//! 화면 스레드는 네트워크·파일 작업을 하지 않는다: 노선 조회·저장·ini 쓰기는 작업 스레드 명령으로,
//! OS 보관소 쓰기·지우기는 짧은 스레드로 (D025).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use chrono::Local;
use dbr_core::api::{BASE_URL, Client, KeyCheck, TIMEOUT};
use dbr_core::config::{Config, Theme};
use dbr_core::judge::{CORP_NAME, Event};
use dbr_core::session::{Command, Session, Settings, Update};
use eframe::egui::{
    self, Align, CentralPanel, FontData, FontDefinitions, FontFamily, FontId, Id, Key,
    KeyboardShortcut, Layout, MenuBar, Modal, Modifiers, Panel, RichText, ScrollArea, TextStyle,
    ThemePreference, Ui,
};

use crate::dialogs::{KeyAction, KeyDialog};
use crate::keys::{self, Keys, Verdict};
use crate::log::Log;

/// 가장 작은 글자 크기: 9pt (96dpi에서 12px, F11)
pub const MIN_TEXT: f32 = 12.0;

/// 메뉴 항목 (F11 메뉴 재편, D049). 기록 중이면 [기록]의 앞 두 항목은 "기록 중지"·"예약 기록 중지".
/// [노선]·[노선도]는 노선 목록으로 채운다.
pub const MENU_RECORD: [&str; 3] = ["기록 시작", "예약 기록 시작", "프로그램 종료"];
pub const MENU_SETTINGS: [&str; 6] = [
    "인증키 입력",
    "갱신주기 입력",
    "운행 횟수 · 교대 설정",
    "엑셀 출처 표시 시트 추가",
    "실행 시 자동 기록 시작",
    "테마",
];
pub const MENU_THEME: [(&str, Theme); 3] = [
    ("시스템 기본", Theme::System),
    ("라이트모드", Theme::Light),
    ("다크모드", Theme::Dark),
];
pub const MENU_HELP: [&str; 3] = ["단축키", "API 현황 보기", "프로그램 정보 보기"];
pub const MENUS: [&str; 5] = ["기록", "설정", "노선", "노선도", "도움말"];

const RECORD_KEY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::R);
const FOLDER_KEY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);

/// 기록 표 한 행 (원본 【5】: 시각·노선·차량번호·상태)
struct Row {
    time: String,
    route: String,
    car: String,
    status: String,
}

pub struct App {
    ctx: egui::Context,
    config_path: PathBuf,
    config: Config,
    commands: Sender<Command>,
    updates: Receiver<Update>,
    worker: Option<JoinHandle<()>>,
    log: Log,
    log_open: bool,
    /// [노선목록] (ID, 이름), 노선 번호 순
    route_list: Vec<(String, String)>,
    /// 노선 준비가 끝났다 (원본 `routes_ready`)
    ready: bool,
    /// 기록 중인 실시간 파일 (기록 중이 아니면 `None`)
    live: Option<PathBuf>,
    /// [노선도]에서 고른 노선 이름
    map_route: Option<String>,
    departs: Vec<Row>,
    arrives: Vec<Row>,
    /// 지금 쓰는 인증키 (OS 보관소에 못 넣었으면 메모리에만, D046)
    keys: Keys,
    /// OS 보관소에 키가 있다 ([삭제]를 보인다)
    stored: bool,
    key_dialog: Option<KeyDialog>,
    /// 보관소 조작 스레드의 결과
    vault: (Sender<Vault>, Receiver<Vault>),
    /// 확인만 있는 안내창 (D046)
    notice: Option<&'static str>,
}

/// OS 보관소 조작 결과
enum Vault {
    Saved {
        keys: Keys,
        limited: bool,
        result: Result<(), &'static str>,
    },
    Deleted(Result<(), &'static str>),
}

impl App {
    fn recording(&self) -> bool {
        self.live.is_some()
    }

    fn has_key(&self) -> bool {
        !self.keys.main.is_empty()
    }

    pub fn new(
        cc: &eframe::CreationContext<'_>,
        dir: PathBuf,
        config_path: PathBuf,
        config: Config,
        fonts: Option<FontDefinitions>,
        (keys, notice): (Keys, Option<&'static str>),
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        let mut log = Log::default();
        match fonts {
            Some(f) => ctx.set_fonts(f),
            None => log.push(
                Local::now().time(),
                "[경고] 시스템 글꼴을 찾지 못해 기본 글꼴로 표시합니다.",
            ),
        }
        ctx.all_styles_mut(|s| s.text_styles = text_styles());
        ctx.set_theme(theme_preference(config.theme));

        let (tx, updates) = mpsc::channel();
        let repaint = ctx.clone();
        let session = Session::new(
            Client::new(BASE_URL, &keys.main, &keys.back, TIMEOUT),
            Settings {
                dir,
                program: format!("DJ_Bus_Drive_Recorder v{}", env!("CARGO_PKG_VERSION")),
                interval: config.refresh_interval,
                source_sheet: config.source_sheet,
                rules: config.rules.iter().cloned().collect::<HashMap<_, _>>(),
            },
            Box::new(|| Local::now().naive_local()),
            Box::new(move |u| {
                // 창이 닫힌 뒤의 알림은 버린다
                let _ = tx.send(u);
                repaint.request_repaint();
            }),
        );
        let (commands, rx) = mpsc::channel();
        let worker = Some(session.spawn(rx));
        log.push(
            Local::now().time(),
            &format!("{CORP_NAME} 노선목록 조회 중..."),
        );
        let _ = commands.send(Command::LoadRoutes(config.selected.clone()));
        Self {
            ctx,
            config_path,
            config,
            commands,
            updates,
            worker,
            log,
            log_open: true,
            route_list: Vec::new(),
            ready: false,
            live: None,
            map_route: None,
            departs: Vec::new(),
            arrives: Vec::new(),
            stored: !keys.main.is_empty(),
            keys,
            key_dialog: None,
            vault: mpsc::channel(),
            notice,
        }
    }

    fn send(&self, cmd: Command) {
        // 작업 스레드가 끝났으면(창 닫는 중) 보낼 곳이 없다
        let _ = self.commands.send(cmd);
    }

    fn save_config(&self) {
        self.send(Command::SaveConfig(
            self.config_path.clone(),
            Box::new(self.config.clone()),
        ));
    }

    fn note(&mut self, text: &str) {
        self.log.push(Local::now().time(), text);
    }

    fn handle_updates(&mut self) {
        while let Ok(update) = self.updates.try_recv() {
            self.log.update(Local::now().time(), &update);
            if let Update::KeysChecked { main, back } = &update {
                self.keys_checked(main, back.as_ref());
            }
            match update {
                Update::RoutesReady { list, selected } => {
                    self.route_list = list;
                    // 원본: 목록에 없는 선택 노선은 빼고 저장
                    self.config.selected = selected;
                    self.save_config();
                    self.ready = true;
                    if self
                        .map_route
                        .as_ref()
                        .is_none_or(|m| !self.config.selected.iter().any(|(_, n)| n == m))
                    {
                        self.map_route = self.config.selected.first().map(|(_, n)| n.clone());
                    }
                }
                Update::Judge(Event::RouteLoaded(r)) if !self.ready => {
                    // [노선] 체크로 하나 더한 노선 (노선 준비 중의 노선 정보는 RoutesReady가 끝을 알린다)
                    if self.config.selected.iter().any(|(id, _)| *id == r.id) {
                        self.ready = true;
                        self.map_route = Some(r.name.clone());
                    }
                }
                Update::Judge(Event::Record { record, status }) => {
                    let row = Row {
                        time: record.time,
                        route: record.route,
                        car: record.car,
                        status,
                    };
                    if record.kind == "운행시작" {
                        self.departs.push(row);
                    } else {
                        self.arrives.push(row);
                    }
                }
                Update::Started { path, .. } => self.live = Some(path),
                Update::Stopped => self.live = None,
                Update::Judge(_)
                | Update::NotReady
                | Update::NoRoutes
                | Update::StartFailed(_)
                | Update::SaveFailed(_)
                | Update::Completed { .. }
                | Update::CompleteFailed(_)
                | Update::Analyzed { .. }
                | Update::Woke { .. }
                | Update::ConfigFailed(_)
                | Update::KeysChecked { .. }
                | Update::ScheduleReached { .. } => {}
            }
        }
    }

    /// 인증키 확인 결과 (원본 `_on_verified`). 통과하면 보관소에 쓰는 스레드를 띄운다.
    fn keys_checked(&mut self, main: &KeyCheck, back: Option<&KeyCheck>) {
        // 창을 닫았으면 버린다 (원본 `if not dlg.isVisible()`)
        let Some(dialog) = self.key_dialog.as_mut().filter(|d| d.checking()) else {
            return;
        };
        match keys::verdict(main, back) {
            Verdict::Refuse(message) => dialog.refuse(message),
            Verdict::Accept { limited } => {
                dialog.saving();
                let keys = dialog.keys();
                self.in_background(move || {
                    let result = keys::save(&keys::Os, &keys);
                    Vault::Saved {
                        keys,
                        limited,
                        result,
                    }
                });
            }
        }
    }

    /// OS 보관소 조작을 화면 스레드 밖에서 (macOS 키체인은 허용 창을 띄울 수 있다)
    fn in_background(&self, job: impl FnOnce() -> Vault + Send + 'static) {
        let tx = self.vault.0.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn handle_vault(&mut self) {
        while let Ok(done) = self.vault.1.try_recv() {
            match done {
                Vault::Saved {
                    keys,
                    limited,
                    result,
                } => {
                    self.stored = result.is_ok();
                    self.notice = result.err();
                    let back = if keys.back.is_empty() {
                        "없음"
                    } else {
                        "설정됨"
                    };
                    self.use_keys(keys);
                    self.note(&format!("인증키 등록 완료 (메인: 설정됨, 보조: {back})"));
                    // 새 키로 노선을 다시 조회 (기록 중이 아닐 때만, 원본 【6-18】)
                    if !self.recording() {
                        self.ready = false;
                        self.note(&format!("{CORP_NAME} 노선목록 조회 중..."));
                        self.send(Command::LoadRoutes(self.config.selected.clone()));
                    }
                    if limited {
                        self.note("[경고] 일부 키가 한도초과 상태입니다 (유효)");
                    }
                }
                Vault::Deleted(result) => {
                    self.stored = result.is_err();
                    self.notice = result.err();
                    self.use_keys(Keys::default());
                    self.note("인증키 삭제 완료");
                }
            }
            self.key_dialog = None;
        }
    }

    fn use_keys(&mut self, keys: Keys) {
        self.send(Command::SetKeys {
            main: keys.main.clone(),
            back: keys.back.clone(),
        });
        self.keys = keys;
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(dialog) = &mut self.key_dialog {
            match dialog.show(ctx) {
                KeyAction::None => {}
                KeyAction::Check => {
                    let Keys { main, back } = dialog.keys();
                    self.send(Command::CheckKeys { main, back });
                }
                KeyAction::Delete => self.in_background(|| Vault::Deleted(keys::delete(&keys::Os))),
                KeyAction::Close => self.key_dialog = None,
            }
        }
        if let Some(text) = self.notice {
            let response = Modal::new(Id::unique("notice")).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(text);
                ui.button("확인").clicked()
            });
            if response.inner || response.should_close() {
                self.notice = None;
            }
        }
    }

    /// [기록 시작]/[기록 중지] (원본 【6-24】). 확인 창은 작업 7.
    fn toggle_record(&mut self) {
        if self.recording() {
            self.note("■ 기록을 중지합니다.");
            self.send(Command::Stop);
        } else {
            // 원본은 이전 기록을 화면에서 지우고 새 파일로 시작
            self.departs.clear();
            self.arrives.clear();
            self.send(Command::Start);
        }
    }

    /// [노선] 체크 (원본 【6-20-3】)
    fn check_route(&mut self, id: &str, name: &str, checked: bool) {
        let mut chosen: Vec<&str> = self
            .config
            .selected
            .iter()
            .map(|(i, _)| i.as_str())
            .collect();
        if checked {
            chosen.push(id);
        } else {
            chosen.retain(|i| *i != id);
        }
        self.config.selected = self
            .route_list
            .iter()
            .filter(|(i, _)| chosen.contains(&i.as_str()))
            .cloned()
            .collect();
        self.save_config();
        if checked {
            self.ready = false;
            self.note(&format!("노선 추가: [{name}] 정보 조회 중..."));
            self.send(Command::AddRoute {
                id: id.to_owned(),
                name: name.to_owned(),
            });
        } else {
            self.send(Command::RemoveRoute(id.to_owned()));
            if self.map_route.as_deref() == Some(name) {
                self.map_route = self.config.selected.first().map(|(_, n)| n.clone());
            }
            self.note(&format!("노선 제외: [{name}]"));
        }
    }

    fn menus(&mut self, ui: &mut Ui) {
        MenuBar::new().ui(ui, |ui| {
            ui.menu_button(MENUS[0], |ui| self.record_menu(ui));
            ui.menu_button(MENUS[1], |ui| self.settings_menu(ui));
            ui.add_enabled_ui(self.ready && !self.recording(), |ui| {
                ui.menu_button(MENUS[2], |ui| self.route_menu(ui));
            });
            ui.menu_button(MENUS[3], |ui| {
                for (_, name) in &self.config.selected {
                    if ui
                        .radio(self.map_route.as_ref() == Some(name), name.as_str())
                        .clicked()
                    {
                        self.map_route = Some(name.clone());
                    }
                }
            });
            ui.menu_button(MENUS[4], |ui| {
                // 작업 8에서 창을 붙인다
                for item in MENU_HELP {
                    ui.add_enabled(false, egui::Button::new(item));
                }
            });
        });
    }

    fn record_menu(&mut self, ui: &mut Ui) {
        let can_start = self.ready && self.has_key();
        let toggle = if self.recording() {
            "기록 중지"
        } else {
            MENU_RECORD[0]
        };
        let shortcut = ui.ctx().format_shortcut(&RECORD_KEY);
        if ui
            .add_enabled(
                self.recording() || can_start,
                egui::Button::new(toggle).shortcut_text(shortcut),
            )
            .clicked()
        {
            self.toggle_record();
        }
        let schedule = if self.recording() {
            "예약 기록 중지"
        } else {
            MENU_RECORD[1]
        };
        // 작업 7에서 예약 창을 붙인다
        ui.add_enabled(false, egui::Button::new(schedule));
        ui.separator();
        if ui.button(MENU_RECORD[2]).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn settings_menu(&mut self, ui: &mut Ui) {
        if ui.button(MENU_SETTINGS[0]).clicked() {
            // 기록 중에는 [삭제]를 숨긴다 (기록하던 키를 없애지 않으려고)
            let can_delete = self.stored && !self.recording();
            self.key_dialog = Some(KeyDialog::new(&self.keys, can_delete));
        }
        // 갱신주기·운행 횟수 창은 작업 7
        for item in &MENU_SETTINGS[1..3] {
            ui.add_enabled(false, egui::Button::new(*item));
        }
        ui.separator();
        if ui
            .checkbox(&mut self.config.source_sheet, MENU_SETTINGS[3])
            .changed()
        {
            let on = self.config.source_sheet;
            self.send(Command::SetSourceSheet(on));
            self.save_config();
            let state = if on { "켜짐" } else { "꺼짐" };
            self.note(&format!("⚙ 엑셀 출처 표시 시트 추가: {state}"));
        }
        // 원본: 인증키가 없으면 켤 수 없다
        let mut autostart = self.config.autostart && self.has_key();
        if ui
            .add_enabled(
                self.has_key(),
                egui::Checkbox::new(&mut autostart, MENU_SETTINGS[4]),
            )
            .changed()
        {
            self.config.autostart = autostart;
            self.save_config();
            let state = if autostart { "켜짐" } else { "꺼짐" };
            self.note(&format!("⚙ 실행 시 자동 기록 시작(다음 실행부터): {state}"));
        }
        ui.separator();
        ui.menu_button(MENU_SETTINGS[5], |ui| {
            for (label, theme) in MENU_THEME {
                if ui.radio(self.config.theme == theme, label).clicked() {
                    self.config.theme = theme;
                    ui.ctx().set_theme(theme_preference(theme));
                    self.save_config();
                }
            }
        });
    }

    fn route_menu(&mut self, ui: &mut Ui) {
        // 체크해도 메뉴가 닫히지 않는다 (원본 _StayOpenMenu)
        let list = self.route_list.clone();
        for (id, name) in &list {
            let mut checked = self.config.selected.iter().any(|(i, _)| i == id);
            if ui.checkbox(&mut checked, name.as_str()).changed() {
                self.check_route(id, name, checked);
            }
        }
    }

    fn log_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("  로그  ").strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fold = if self.log_open { "접기" } else { "펼치기" };
                if ui.small_button(fold).clicked() {
                    self.log_open = !self.log_open;
                }
                if let Some(path) = self.live.clone() {
                    ui.add_space(8.0);
                    if ui.small_button("폴더열기").clicked() {
                        self.open(&path, true);
                    }
                    if ui.small_button("파일열기").clicked() {
                        self.open(&path, false);
                    }
                    ui.add(egui::Label::new(path.display().to_string()).truncate());
                    ui.label("현재 기록 중인 파일 :");
                }
            });
        });
        if self.log_open {
            let row = ui.text_style_height(&TextStyle::Monospace);
            let lines: Vec<&str> = self.log.lines().collect();
            ScrollArea::vertical()
                .auto_shrink(false)
                .stick_to_bottom(true)
                .show_rows(ui, row, lines.len(), |ui, range| {
                    for line in &lines[range] {
                        ui.label(RichText::new(*line).monospace());
                    }
                });
        }
    }

    /// [파일열기]·[폴더열기] (원본 【6-4】【6-5】). 폴더는 파일이 선택된 채로 연다.
    fn open(&mut self, path: &Path, folder: bool) {
        let result = if cfg!(windows) {
            let mut p = Process::new("explorer");
            if folder {
                p.arg("/select,");
            }
            p.arg(path).spawn()
        } else if cfg!(target_os = "macos") {
            let mut p = Process::new("open");
            if folder {
                p.arg("-R");
            }
            p.arg(path).spawn()
        } else {
            let target = if folder {
                path.parent().unwrap_or(path)
            } else {
                path
            };
            Process::new("xdg-open").arg(target).spawn()
        };
        if let Err(e) = result {
            let what = if folder { "폴더" } else { "파일" };
            self.note(&format!("[경고] {what} 열기 실패: {e}"));
        }
    }
}

fn record_table(ui: &mut Ui, id: &str, title: &str, rows: &[Row]) {
    ui.label(RichText::new(format!("  {title}  ")).strong());
    let row_h = ui.text_style_height(&TextStyle::Body) + 2.0;
    let cells = |ui: &mut Ui, texts: [&str; 4]| {
        ui.horizontal(|ui| {
            for (text, width) in texts.into_iter().zip([145.0, 80.0, 95.0]) {
                ui.add_sized([width, row_h], egui::Label::new(text).truncate());
            }
            ui.add(egui::Label::new(texts[3]).truncate());
        });
    };
    cells(ui, ["시각", "노선", "차량번호", "상태"]);
    ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show_rows(ui, row_h, rows.len(), |ui, range| {
            for r in &rows[range] {
                cells(ui, [&r.time, &r.route, &r.car, &r.status]);
            }
        });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.handle_updates();
        self.handle_vault();
        if ui.input_mut(|i| i.consume_shortcut(&RECORD_KEY))
            && (self.recording() || (self.ready && self.has_key()))
        {
            self.toggle_record();
        }
        if ui.input_mut(|i| i.consume_shortcut(&FOLDER_KEY))
            && let Some(path) = self.live.clone()
        {
            self.open(&path, true);
        }
        Panel::top("menu").show(ui, |ui| self.menus(ui));
        let log = Panel::bottom(if self.log_open { "log" } else { "log_folded" })
            .resizable(self.log_open)
            .default_size(154.0);
        log.show(ui, |ui| self.log_panel(ui));
        Panel::right("records")
            .resizable(true)
            .default_size(560.0)
            .show(ui, |ui| {
                let half = (ui.available_height() / 2.0).max(60.0);
                ui.allocate_ui(egui::vec2(ui.available_width(), half), |ui| {
                    record_table(ui, "departs", "운행 출발 시각 기록", &self.departs);
                });
                record_table(ui, "arrives", "운행 종료 시각 기록", &self.arrives);
            });
        CentralPanel::default().show(ui, |ui| {
            // 노선도는 작업 11
            if let Some(route) = &self.map_route {
                ui.heading(route);
            }
        });
        let ctx = self.ctx.clone();
        self.dialogs(&ctx);
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    /// 원본 【6-51】: 마지막 저장, 분석이 끝나기를 기다린다. 종료 확인 창은 작업 7.
    fn on_exit(&mut self) {
        self.send(Command::Quit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn theme_preference(theme: Theme) -> ThemePreference {
    match theme {
        Theme::System => ThemePreference::System,
        Theme::Light => ThemePreference::Light,
        Theme::Dark => ThemePreference::Dark,
    }
}

/// 글자 크기: 모두 [`MIN_TEXT`] 이상 (F11 "9pt 이상")
fn text_styles() -> BTreeMap<TextStyle, FontId> {
    [
        (TextStyle::Small, FontId::proportional(MIN_TEXT)),
        (TextStyle::Body, FontId::proportional(13.5)),
        (TextStyle::Button, FontId::proportional(13.5)),
        (TextStyle::Heading, FontId::proportional(18.0)),
        (TextStyle::Monospace, FontId::monospace(MIN_TEXT)),
    ]
    .into()
}

/// OS UI 글꼴 파일 후보 (D058): (라틴, 한글). 앞의 것부터 쓴다.
/// 글꼴 파일과 그 안의 글꼴 번호 (.ttc)
type Candidates = Vec<(PathBuf, u32)>;

fn font_candidates() -> (Candidates, Candidates) {
    if cfg!(windows) {
        let fonts =
            PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
                .join("Fonts");
        (
            vec![
                (fonts.join("SegUIVar.ttf"), 0),
                (fonts.join("segoeui.ttf"), 0),
            ],
            vec![(fonts.join("malgun.ttf"), 0)],
        )
    } else if cfg!(target_os = "macos") {
        // shortcut: macOS 경로는 기억에 기댄 값, 계획 3에서 사용자 Mac으로 확인
        (
            vec![("/System/Library/Fonts/SFNS.ttf".into(), 0)],
            vec![("/System/Library/Fonts/AppleSDGothicNeo.ttc".into(), 0)],
        )
    } else {
        (
            Vec::new(),
            [
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            ]
            .iter()
            .map(|p| (PathBuf::from(p), 0))
            .collect(),
        )
    }
}

/// OS 글꼴을 읽어 라틴 글꼴 뒤에 한글 글꼴을 잇는다 (D058). 한글 글꼴을 못 찾으면 `None`(egui 기본 글꼴).
/// 창을 띄우기 전에 부른다.
pub fn load_fonts() -> Option<FontDefinitions> {
    let read = |list: Candidates| {
        list.into_iter().find_map(|(path, index)| {
            let bytes = std::fs::read(path).ok()?;
            Some(FontData {
                index,
                ..FontData::from_owned(bytes)
            })
        })
    };
    let (latin, hangul) = font_candidates();
    let hangul = read(hangul)?;
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, data: FontData, mono_too: bool| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        let prop = fonts.families.entry(FontFamily::Proportional).or_default();
        prop.insert(usize::from(name == "hangul"), name.to_owned());
        if mono_too {
            // 고정폭 글꼴에는 한글이 없어 뒤에 잇는다
            let mono = fonts.families.entry(FontFamily::Monospace).or_default();
            mono.insert(1, name.to_owned());
        }
    };
    if let Some(latin) = read(latin) {
        add("latin", latin, false);
    }
    add("hangul", hangul, true);
    Some(fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.60 메뉴 항목 → 새 메뉴 (F11 "v1.60에서 쓸 수 있던 것은 새 메뉴에서 찾을 수 있다")
    const OLD_TO_NEW: [(&str, &str, &str); 14] = [
        ("[메뉴] 인증키 입력", "설정", "인증키 입력"),
        ("[메뉴] 갱신주기 입력", "설정", "갱신주기 입력"),
        ("[메뉴] 기록 시작", "기록", "기록 시작"),
        ("[메뉴] 예약 기록 시작", "기록", "예약 기록 시작"),
        ("[메뉴] 프로그램 종료", "기록", "프로그램 종료"),
        (
            "[옵션] 엑셀 출처 표시 시트 추가",
            "설정",
            "엑셀 출처 표시 시트 추가",
        ),
        (
            "[옵션] 실행 즉시 자동 기록시작",
            "설정",
            "실행 시 자동 기록 시작",
        ),
        ("[노선목록]", "노선", ""),
        ("[운행 횟수 · 교대 설정]", "설정", "운행 횟수 · 교대 설정"),
        ("[노선도 선택]", "노선도", ""),
        ("[테마] 라이트모드", "설정", "라이트모드"),
        ("[테마] 다크모드", "설정", "다크모드"),
        ("[API 현황] API 현황 보기", "도움말", "API 현황 보기"),
        (
            "[프로그램 정보] 프로그램 정보 보기",
            "도움말",
            "프로그램 정보 보기",
        ),
    ];

    #[test]
    fn app_menus_cover_v1_60() {
        let themes: Vec<&str> = MENU_THEME.iter().map(|(l, _)| *l).collect();
        for (old, menu, item) in OLD_TO_NEW {
            assert!(MENUS.contains(&menu), "{old}: [{menu}] 없음");
            let items: Vec<&str> = match menu {
                "기록" => MENU_RECORD.to_vec(),
                "설정" => [&MENU_SETTINGS[..], &themes].concat(),
                "도움말" => MENU_HELP.to_vec(),
                _ => vec![""], // 노선 목록으로 채우는 메뉴
            };
            assert!(items.contains(&item), "{old} → [{menu}] {item} 없음");
        }
        // F11에서 더한 것: 시스템 기본 테마, 단축키 목록
        assert!(themes.contains(&"시스템 기본") && MENU_HELP.contains(&"단축키"));
    }

    #[test]
    fn app_text_is_at_least_9pt() {
        for (style, font) in text_styles() {
            assert!(font.size >= MIN_TEXT, "{style:?} {}", font.size);
        }
        assert!((MIN_TEXT - 9.0 * 96.0 / 72.0).abs() < f32::EPSILON);
    }
}
