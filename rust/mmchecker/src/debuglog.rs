//! Простой файловый журнал для диагностики (%APPDATA%\MMChecker\debug.log).
//! Пишет строки с меткой времени; файл обрезается при превышении ~256 КБ.
//! Порт DebugLog.cs.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static GATE: Mutex<()> = Mutex::new(());

fn log_path() -> PathBuf {
    crate::data_dir().join("debug.log")
}

pub fn write(message: &str) {
    // Журнал не должен ронять приложение — все ошибки глотаем.
    let Ok(_gate) = GATE.lock() else { return };

    let path = log_path();
    let Some(dir) = path.parent() else { return };
    let _ = fs::create_dir_all(dir);

    // Обрезка: если файл больше 256 КБ — оставляем последнюю половину.
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 256 * 1024 {
            if let Ok(all) = fs::read_to_string(&path) {
                let mut start = all.len() / 2;
                while start < all.len() && !all.is_char_boundary(start) {
                    start += 1;
                }
                let _ = fs::write(&path, &all[start..]);
            }
        }
    }

    let now = chrono::Local::now();
    let line = format!("{} {}\n", now.format("%H:%M:%S%.3f"), message);
    if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}