//! Проверка обновлений через релизы GitHub-репозитория проекта. Порт UpdateChecker.cs.
//!
//! Приложение сравнивает тег последнего релиза со своей версией и при наличии новой
//! версии скачивает свежий exe, заменяет текущий файл и перезапускается. Фолбэк —
//! центральный сервер ({server}/update/latest), проксирующий метаданные релиза.

use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::Agent;

use crate::server;

const OWNER: &str = "Rowyll";
const REPO: &str = "MMChecker";

/// Таймаут прямой попытки достучаться до GitHub перед фолбэком на сервер обновлений.
/// Короче общего таймаута пользователя, чтобы фолбэк успел отработать.
const DIRECT_ATTEMPT_TIMEOUT_SECS: u64 = 8;

/// Информация о новой версии, найденной в релизах.
#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub tag: String,
    pub exe_url: String,
    pub checksum_url: String,
}

/// Версия текущего приложения (из CARGO_PKG_VERSION).
pub fn current_version() -> (u64, u64, u64) {
    parse_version(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0))
}

fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut parts = s.split('.');
    let a: u64 = parts.next()?.parse().ok()?;
    let b: u64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let c: u64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((a, b, c))
}

/// Сравнение тега релиза («v1.2.0») с текущей версией приложения.
pub fn is_newer(tag: &str) -> bool {
    let mut clean = tag.trim_start_matches(['v', 'V']).to_owned();
    // Отбрасываем возможный суффикс вида 1.2.0-beta.
    if let Some(dash) = clean.find('-') {
        clean.truncate(dash);
    }
    match parse_version(&clean) {
        Some(v) => v > current_version(),
        None => false,
    }
}

/// Агент для GitHub с коротким таймаутом прямой попытки.
pub fn make_github_agent() -> Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(DIRECT_ATTEMPT_TIMEOUT_SECS)))
        .build()
        .into()
}

/// Получает последний релиз: сначала напрямую с GitHub; при ошибке — через сервер
/// обновлений. Err, если недоступны оба источника.
pub fn get_latest(github_agent: &Agent, agent: &Agent, s: &dyn server::AppSettingsLike) -> Result<Option<UpdateInfo>, String> {
    // Прямой запрос к GitHub со своим коротким таймаутом.
    match get_latest_from_github(github_agent) {
        Ok(info) => return Ok(info),
        Err(e) => crate::debuglog::write(&format!(
            "Update: прямой запрос к GitHub не удался ({}) — иду через сервер обновлений",
            e
        )),
    }

    let server_url = server::resolve_server_url(s);
    if server_url.is_empty() {
        return Err("GitHub недоступен, а сервер обновлений не настроен".to_owned());
    }
    get_latest_via_server(agent, &server_url)
}

fn get_latest_from_github(agent: &Agent) -> Result<Option<UpdateInfo>, String> {
    let url = format!("https://api.github.com/repos/{}/{}/releases/latest", OWNER, REPO);
    let resp = agent
        .get(&url)
        .header("User-Agent", "MMChecker-Updater")
        .call()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = resp
        .into_body()
        .read_json()
        .map_err(|e| e.to_string())?;
    Ok(parse_release(&v))
}

fn get_latest_via_server(agent: &Agent, server_url: &str) -> Result<Option<UpdateInfo>, String> {
    let resp = agent
        .get(&format!("{}/update/latest", server_url))
        .header("User-Agent", "MMChecker-Updater")
        .call()
        .map_err(|e| format!("Сервер обновлений вернул ошибку: {}", e))?;
    let v: serde_json::Value = resp
        .into_body()
        .read_json()
        .map_err(|e| e.to_string())?;
    let ok = v.get("ok").and_then(|o| o.as_bool()).unwrap_or(false);
    if !ok {
        return Err("Сервер обновлений вернул ошибку".to_owned());
    }
    // Формат сервера: { tag, assets: [{ name, url }] } — URLs уже указывают на прокси воркера.
    let tag = v.get("tag").and_then(|t| t.as_str()).unwrap_or("").to_owned();
    if tag.is_empty() {
        return Ok(None);
    }
    let (exe_url, checksum_url) = pick_assets(&v, "url");
    Ok(Some(UpdateInfo {
        tag,
        exe_url,
        checksum_url,
    }))
}

fn parse_release(root: &serde_json::Value) -> Option<UpdateInfo> {
    let tag = root.get("tag_name").and_then(|t| t.as_str()).unwrap_or("").to_owned();
    if tag.is_empty() {
        return None;
    }
    let (exe_url, checksum_url) = pick_assets(root, "browser_download_url");
    Some(UpdateInfo {
        tag,
        exe_url,
        checksum_url,
    })
}

