//! Список отслеживаемых игр. Порт GameCatalog.cs.
//!
//! Источник по умолчанию — встроенный в приложение каталог games.json (корень репозитория,
//! схема { name, processes[] }): каждая игра разворачивается в запись на каждый процесс.
//! Если в %APPDATA%\MMChecker\games.json лежит непустой пользовательский список старого
//! формата ([{Name, Process}]) — он имеет приоритет.

use std::fs;

use serde::Deserialize;

use crate::debuglog;

/// Запись списка игр: отображаемое имя и имя процесса (без расширения .exe).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct GameEntry {
    pub name: String,
    pub process: String,
}

const EMBEDDED: &str = include_str!("../../../games.json");

pub fn load() -> Vec<GameEntry> {
    // Пользовательский список в %APPDATA% (старый формат) — если есть и непустой, он приоритетнее.
    let user_path = crate::data_dir().join("games.json");
    if let Ok(text) = fs::read_to_string(&user_path) {
        // BOM-толерантность — как в settings::load.
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        if let Ok(games) = serde_json::from_str::<Vec<GameEntry>>(text) {
            if !games.is_empty() && games.iter().all(|g| !g.process.trim().is_empty()) {
                debuglog::write(&format!(
                    "GameCatalog: загружен пользовательский список ({} записей)",
                    games.len()
                ));
                return games;
            }
        }
    }

    // Встроенный каталог.
    let embedded = from_embedded_catalog();
    if !embedded.is_empty() {
        debuglog::write(&format!(
            "GameCatalog: загружен встроенный каталог ({} процессов)",
            embedded.len()
        ));
        return embedded;
    }

    // Встроенный ресурс недоступен (не должно случиться) — минимальный фолбэк.
    debuglog::write("GameCatalog: используется дефолтный список (Deadlock)");
    vec![GameEntry {
        name: "Deadlock".to_owned(),
        process: "deadlock".to_owned(),
    }]
}

/// Разворачивает встроенный каталог { games: [{ name, processes[] }] } в плоский список:
/// по одной записи на каждый процесс игры (имя процесса — без .exe).
fn from_embedded_catalog() -> Vec<GameEntry> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(EMBEDDED) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let Some(games) = v.get("games").and_then(|g| g.as_array()) else {
        return result;
    };
    for game in games {
        let name = game
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        let Some(procs) = game.get("processes").and_then(|p| p.as_array()) else {
            continue;
        };
        for proc in procs {
            let process = strip_exe(proc.as_str().unwrap_or(""));
            if !process.trim().is_empty() {
                result.push(GameEntry {
                    name: name.clone(),
                    process,
                });
            }
        }
    }
    result
}

/// Убирает расширение .exe (регистронезависимо) и пробелы по краям.
fn strip_exe(process: &str) -> String {
    let t = process.trim();
    if t.len() >= 4 && t[t.len() - 4..].eq_ignore_ascii_case(".exe") {
        t[..t.len() - 4].to_owned()
    } else {
        t.to_owned()
    }
}