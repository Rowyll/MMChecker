//! История последних событий о матчах (B3): хранится в
//! %APPDATA%\MMChecker\events.json, не более 100 записей (старшие отбрасываются).
//! Хранилище ленивое: events.json читается с диска при первом обращении
//! (открытие вкладки «История» или новое событие), в RAM живёт только
//! прочитанное — «диск по надобности» вместо eager-загрузки при старте.
//! Порт EventStore.cs — схема файла совместима с WPF-версией.

use std::fs;

use serde::{Deserialize, Serialize};

const MAX_ENTRIES: usize = 100;

/// Одна запись истории: время, игра, результат отправки уведомления.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase")]
pub struct EventRecord {
    pub time: chrono::DateTime<chrono::Local>,
    pub game: String,
    /// "отправлено" или текст ошибки отправки.
    pub result: String,
}

/// Ленивое хранилище: `None` — файл ещё не читался; `Some` — прочитан и
/// синхронен с диском (add держит инвариант: RAM = файл).
#[derive(Default)]
pub struct EventStore {
    entries: Option<Vec<EventRecord>>,
}

fn file_path() -> std::path::PathBuf {
    crate::data_dir().join("events.json")
}

impl EventStore {
    /// Пустое хранилище: диск не трогает до первого ensure_loaded.
    pub fn new() -> Self {
        Self::default()
    }

    /// Первый доступ — читаем events.json с диска (BOM-толерантность,
    /// не более MAX_ENTRIES записей; повреждённый файл — пустая история).
    fn ensure_loaded(&mut self) {
        if self.entries.is_some() {
            return;
        }
        let entries = fs::read_to_string(file_path())
            .ok()
            .and_then(|t| {
                let t = t.strip_prefix('\u{feff}').unwrap_or(&t);
                serde_json::from_str::<Vec<EventRecord>>(t).ok()
            })
            .map(|mut e| {
                e.truncate(MAX_ENTRIES);
                e
            })
            .unwrap_or_default();
        self.entries = Some(entries);
    }

    /// Записи истории, свежие сверху (при первом вызове грузятся с диска).
    pub fn entries(&mut self) -> &[EventRecord] {
        self.ensure_loaded();
        self.entries.as_deref().unwrap_or(&[])
    }

    pub fn add(&mut self, game: &str, sent: bool, error: Option<&str>) {
        self.ensure_loaded();
        let result = if sent {
            "отправлено".to_owned()
        } else {
            match error {
                Some(e) if !e.trim().is_empty() => e.to_owned(),
                _ => "ошибка отправки".to_owned(),
            }
        };
        {
            let entries = self.entries.get_or_insert_with(Vec::new);
            entries.insert(
                0,
                EventRecord {
                    time: chrono::Local::now(),
                    game: game.to_owned(),
                    result,
                },
            );
            if entries.len() > MAX_ENTRIES {
                entries.truncate(MAX_ENTRIES);
            }
        }
        self.save();
    }

    fn save(&self) {
        let Some(entries) = self.entries.as_ref() else {
            return;
        };
        if let Ok(json) = serde_json::to_string(entries) {
            let path = file_path();
            if let Some(dir) = path.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(&path, json);
        }
    }
}