//! MMChecker — точка входа: единый экземпляр, Win32-слой (message window,
//! трей, shell-hook), шрифты и запуск eframe. Порт App.xaml.cs (WPF):
//! SingleInstance → TrayIcon → окно 470×269 по центру экрана.

mod app;
mod autostart;
mod debuglog;
mod events;
mod games;
mod monitor;
mod native;
mod server;
mod settings;
mod single_instance;
mod theme;
mod tray;
mod update;
mod widgets;

use std::sync::Arc;

use egui::{IconData, ViewportBuilder};

pub fn appdata_dir() -> std::path::PathBuf {
    std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

pub fn data_dir() -> std::path::PathBuf {
    let dir = appdata_dir().join("MMChecker");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn main() -> eframe::Result {
    // Второй экземпляр:.signal активации запущенному окну и тихо выходим
    // (порт OnStartup: Mutex + Activate предыдущего экземпляра).
    if !single_instance::try_begin() {
        single_instance::signal_running();
        return Ok(());
    }

    // Message-only окно-приёмник: трей-сообщения, shell-hook и сигналы
    // второго экземпляра приходят сюда и рассылются UI-потоку через каналы.
    let message_hwnd = native::create_message_window();

    // Значок приложения из app.ico (HICON — для трея; RGBA — для окна/панели задач).
    const ICO: &[u8] = include_bytes!("../assets/app.ico");
    let hicon = native::icon_from_ico(ICO).unwrap_or(0);

    // Трей создаём до окна: подсказка/баллуны работают с первого кадра.
    let tray = tray::TrayIcon::new(message_hwnd, hicon);

    let window_icon = native::icon_rgba_from_ico(ICO, 32).map(|(rgba, w, h)| {
        Arc::new(IconData {
            rgba,
            width: w,
            height: h,
        })
    });

    let mut viewport = ViewportBuilder::default()
        .with_title("MMChecker")
        .with_decorations(false) // своя рамка: градиент + hairline + тень
        .with_resizable(false)
        .with_transparent(true)
        .with_has_shadow(false) // тень рисуем сами (BlurRadius 28)
        .with_inner_size([app::WINDOW_W, 269.0]);
    if let Some(icon) = window_icon {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: true, // CenterScreen (WPF)
        multisampling: 4, // сглаженные углы рамки и орба
        persist_window: false,
        system_font_fallback: false, // свои шрифты (Segoe UI / Mono / MDL2)
        ..Default::default()
    };

    eframe::run_native(
        "MMChecker",
        options,
        Box::new(move |cc| {
            theme::setup_fonts(&cc.egui_ctx);
            theme::setup_visuals(&cc.egui_ctx);
            Ok(Box::new(app::App::new(&cc, tray, message_hwnd)))
        }),
    )
}
