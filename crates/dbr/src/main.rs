//! 대진여객 버스 운행기록 수집 프로그램 (Rust판) 실행 파일.

// release는 Windows 창 프로그램: 콘솔 창을 같이 띄우지 않는다. debug는 오류 메시지를 보려고 콘솔을 둔다
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod dialogs;
mod images;
mod keys;
mod log;
mod map;
mod theme;

use std::path::PathBuf;
use std::time::Instant;

use dbr_core::config::Config;

fn main() -> eframe::Result {
    // 진단: 환경 변수 DBR_DIAG가 있으면 실행부터의 시간과 느린 화면을 로그에 남긴다 (D054)
    let diag = std::env::var_os("DBR_DIAG").map(|_| app::Diag::new(Instant::now()));
    let title = format!(
        "대진여객 버스 운행기록 수집 프로그램 v{}",
        env!("CARGO_PKG_VERSION")
    );
    let dir = program_dir();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(&title)
        .with_inner_size([1350.0, 1000.0]);
    // 넣어 둔 그림이라 실패하지 않는다 (images 시험이 확인)
    if let Ok(icon) = eframe::icon_data::from_png_bytes(images::WINDOW_ICON) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        // 창 위치·크기: eframe이 모니터 목록에 맞춰 복원한다 (화면 밖이면 안으로, D061 수정)
        persist_window: true,
        persistence_path: Some(dir.join("DJ_Bus_Window.ron")),
        ..Default::default()
    };
    // 창을 띄우기 전에 읽는다 (화면 스레드가 돌기 시작한 뒤에는 파일을 읽지 않는다)
    let config_path = dir.join("DJ_Bus_Config.ini");
    let config = Config::load(&config_path);
    let fonts = app::load_fonts();
    // OS 보관소 읽기 실패는 키 없이 시작하고 창에서 안내 (D046)
    let keys = keys::load(&keys::Os);
    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                dir,
                config_path,
                config,
                fonts,
                keys,
                diag,
            )))
        }),
    )
}

/// 기록·설정 파일 폴더: 실행 파일 폴더, macOS는 .app이 있는 폴더 (D028).
fn program_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let mut dir = exe.parent().map_or_else(PathBuf::new, PathBuf::from);
    if dir.ends_with("Contents/MacOS") {
        // X.app/Contents/MacOS → X.app이 있는 폴더
        dir.pop();
        dir.pop();
        dir.pop();
    }
    dir
}
