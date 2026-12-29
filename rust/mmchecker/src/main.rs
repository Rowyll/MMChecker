//! MMChecker — точка входа Tauri: единый экземпляр, Win32-слой (message window,
//! трей, shell-hook), Mica/Acrylic и запуск бэкенд-потоков. Порт egui-main.rs +
//! App.xaml.cs (WPF): SingleInstance → TrayIcon → окно.
//!
//! Окно без рамки Windows (decorations:false) + настоящий Mica/Acrylic через
//! window-vibrancy; кастомный тайтбар рисует фронтенд.

// Release = GUI-подсистема: exe не тянет conhost/окно терминала (журнал всё
// равно файловый, debuglog). Debug оставляет консоль — stdout-логи отладки.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod chrome;
mod debuglog;
mod events;
mod games;
mod monitor;
mod native;
mod server;
mod settings;
mod single_instance;
mod state;
mod tray;
mod update;

use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager, RunEvent};

use crate::state::{Core, SharedCore};
use crate::tray::TrayIcon;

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

fn main() {
    // Второй экземпляр: сигнал активации запущенному окну и тихо выходим
    // (порт OnStartup: Mutex + Activate предыдущего экземпляра).
    if !single_instance::try_begin() {
        single_instance::signal_running();
        return;
    }

    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();

            // Message-only окно-приёмник: трей-сообщения, shell-hook и сигналы
            // второго экземпляра приходят сюда и рассылаются обработчикам.
            let message_hwnd = native::create_message_window();

            // Значок приложения из app.ico (HICON — для трея).
            const ICO: &[u8] = include_bytes!("../assets/app.ico");
            let hicon = native::icon_from_ico(ICO).unwrap_or(0);

            // Трей создаём до UI: подсказки/баллуны работают с первого кадра.
            let tray = TrayIcon::new(message_hwnd, hicon);

            // Общее состояние; монитор уже запущен внутри Core::new.
            let (core_data, task_rx, monitor_rx) = Core::new(&handle, message_hwnd, tray);
            let core: SharedCore = Arc::new(Mutex::new(core_data));
            app.manage(core.clone());
            // Дренаж каналов (монитор + сетевые задачи) и таймеры.
            state::spawn_drain(handle.clone(), core.clone(), task_rx, monitor_rx);

            // Окно: Mica (Win11) → Acrylic (Win10) → просто прозрачный фон.
            // Тёмная по умолчанию; фронт при старте вызывает set_theme под
            // сохранённую/системную тему.
            let win = app.get_webview_window("main").expect("окно main не найдено");
            apply_vibrancy(&win, true);
            // Силуэт окна: скруглённый region + subclass, гасящий maximize
            // (Win+Up / меню таскбара). Радиус — как rounded-xl в App.tsx.
            if std::env::var_os("MMC_NO_CHROME").is_none() {
                chrome::install(win.hwnd().expect("hwnd окна main"));
            }

            // Колбэки Win32-обработчиков: открыть/выход/активировать окно.
            native::set_ui_handlers(
                {
                    let h = handle.clone();
                    move || {
                        show_window(&h);
                        let _ = h.emit("ui-cmd", serde_json::json!({ "cmd": "open" }));
                    }
                },
                {
                    let h = handle.clone();
                    move || {
                        if let Some(c) = h.try_state::<SharedCore>() {
                            c.lock().unwrap().exit_requested = true;
                        }
                        // Выход: CloseRequested пропустит закрытие (exit_requested),
                        // последний window уйдёт → RunEvent::Exit → очистка.
                        if let Some(w) = h.get_webview_window("main") {
                            let _ = w.close();
                        }
                    }
                },
                {
                    let h = handle.clone();
                    move || {
                        show_window(&h);
                        let _ = h.emit("ui-cmd", serde_json::json!({ "cmd": "activate" }));
                    }
                },
            );

            // Close-флоу: сворачивание в трей вместо выхода (порт OnClosing).
            {
                let (c, w) = (core.clone(), win.clone());
                win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let (exit, tray_mode) = {
                            let c = c.lock().unwrap();
                            (c.exit_requested, c.settings.minimize_to_tray)
                        };
                        if !exit && tray_mode {
                            api.prevent_close();
                            let _ = w.hide();
                        }
                    }
                });
            }

            // Сигнал активации пришёл до установки обработчиков — показать окно.
            if native::take_pending_activate() {
                show_window(&handle);
            }

            // «Запускать в фон»: вместе с автозапуском окно не показываем —
            // программа тихо работает из трева; окно откроется двойным кликом.
            {
                let c = core.lock().unwrap();
                if c.settings.autostart_enabled && c.settings.start_in_background {
                    let _ = win.hide();
                }
            }

            // Тихие проверки при запуске: привязка кода + обновления — не
            // блокируют интерфейс (результаты придут событиями).
            {
                let mut c = core.lock().unwrap();
                c.spawn_link_check();
                c.spawn_update_check(true);
            }

            debuglog::write("Tauri: setup выполнен");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            state::app_state,
            state::connect,
            state::disconnect,
            state::check_connection,
            state::send_test,
            state::set_tracking,
            state::set_setting,
            state::check_updates,
            state::install_update,
            state::dismiss_update,
            state::get_history,
            state::open_data_folder,
            state::open_bot,
            state::open_github,
            set_theme,
            #[cfg(debug_assertions)]
            state::debug_force_update,
            #[cfg(debug_assertions)]
            state::debug_force_game,
            #[cfg(debug_assertions)]
            state::debug_force_connection,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app_handle, event| {
            // Выход: убираем трей, останавливаем монитор, освобождаем мьютекс
            // (порт on_exit + OnExit → SingleInstance.Release).
            if let RunEvent::Exit = event {
                if let Some(core) = app_handle.try_state::<SharedCore>() {
                    let c = core.lock().unwrap();
                    c.tray.remove();
                    c.monitor.stop();
                }
                single_instance::release();
                debuglog::write("App: выход");
            }
        });
}