/// Ищем ассет с exe — первый standalone-файл, подходящий по имени. Файл контрольных
/// сумм (имя содержит "sha256") запоминается для проверки перед установкой (fail-closed).
fn pick_assets(root: &serde_json::Value, url_property: &str) -> (String, String) {
    let mut exe_url = String::new();
    let mut checksum_url = String::new();
    if let Some(assets) = root.get("assets").and_then(|a| a.as_array()) {
        for asset in assets {
            let name = asset.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let url = asset.get(url_property).and_then(|u| u.as_str()).unwrap_or("");
            if exe_url.is_empty() && name.to_ascii_lowercase().ends_with(".exe") {
                exe_url = url.to_owned();
            } else if checksum_url.is_empty() && name.to_ascii_lowercase().contains("sha256") {
                checksum_url = url.to_owned();
            }
        }
    }
    (exe_url, checksum_url)
}

/// Скачивает новый exe и заменяет текущий файл (перезапуск — на плечах вызывающего).
/// Возвращает Err с текстом для уведомления в трее.
pub fn download_and_apply(agent: &Agent, info: &UpdateInfo) -> Result<(), String> {
    let exe_path = std::env::current_exe().map_err(|_| "Неизвестен путь к exe".to_owned())?;
    let temp_dir = std::env::temp_dir().join("MMChecker-update");
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let new_path = temp_dir.join("MMChecker.exe");

    // Скачивание большого файла: таймаут 5 минут.
    let dl_agent: Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let mut resp = dl_agent
        .get(&info.exe_url)
        .header("User-Agent", "MMChecker-Updater")
        .call()
        .map_err(|e| format!("Не удалось скачать обновление: {}", e))?;
    let mut file = std::fs::File::create(&new_path).map_err(|e| e.to_string())?;
    std::io::copy(&mut resp.body_mut().as_reader(), &mut file).map_err(|e| e.to_string())?;
    drop(file);

    if std::fs::metadata(&new_path).map(|m| m.len() == 0).unwrap_or(true) {
        return Err("Скачанный файл пуст".to_owned());
    }

    // Контрольная сумма обязательна: fail-closed (SHA256SUMS публикуется в каждом релизе).
    if info.checksum_url.is_empty() {
        return Err("В релизе нет файла контрольных сумм (SHA256SUMS) — обновление отклонено в целях безопасности. Попробуйте позже или установите версию вручную с GitHub.".to_owned());
    }
    let expected_text = agent
        .get(&info.checksum_url)
        .call()
        .map_err(|e| e.to_string())?
        .into_body()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let Some(expected) = find_hex64(&expected_text) else {
        return Err("Не удалось найти контрольную сумму в файле релиза.".to_owned());
    };
    let actual = {
        let mut f = std::fs::File::open(&new_path).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut f, &mut hasher).map_err(|e| e.to_string())?;
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<String>()
    };
    if actual != expected {
        return Err(format!(
            "Контрольная сумма не совпадает (ожидалось {}). Обновление отменено.",
            expected
        ));
    }

    // Заменяем текущий exe. Перезапуск — на плечах вызывающего (UI-поток):
    // сначала single_instance::release(), затем spawn нового процесса — иначе
    // новый экземпляр успел бы увидеть занятый мьютекс и завершился бы сам.
    let old_path = with_ext(&exe_path, "old");
    let _ = std::fs::remove_file(&old_path);
    std::fs::rename(&exe_path, &old_path).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::copy(&new_path, &exe_path) {
        // Не удалось заменить — откатываем старую версию обратно.
        if !exe_path.exists() {
            let _ = std::fs::rename(&old_path, &exe_path);
        }
        return Err(e.to_string());
    }
    Ok(())
}

fn with_ext(path: &std::path::Path, ext: &str) -> std::path::PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(ext);
    std::path::PathBuf::from(s)
}

/// Ищет в тексте 64-символьную hex-строку (контрольную сумму SHA256).
fn find_hex64(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut run: Vec<u8> = Vec::new();
    for &b in bytes {
        if b.is_ascii_hexdigit() {
            run.push(b);
            if run.len() == 64 {
                return Some(String::from_utf8_lossy(&run).to_ascii_lowercase());
            }
        } else {
            // Hex-последовательности разделены: копить "окно 63" было
            // бессмысленно (run не превышает 63 до ветки else), зато две
            // отдельные hex-строки склеивались в ложную SHA256-сумму.
            run.clear();
        }
    }
    None
}