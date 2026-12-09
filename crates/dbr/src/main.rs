//! 대진여객 버스 운행기록 수집 프로그램 (Rust판) 실행 파일. 화면은 계획 2에서 채운다.

mod images;
#[cfg_attr(not(test), expect(dead_code, reason = "창(작업 5)에서 쓴다"))]
mod log;

fn main() -> eframe::Result {
    let title = format!(
        "대진여객 버스 운행기록 수집 프로그램 v{}",
        env!("CARGO_PKG_VERSION")
    );
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(&title)
        .with_inner_size([1350.0, 1000.0]);
    // 넣어 둔 그림이라 실패하지 않는다 (images 시험이 확인)
    if let Ok(icon) = eframe::icon_data::from_png_bytes(images::WINDOW_ICON) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_ui_native(&title, options, |_ui, _frame| {})
}
