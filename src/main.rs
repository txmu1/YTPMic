#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! YTP Mic 2 — живые YTP-эффекты для микрофона, один exe без Python. Claude Developer для Даниила, декабрь 2026.

mod audio;
mod dsp;
mod keys;
mod lang;
mod logo3d;
mod settings;
mod sounds;
mod theme;
mod ui;

fn main() -> eframe::Result {
    // YTP_WIN_H / YTP_WIN_W — только для снимков окна при проверке (высокое окно, самое узкое окно).
    // 236 меню + 12 зазор + 900 рабочая колонка + 12 зазор: в окне по умолчанию нет пустых краёв
    let height = std::env::var("YTP_WIN_H").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(780.0);
    let width = std::env::var("YTP_WIN_W").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1160.0);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("YTPMic")
            .with_inner_size([width, height])
            // 1280×720 при 150 %: развёрнутое окно около 850×400 точек
            .with_min_inner_size([760.0, 400.0])
            .with_icon(theme::icon())
            .with_drag_and_drop(true),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("YTPMic", options, Box::new(|cc| Ok(Box::new(ui::App::new(cc)))))
}
