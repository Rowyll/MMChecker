//! Управление автозапуском через ключ реестра HKCU\...\Run. Порт AutostartManager.cs.

use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS};
use winreg::RegKey;

const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "MMChecker";

/// Приводит запись в реестре в соответствие с настройками и текущим путём к exe.
pub fn apply(settings: &crate::settings::AppSettings) {
    // KEY_ALL_ACCESS: open_subkey в winreg 0.5 открывает ключ только на чтение —
    // set_value/delete_value молча падали с ERROR_ACCESS_DENIED (порт
    // AutostartManager.cs: там OpenSubKey(..., writable: true)).
    let rk = match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY_PATH, KEY_ALL_ACCESS)
    {
        Ok(k) => k,
        Err(_) => return,
    };

    if settings.autostart_enabled {
        if let Ok(exe) = std::env::current_exe() {
            let quoted = format!("\"{}\"", exe.to_string_lossy());
            let _ = rk.set_value(VALUE_NAME, &quoted);
        }
    } else {
        let _ = rk.delete_value(VALUE_NAME);
    }
}