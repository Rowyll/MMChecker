//! Настройки приложения (%APPDATA%\MMChecker\settings.json).
//! Порт SettingsStore.cs: та же схема и те же имена полей (PascalCase),
//! поэтому файл настроек совместим с WPF-версией — обе программы читают один файл.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::server;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "PascalCase")]
pub struct AppSettings {
    pub autostart_enabled: bool,
    pub minimize_to_tray: bool,
    /// Тихий старт в фоне: вместе с автозапуском программа открывается без окна, сразу в трей.
    pub start_in_background: bool,
    /// Включено ли отслеживание игр из games.json.
    pub tracking_enabled: bool,
    /// URL центрального сервера (Cloudflare Worker). Пустой — берётся server::DEFAULT_URL.
    pub server_url: String,
    /// Уникальный номер подключения, выданный ботом.
    pub linked_code: String,
    /// Тег версии обновления, который пользователь выбрал скрывать («больше не предлагать»).
    pub skipped_update_tag: String,
    /// Не отправлять уведомление о матче, если окно игры сейчас в фокусе.
    pub auto_pause_during_game: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            autostart_enabled: false,
            minimize_to_tray: true,
            start_in_background: false,
            tracking_enabled: true,
            server_url: server::DEFAULT_URL.to_owned(),
            linked_code: String::new(),
            skipped_update_tag: String::new(),
            auto_pause_during_game: false,
        }
    }
}

const DATA_FOLDER: &str = "MMChecker";
const LEGACY_FOLDER: &str = "LocalGameNotifier";

fn file_path() -> PathBuf {
    crate::appdata_dir().join(DATA_FOLDER).join("settings.json")
}

/// Одноразовый перенос настроек из старой папки %APPDATA%\LocalGameNotifier в %APPDATA%\MMChecker.
fn migrate_from_legacy() {
    let new_path = file_path();
    let legacy = crate::appdata_dir().join(LEGACY_FOLDER).join("settings.json");
    if !new_path.exists() && legacy.exists() {
        if let Some(dir) = new_path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::copy(&legacy, &new_path);
    }
}

fn is_legacy_server_url(url: &str) -> bool {
    let t = url.trim().trim_end_matches('/');
    t.eq_ignore_ascii_case(server::LEGACY_URL) || t.eq_ignore_ascii_case(server::WORKERS_DEV_URL)
}

pub fn load() -> AppSettings {
    migrate_from_legacy();
    let path = file_path();
    if path.exists() {
        if let Ok(text) = fs::read_to_string(&path) {
            // BOM (редакторы, PowerShell Set-Content -Encoding UTF8): serde_json
            // на нём даёт Err — настройки молча откатывались к дефолтам.
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            if let Ok(mut s) = serde_json::from_str::<AppSettings>(text) {
                // Старый адрес сервера (Worker удалён) — мигрируем на актуальный.
                if is_legacy_server_url(&s.server_url) {
                    s.server_url = server::DEFAULT_URL.to_owned();
                    save(&s);
                }
                return s;
            }
        }
    }
    // Повреждённый файл настроек — используем значения по умолчанию.
    AppSettings::default()
}

pub fn save(settings: &AppSettings) {
    let path = file_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(&path, json);
    }
}