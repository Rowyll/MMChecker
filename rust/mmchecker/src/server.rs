//! Настройки центрального сервера (Cloudflare Worker) и его клиент.
//! Порт ServerConfig.cs + TelegramServerClient.cs.
//!
//! Сервер хранит связку «номер подключения → chat_id» для всех пользователей и
//! отправляет уведомления через общего бота — поэтому приложению не нужен токен бота.

use std::time::Duration;

use ureq::Agent;

/// Базовый URL центрального сервера. Пустая строка — сервер не настроен.
pub const DEFAULT_URL: &str = "https://mmchecker.cm93ewxs.beer";
/// Старые адреса сервера. Сохранённое в настройках значение мигрирует на DEFAULT_URL.
pub const LEGACY_URL: &str = "https://local-game-notifier.artem-ibragimov04.workers.dev";
/// Адрес в зоне workers.dev — заблокирован провайдерами в РФ; мигрирует на DEFAULT_URL.
pub const WORKERS_DEV_URL: &str = "https://mmchecker.rowyll.workers.dev";
/// Общий секрет для защиты эндпоинтов /status и /notify.
pub const APP_SECRET: &str = "f2aa4989cf8f99bb80b49b09069313cde9fc442560e818a2aa9132ff4816ec35";

/// Единый таймаут всех запросов к серверу.
pub const REQUEST_TIMEOUT_SECS: u64 = 15;

/// Алфавит новых кодов подключения (совпадает с сервером): заглавные латинские
/// без I/L/O и цифры без 0/1. Новый код — 12 символов, старый формат (6 символов
/// [A-Z0-9]) поддерживается для совместимости.
const CODE_ALPHABET: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";

/// Проверяет формат кода подключения: новый (12 символов) или унаследованный (6 символов).
pub fn is_valid_connection_code(code: &str) -> bool {
    if code.len() == 6 {
        code.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    } else if code.len() == 12 {
        code.chars().all(|c| CODE_ALPHABET.contains(c))
    } else {
        false
    }
}

/// Разрешённый URL сервера из настроек (с HTTPS-защитой). Пустая строка — сервер
/// считается ненастроенным, запросы не уходят. Публичная обёртка нужна апдейтеру.
pub fn resolve_server_url(settings: &dyn AppSettingsLike) -> String {
    server_url(settings.server_url())
}

/// Минимальный «наблюдатель» настроек — чтобы не тащить whole AppSettings в клиент.
pub trait AppSettingsLike {
    fn server_url(&self) -> &str;
    fn linked_code(&self) -> &str;
}

impl AppSettingsLike for crate::settings::AppSettings {
    fn server_url(&self) -> &str {
        &self.server_url
    }
    fn linked_code(&self) -> &str {
        &self.linked_code
    }
}

fn server_url(configured: &str) -> String {
    let url = if configured.trim().is_empty() {
        DEFAULT_URL
    } else {
        configured
    };
    let url = url.trim_end_matches('/');
    // Защита от подмены: учётные данные отправляются только по HTTPS
    // (исключение — локальная разработка на http://localhost).
    let is_local = url.starts_with("http://localhost") || url.starts_with("http://127.0.0.1");
    if !url.starts_with("https://") && !is_local {
        return String::new();
    }
    url.to_owned()
}

/// Агент с таймаутом запроса к серверу.
pub fn make_agent() -> Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(REQUEST_TIMEOUT_SECS)))
        .build()
        .into()
}

/// Результат проверки кода подключения на сервере.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkCheck {
    Linked,
    NotLinked,
    Unreachable,
}

/// Проверяет на сервере, привязан ли код подключения к пользователю. Тихо, без уведомлений.
pub fn check_link(agent: &Agent, s: &dyn AppSettingsLike, code: &str) -> LinkCheck {
    let server = server_url(s.server_url());
    if server.is_empty() || code.trim().is_empty() {
        return LinkCheck::Unreachable;
    }
    let url = format!("{}/status?code={}", server, code);
    match agent.get(&url).header("X-App-Secret", APP_SECRET).call() {
        Ok(resp) => {
            let mut body = resp.into_body();
            match body.read_json::<serde_json::Value>() {
                Ok(v) => {
                    let linked = v.get("linked").and_then(|l| l.as_bool()).unwrap_or(false);
                    if linked {
                        LinkCheck::Linked
                    } else {
                        LinkCheck::NotLinked
                    }
                }
                Err(_) => LinkCheck::Unreachable,
            }
        }
        Err(_) => LinkCheck::Unreachable,
    }
}

/// Проверяет код подключения с человекочитаемым сообщением для интерфейса.
pub fn check_code(agent: &Agent, s: &dyn AppSettingsLike, code: &str) -> (bool, String) {
    let server = server_url(s.server_url());
    if server.is_empty() {
        return (
            false,
            "Сервер не настроен: укажите URL центрального сервера в настройках.".to_owned(),
        );
    }
    match check_link(agent, s, code) {
        LinkCheck::Linked => (true, String::new()),
        LinkCheck::NotLinked => (
            false,
            "Код не найден на сервере. Убедитесь, что вы отправили боту сообщение и ввели актуальный код."
                .to_owned(),
        ),
        LinkCheck::Unreachable => (
            false,
            format!(
                "Сервер не ответил за {} секунд. Проверьте подключение к интернету и попробуйте ещё раз.",
                REQUEST_TIMEOUT_SECS
            ),
        ),
    }
}

/// Отправляет текст в Telegram пользователю по его номеру подключения.
/// При сетевой ошибке делает одну повторную попытку.
pub fn notify(agent: &Agent, s: &dyn AppSettingsLike, text: &str) -> (bool, String) {
    let server = server_url(s.server_url());
    if server.is_empty() {
        return (
            false,
            "Сервер не настроен: укажите URL центрального сервера в настройках.".to_owned(),
        );
    }
    if s.linked_code().trim().is_empty() {
        return (
            false,
            "Telegram не подключён: отправьте боту сообщение и введите полученный номер в настройках."
                .to_owned(),
        );
    }

    let payload = serde_json::json!({ "code": s.linked_code(), "text": text });
    let mut last_error = String::from("сервер недоступен");
    for attempt in 1..=2 {
        match agent
            .post(&format!("{}/notify", server))
            .header("X-App-Secret", APP_SECRET)
            .send_json(&payload)
        {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if code == 404 {
                    return (
                        false,
                        "Номер подключения не найден на сервере. Переведите боту сообщение, чтобы получить номер, и подключитесь заново."
                            .to_owned(),
                    );
                }
                if resp.status().is_success() {
                    return (true, String::new());
                }
                return (false, format!("Сервер ответил ошибкой: {}.", code));
            }
            Err(e) => {
                // Таймаут — сразу человекочитаемый текст (порт OperationCanceledException
                // в WPF), без повторной попытки.
                if matches!(e, ureq::Error::Timeout(_)) {
                    return (
                        false,
                        format!(
                            "Сервер не ответил за {} секунд. Проверьте подключение к интернету.",
                            REQUEST_TIMEOUT_SECS
                        ),
                    );
                }
                // Единственная повторная попытка — только при сетевой (транспортной) ошибке.
                last_error = e.to_string();
                if attempt == 1 {
                    continue;
                }
            }
        }
    }
    (false, format!("Сервер недоступен: {}", last_error))
}