/// Показать и сфокусировать окно (двойной клик по значку, «Открыть MMChecker»,
/// второй экземпляр): порт show_from_tray.
fn show_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Применяет Mica (Win11) либо Acrylic (Win10 v1809+); при неудаче — остаётся
/// прозрачный фон (vibrancy на работоспособность не влияет). `dark` — тёмная
/// ли подсветка (переключается командой set_theme вместе с темой интерфейса).
fn apply_vibrancy(win: &tauri::WebviewWindow, dark: bool) {
    // Биссекция силуэта: MMC_NO_VIBRANCY гасит DWM-backdrop — фон остаётся
    // только CSS-подложкой корня (окно теряет Mica-полупрозрачность).
    if std::env::var_os("MMC_NO_VIBRANCY").is_some() {
        debuglog::write("Vibrancy: выключена (MMC_NO_VIBRANCY) — фон в CSS");
        return;
    }
    match window_vibrancy::apply_mica(win, Some(dark)) {
        Ok(()) => debuglog::write(&format!("Vibrancy: Mica применена (dark={dark})")),
        Err(e) => {
            let color = if dark {
                (20u8, 20u8, 22u8, 140u8)
            } else {
                (242u8, 242u8, 247u8, 150u8)
            };
            match window_vibrancy::apply_acrylic(win, Some(color)) {
                Ok(()) => debuglog::write(&format!(
                    "Vibrancy: Mica недоступна ({e}) — применена Acrylic (dark={dark})"
                )),
                Err(e2) => debuglog::write(&format!(
                    "Vibrancy: недоступна ({e}; {e2}) — прозрачный фон"
                )),
            }
        }
    }
}

/// Смена темы: перекрашивает Mica/Acrylic под светлую/тёмную (вызывает фронт
/// из ThemeProvider при старте и при переключении темы).
#[tauri::command]
fn set_theme(dark: bool, app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        apply_vibrancy(&win, dark);
    }
}
