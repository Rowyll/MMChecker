//! Общее состояние приложения и Tauri-команды: порт стейт-машины из app.rs
//! (egui-версия). Всё блокирующее (сеть, WMI) живёт в потоках — монитор и
//! потоки задач; команды лишь ставят задачи и возвращают снимок состояния,
//! а результаты асинхронных операций уходят во фронт событиями.
//!
//! События: `state` (полный снимок), `link-check`, `code-check`,
//! `notify-result`, `update-check`, `update-install`, `monitor` (шлёт сам
//! монитор), `ui-cmd` (трей / второй экземпляр).

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    autostart,
    events::EventStore,
    monitor::{Monitor, MonitorEvent},
    server,
    settings::{self, AppSettings},
    tray::TrayIcon,
    update::{self, UpdateInfo},
};

// ---------- Константы (порт app.rs) ----------

pub const GITHUB_URL: &str = "https://github.com/Rowyll/MMChecker";
pub const BOT_URL: &str = "tg://resolve?domain=mmchecking_bot";
pub const BOT_URL_FALLBACK: &str = "https://t.me/mmchecking_bot";

const GAME_RUNNING_SUBTITLE: &str = "Отслеживание активно — ждём сигнал о матче.";
const WAITING_SUBTITLE: &str = "Приложение активно. Уведомление придёт при поиске матча.";
/// Пауза без привязанного кода: отслеживание выключено автоматически и
/// возобновится само после успешного reconnect (ручной выбор не трогаем).
const PAUSED_TITLE: &str = "Отслеживание на паузе";
const PAUSED_SUBTITLE: &str =
    "Подключите код в Telegram — отслеживание возобновится автоматически после подключения.";

/// Через это время статус «Матч найден» возвращается к «Игра запущена».
const MATCH_REVERT: Duration = Duration::from_secs(90);
/// Интервал опроса дренажного потока (каналы + таймеры).
const DRAIN_TICK: Duration = Duration::from_millis(250);
/// Интервал автоматических повторов link-check, пока сервер недоступен
/// (LinkCheck::Unreachable → «Нет соединения»); сбрасывается на Linked/NotLinked.
const CONNECTION_RETRY_EVERY: Duration = Duration::from_secs(60);

// ---------- Семантики состояний ----------

/// Семантика цветной схемы заголовка статуса (порт StatusKind).
#[derive(Clone, Copy, PartialEq)]
pub enum StatusKind {
    Idle,
    Accent,
    Success,
}

impl StatusKind {
    fn as_str(&self) -> &'static str {
        match self {
            StatusKind::Idle => "idle",
            StatusKind::Accent => "accent",
            StatusKind::Success => "success",
        }
    }
}

#[derive(Clone)]
pub struct StatusInfo {
    pub kind: StatusKind,
    pub title: String,
    pub subtitle: String,
}

/// Какая сетевая операция выполняется (порт Busy: кнопки блокируются).
#[derive(Clone, Copy, PartialEq)]
pub enum Busy {
    None,
    Connect,
    Test,
    CheckUpdates,
    /// Скачивание и установка обновления (оверлей «Устанавливаю…» до
    /// результата: успех — выход, ошибка — install_error в оверлее).
    InstallUpdate,
}

impl Busy {
    fn as_str(&self) -> &'static str {
        match self {
            Busy::None => "none",
            Busy::Connect => "connect",
            Busy::Test => "test",
            Busy::CheckUpdates => "check_updates",
            Busy::InstallUpdate => "install_update",
        }
    }
}

/// Семантика цвета result_text (порт цветов theme::... в вызовах set_result).
#[derive(Clone, Copy, PartialEq)]
pub enum ResultKind {
    Secondary,
    Idle,
    Success,
    Error,
}

impl ResultKind {
    fn as_str(&self) -> &'static str {
        match self {
            ResultKind::Secondary => "secondary",
            ResultKind::Idle => "idle",
            ResultKind::Success => "success",
            ResultKind::Error => "error",
        }
    }
}

// ---------- Ответы фоновых задач (порт TaskMsg) ----------

/// Ответы фоновых сетевых задач (всё блокирующее — в std::thread).
pub enum TaskMsg {
    /// Тихая проверка привязки кода на сервере.
    LinkCheck(server::LinkCheck),
    /// Проверка кода подключения (кнопка «Подключить»): результат + сам код
    /// (его применим Drain, пока пользователь мог напечатать другой).
    CodeCheck {
        ok: bool,
        message: String,
        code: String,
    },
    /// Уведомление о матче: результат отправки для истории и баллуна.
    MatchNotify {
        game: String,
        ok: bool,
        message: String,
    },
    /// Подтверждающее уведомление после подключения.
    ConnectNotify(bool, String),
    /// Тестовое уведомление (кнопка «Проверить уведомление»).
    TestNotify(bool, String),
    /// Проверка обновлений (silent — при старте, без текстового отчёта).
    LatestUpdate {
        silent: bool,
        result: Result<Option<UpdateInfo>, String>,
    },
    /// Установка обновления (скачал → заменил exe → перезапустился).
    InstallUpdate(Result<(), String>),
}

// ---------- DTO для фронта ----------

/// Статус для фронта (событие `status` и поле state.status).
#[derive(Serialize, Clone)]
pub struct StatusDto {
    pub kind: &'static str,
    pub title: String,
    pub subtitle: String,
    pub current_game: String,
    pub game_running: bool,
}

/// Описание доступного обновления (предложение установить).
#[derive(Serialize, Clone)]
pub struct UpdateDto {
    pub tag: String,
}

/// Полный снимок состояния: первичный рендер (`app_state`) и событие `state`.
#[derive(Serialize, Clone)]
pub struct AppStateDto {
    // Настройки (порт AppSettings; serde без rename_all — snake_case,
    // как в TS-типах фронта).
    pub autostart_enabled: bool,
    pub minimize_to_tray: bool,
    pub start_in_background: bool,
    pub tracking_enabled: bool,
    pub server_url: String,
    pub linked_code: String,
    pub skipped_update_tag: String,
    pub auto_pause_during_game: bool,
    // Статус и игра.
    pub status: StatusDto,
    pub current_game: String,
    pub game_running: bool,
    // Прочее.
    pub version: String,
    pub busy: &'static str,
    pub result_text: String,
    pub result_kind: &'static str,
    /// Подсказка «Неверный код» (порт conn_override).
    pub connection_note: Option<String>,
    /// Сервер недоступен: отслеживание на паузе до восстановления связи.
    pub connection_lost: bool,
    pub update_status: Option<String>,
    /// Семантика цвета update_status (порт цветов set_update_status).
    pub update_kind: &'static str,
    pub update_available: Option<UpdateDto>,
    pub has_update: bool,
    /// Ошибка последней попытки установки — показывается в оверлее,
    /// пока «Да» можно нажать заново (иначе null).
    pub install_error: Option<String>,
}

/// Запись истории для фронта (время уже отформатировано).
#[derive(Serialize, Clone)]
pub struct HistoryEntry {
    pub time: String,
    pub game: String,
    pub result: String,
}

fn status_dto(c: &Core) -> StatusDto {
    StatusDto {
        kind: c.status.kind.as_str(),
        title: c.status.title.clone(),
        subtitle: c.status.subtitle.clone(),
        current_game: c.current_game.clone(),
        game_running: !c.current_game.is_empty(),
    }
}

fn snapshot(c: &Core) -> AppStateDto {
    let s = &c.settings;
    AppStateDto {
        autostart_enabled: s.autostart_enabled,
        minimize_to_tray: s.minimize_to_tray,
        start_in_background: s.start_in_background,
        tracking_enabled: s.tracking_enabled,
        server_url: s.server_url.clone(),
        linked_code: s.linked_code.clone(),
        skipped_update_tag: s.skipped_update_tag.clone(),
        auto_pause_during_game: s.auto_pause_during_game,
        status: status_dto(c),
        current_game: c.current_game.clone(),
        game_running: !c.current_game.is_empty(),
        version: c.version.clone(),
        busy: c.busy.as_str(),
        result_text: c.result_text.clone(),
        result_kind: c.result_kind.as_str(),
        connection_note: c.conn_note.clone(),
        connection_lost: c.connection_lost,
        update_status: c.update_status.clone(),
        update_kind: c.update_kind.as_str(),
        update_available: c
            .update_info
            .as_ref()
            .map(|i| UpdateDto { tag: i.tag.clone() }),
        has_update: c.update_info.is_some(),
        install_error: c.install_error.clone(),
    }
}

/// Рассылает фронту полный снимок состояния (событие `state`; отдельное
/// событие `status` убрано — дублировало поле state.status).
fn emit_state(app: &AppHandle, c: &Core) {
    let _ = app.emit("state", snapshot(c));
}

/// Выводит окно на передний план (unminimize + show + фокус, НЕ topmost) и
/// мигает кнопкой таскбара — сигнал «потеря соединения».
///
/// Вызывается из дренажного потока: unminimize/show/set_focus — асинхронные
/// сообщения event loop (безопасны с любого потока), hwnd() — блокирующий
/// round-trip к главному потоку того же класса, что и eval внутри emit_state
/// (дренаж уже делает это под мьютексом).
fn surface_and_flash(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        if let Ok(hwnd) = win.hwnd() {
            crate::native::flash_window(hwnd.0 as isize, 10);
        }
    }
}

// ---------- Общее состояние ----------

/// Разделяемое состояние: команды и дренажный поток работают под Mutex.
pub type SharedCore = Arc<Mutex<Core>>;

pub struct Core {
    // Данные.
    pub settings: AppSettings,
    pub events: EventStore,
    pub monitor: Monitor,
    pub tray: TrayIcon,
    pub version: String,

    // Канал задач ( Drain читает task_rx, команды пишут в task_tx).
    task_tx: Sender<TaskMsg>,

    // Состояние статусов.
    pub status: StatusInfo,
    pub current_game: String,
    pub busy: Busy,
    pub result_text: String,
    pub result_kind: ResultKind,
    /// Подсказка «Неверный код» (порт conn_override).
    pub conn_note: Option<String>,
    /// Сервер недоступен (LinkCheck::Unreachable): отслеживание на паузе,
    /// ретраи link-check каждые CONNECTION_RETRY_EVERY. Сбрасывается на
    /// восстановлении связи (Linked), отвязке кода (NotLinked) и «Отключить».
    pub connection_lost: bool,
    /// Предложение установить обновление (порт update_prompt).
    pub update_info: Option<UpdateInfo>,
    pub update_prompt_silent: bool,
    /// Ошибка установки в оверлее (видна, пока «Да» нажимаема заново).
    pub install_error: Option<String>,
    pub update_status: Option<String>,
    /// Семантика цвета update_status (порт цветов set_update_status).
    pub update_kind: ResultKind,
    /// Полноценный выход запрошен (трей «Выход», перезапуск обновления) —
    /// CloseRequested пропускает закрытие вместо сворачивания в трей.
    pub exit_requested: bool,

    // Таймеры.
    revert_at: Option<Instant>,
    /// Ближайшая автоматическая проверка связи, пока connection_lost.
    retry_at: Option<Instant>,
}

impl Core {
    /// Собирает состояние и запускает монитор. Возвращает ядро плюс приёмники
    /// ( дренажный поток забирает их себе, в Core остаются только отправители).
    pub fn new(
        app: &AppHandle,
        message_hwnd: isize,
        tray: TrayIcon,
    ) -> (Self, Receiver<TaskMsg>, Option<Receiver<MonitorEvent>>) {
        let settings = settings::load();
        let games = crate::games::load();
        // История ленивая: events.json читается при первом открытии вкладки
        // «История» (или при первом новом событии) — не на старте.
        let events = EventStore::new();
        let games_count = games.len();

        let (task_tx, task_rx) = mpsc::channel();
        let mut monitor =
            Monitor::spawn(games, app.clone(), message_hwnd, effective_tracking(&settings, false));
        // Автопауза (B6): флаг живёт в потоке монитора — синхронизируем при старте.
        monitor.set_auto_pause(settings.auto_pause_during_game);
        // Receiver забираем из Monitor до перемещения самого Monitor в Core.
        let monitor_rx = monitor.event_rx.take();

        // Синхронизируем автозапуск с настройками и текущим путём к exe
        // (порт App::new: autostart::apply).
        autostart::apply(&settings);

        // Версия для отображения — краткая форма без хвостовых нулей:
        // «1.1.0» → «v1.1», «1.0.13» → «v1.0.13». В Cargo.toml cargo
        // требует полный semver, поэтому в манифесте будет 1.1.0, а UI
        // показывает «1.1». Численное сравнение с тегами релиза
        // (update::is_newer) короткие формы дополняет само.
        let (maj, min, patch) = update::current_version();
        let version = if patch == 0 {
            format!("v{maj}.{min}")
        } else {
            format!("v{maj}.{min}.{patch}")
        };
        // Флаг до перемещения tray в Core (запись для debuglog).
        let tray_ok = tray.has_icon();

        let core = Self {
            settings: settings.clone(),
            events,
            monitor,
            tray,
            version: version.clone(),
            status: base_status(&settings),
            current_game: String::new(),
            busy: Busy::None,
            result_text: String::new(),
            result_kind: ResultKind::Secondary,
            conn_note: None,
            connection_lost: false,
            update_info: None,
            update_prompt_silent: false,
            install_error: None,
            update_status: None,
            update_kind: ResultKind::Secondary,
            exit_requested: false,
            task_tx: task_tx.clone(),
            revert_at: None,
            retry_at: None,
        };

        // Тултип трея синхронизирован с начальным статусом: без этого вызова
        // значок держит общий szTip="MMChecker" до первого события статуса, и
        // свежий запуск в паузе/выключенном состоянии подсказывал бы не то.
        core.update_tray_tooltip();

        crate::debuglog::write(&format!(
            "Core: запущен {version}, игр в каталоге: {games_count}, трей-иконка: {}",
            if tray_ok { "ok" } else { "нет HICON" }
        ));

        (core, task_rx, monitor_rx)
    }

    /// Порт UpdateStatusForCurrentState: заголовок/подзаголовок статуса.
    /// Приоритет: ручной выбор («выключено») → пауза без кода → потеря
    /// соединения → игра/ожидание.
    pub fn update_status_for_state(&mut self) {
        if !self.settings.tracking_enabled {
            self.set_status(
                StatusKind::Idle,
                "Отслеживание выключено",
                "Нажмите кнопку запуска, чтобы включить отслеживание.",
            );
        } else if self.settings.linked_code.trim().is_empty() {
            self.set_status(StatusKind::Idle, PAUSED_TITLE, PAUSED_SUBTITLE);
        } else if self.connection_lost {
            self.set_status(
                StatusKind::Idle,
                "Нет соединения",
                "Сервер недоступен — отслеживание остановлено. Возобновим автоматически, когда связь вернётся.",
            );
        } else if !self.current_game.is_empty() {
            self.set_status(
                StatusKind::Accent,
                &format!("{} запущена", self.current_game),
                GAME_RUNNING_SUBTITLE,
            );
        } else {
            self.set_status(StatusKind::Idle, "Ожидание запуска игры", WAITING_SUBTITLE);
        }
    }

    /// Применяет effective-отслеживание к монитору: пауза, пока код пуст
    /// (свежая установка / отвязка в боте / «Отключить») или сервер недоступен
    /// (потеря соединения), авто-резюме при непустом коде и живой связи.
    /// При паузе отвязываем запущенную игру — статус паузы
    /// не должен сосуществовать с «X запущена».
    fn apply_tracking(&mut self) {
        let enabled = effective_tracking(&self.settings, self.connection_lost);
        self.monitor.set_enabled(enabled);
        if !enabled {
            self.revert_at = None;
            self.current_game.clear();
        }
        self.update_status_for_state();
    }

    /// Порт SetStatus: заголовок + подзаголовок + подсказка значка в трее.
    pub fn set_status(&mut self, kind: StatusKind, title: &str, subtitle: &str) {
        self.status = StatusInfo {
            kind,
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
        };
        self.update_tray_tooltip();
    }

    fn update_tray_tooltip(&self) {
        let mut text = format!("MMChecker — {}", self.status.title);
        if text.chars().count() > 127 {
            text = text.chars().take(127).collect();
        }
        self.tray.set_text(&text);
    }

    pub fn set_result(&mut self, text: &str, kind: ResultKind) {
        self.result_text = text.to_owned();
        self.result_kind = kind;
    }

    fn set_update_status(&mut self, text: &str, kind: ResultKind) {
        self.update_status = Some(text.to_owned());
        self.update_kind = kind;
    }

    /// Тихая проверка привязки кода на сервере (порт spawn_link_check).
    /// Вызывается при старте, после connect/disconnect, при запуске игры,
    /// при неудачной отправке уведомления, по таймеру ретраев (потеря связи)
    /// и вручную (команда check_connection).
    pub fn spawn_link_check(&self) {
        if self.settings.linked_code.trim().is_empty() {
            return;
        }
        let s = self.settings.clone();
        let tx = self.task_tx.clone();
        std::thread::spawn(move || {
            let agent = server::make_agent();
            let check = server::check_link(&agent, &s, &s.linked_code);
            let _ = tx.send(TaskMsg::LinkCheck(check));
        });
    }

    /// Проверка обновлений (порт spawn_update_check): silent — при старте,
    /// без текстового отчёта; manual — с «Проверяю обновления…» и блокировкой.
    pub fn spawn_update_check(&mut self, silent: bool) {
        if !silent {
            self.set_update_status("Проверяю обновления…", ResultKind::Secondary);
        }
        let s = self.settings.clone();
        let tx = self.task_tx.clone();
        std::thread::spawn(move || {
            let gh = update::make_github_agent();
            let agent = server::make_agent();
            let result = update::get_latest(&gh, &agent, &s);
            let _ = tx.send(TaskMsg::LatestUpdate { silent, result });
        });
    }
}

/// Начальное состояние статуса (порт base_status из app.rs).
fn base_status(settings: &AppSettings) -> StatusInfo {
    if !settings.tracking_enabled {
        StatusInfo {
            kind: StatusKind::Idle,
            title: "Отслеживание выключено".to_owned(),
            subtitle: "Нажмите кнопку запуска, чтобы включить отслеживание.".to_owned(),
        }
    } else if settings.linked_code.trim().is_empty() {
        StatusInfo {
            kind: StatusKind::Idle,
            title: PAUSED_TITLE.to_owned(),
            subtitle: PAUSED_SUBTITLE.to_owned(),
        }
    } else {
        StatusInfo {
            kind: StatusKind::Idle,
            title: "Ожидание запуска игры".to_owned(),
            subtitle: WAITING_SUBTITLE.to_owned(),
        }
    }
}

/// Effective-отслеживание: пользовательский toggle И непустой код
/// подключения И живая связь с сервером. Пустой код (свежая установка,
/// отвязка в боте, «Отключить») — пауза; потеря соединения (Unreachable) —
/// тоже пауза с авто-ретраями link-check; успешный reconnect включает монитор
/// обратно, ручной выбор tracking_enabled при этом не меняется.
fn effective_tracking(settings: &AppSettings, connection_lost: bool) -> bool {
    settings.tracking_enabled
        && !settings.linked_code.trim().is_empty()
        && !connection_lost
}

// ---------- Дренажный поток ----------

/// Запускает поток-дренаж: события монитора и ответы сетевых задач обрабатывают
/// состояние и рассылают события во фронт; там же живут таймеры (возврат статуса
/// после матча). Порт tick_state из app.rs.
pub fn spawn_drain(
    app: AppHandle,
    core: SharedCore,
    task_rx: Receiver<TaskMsg>,
    monitor_rx: Option<Receiver<MonitorEvent>>,
) {
    std::thread::spawn(move || drain_loop(app, core, task_rx, monitor_rx));
}

fn drain_loop(
    app: AppHandle,
    core: SharedCore,
    task_rx: Receiver<TaskMsg>,
    monitor_rx: Option<Receiver<MonitorEvent>>,
) {
    loop {
        // ---- События монитора: состояние игры + статус ----
        if let Some(rx) = &monitor_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    MonitorEvent::GameStarted(game) => {
                        let mut c = core.lock().unwrap();
                        c.current_game = game.clone();
                        // Статус через update_status_for_state: если параллельно
                        // наступила пауза/ручной off, приоритет у них.
                        c.update_status_for_state();
                        emit_state(&app, &c);
                        // Проверка привязки — при каждом обнаружении запуска игры
                        // (переход «Ожидание запуска игры» → «X запущена»); при
                        // пустом коде spawn_link_check — no-op (пауза).
                        c.spawn_link_check();
                    }
                    MonitorEvent::GameStopped => {
                        let mut c = core.lock().unwrap();
                        c.revert_at = None;
                        c.current_game.clear();
                        // Не хардкодим «ожидание»: при паузе/ручном off статус
                        // должен остаться паузным/выключенным.
                        c.update_status_for_state();
                        emit_state(&app, &c);
                    }
                    MonitorEvent::MatchFound(game) => {
                        crate::debuglog::write(&format!("MATCH FOUND: {game}"));
                        let time = chrono::Local::now().format("%H:%M:%S").to_string();
                        let (tx, s) = {
                            let mut c = core.lock().unwrap();
                            c.revert_at = Some(Instant::now() + MATCH_REVERT);
                            c.set_status(
                                StatusKind::Success,
                                "Матч найден",
                                &format!("Время: {time}"),
                            );
                            emit_state(&app, &c);
                            (c.task_tx.clone(), c.settings.clone())
                        };
                        // Отправка в Telegram не блокирует интерфейс.
                        let game2 = game.clone();
                        let time2 = time.clone();
                        std::thread::spawn(move || {
                            let agent = server::make_agent();
                            let text =
                                format!("{game2} — матч найден! ({time2})\nВозвращайтесь в игру.");
                            let (ok, message) = server::notify(&agent, &s, &text);
                            crate::debuglog::write(&format!(
                                "Notify матч: ok={ok} сообщение='{message}'"
                            ));
                            let _ = tx.send(TaskMsg::MatchNotify { game: game2, ok, message });
                        });
                    }
                }
            }
        }

        // ---- Ответы сетевых задач ----
        while let Ok(msg) = task_rx.try_recv() {
            match msg {
                TaskMsg::LinkCheck(check) => {
                    let state = match check {
                        server::LinkCheck::Linked => "linked",
                        server::LinkCheck::NotLinked => "not_linked",
                        server::LinkCheck::Unreachable => "unreachable",
                    };
                    let _ = app.emit("link-check", serde_json::json!({ "state": state }));

                    let mut c = core.lock().unwrap();
                    match check {
                        // Код привязан: если была потеря связи — снимаем флаг,
                        // авто-резюме отслеживания и балун «связь вернулась».
                        server::LinkCheck::Linked => {
                            if c.connection_lost {
                                c.connection_lost = false;
                                c.retry_at = None;
                                c.apply_tracking();
                                c.tray.balloon(
                                    "MMChecker",
                                    "Соединение с сервером восстановлено.",
                                    6000,
                                );
                                emit_state(&app, &c);
                            }
                        }
                        // Тихая проверка: код отвязали в боте — сбрасываем
                        // подключение и ставим отслеживание на паузу; ретраи
                        // связи больше не нужны (код очищен).
                        server::LinkCheck::NotLinked => {
                            c.connection_lost = false;
                            c.retry_at = None;
                            if !c.settings.linked_code.is_empty() {
                                c.settings.linked_code.clear();
                                settings::save(&c.settings);
                                c.conn_note = Some("Неверный код".to_owned());
                                c.apply_tracking();
                                c.tray.balloon(
                                    "MMChecker",
                                    "Код был отвязан в боте. Подключение сброшено — введите новый код, чтобы снова получать уведомления.",
                                    8000,
                                );
                                emit_state(&app, &c);
                            }
                        }
                        // Сервер недоступен: монитор встаёт на паузу
                        // (effective_tracking → false), статус — «Нет
                        // соединения»; через CONNECTION_RETRY_EVERY — повторная
                        // проверка. Окно вперёд + мигание таскбара.
                        server::LinkCheck::Unreachable => {
                            if !c.connection_lost {
                                c.connection_lost = true;
                                c.retry_at = Some(Instant::now() + CONNECTION_RETRY_EVERY);
                                c.apply_tracking();
                                emit_state(&app, &c);
                                surface_and_flash(&app);
                            }
                        }
                    }
                }
                TaskMsg::CodeCheck { ok, message, code } => {
                    let _ = app.emit(
                        "code-check",
                        serde_json::json!({ "ok": ok, "message": message, "code": code }),
                    );
                    let mut c = core.lock().unwrap();
                    if !ok {
                        c.set_result(&message, ResultKind::Error);
                        c.busy = Busy::None;
                        emit_state(&app, &c);
                    } else {
                        // Применяем код (пока ждали, пользователь мог напечатать другой).
                        c.settings.linked_code = code;
                        settings::save(&c.settings);
                        c.conn_note = None;
                        c.spawn_link_check();
                        // Авто-резюме: код снова на месте — монитор обратно
                        // (если пользовательский toggle включён).
                        c.apply_tracking();
                        c.set_result(
                            "Номер подтверждён сервером. Отправляю подтверждение…",
                            ResultKind::Secondary,
                        );
                        emit_state(&app, &c);
                        // Подтверждающее уведомление (busy остаётся Connect).
                        let s = c.settings.clone();
                        let tx = c.task_tx.clone();
                        drop(c);
                        std::thread::spawn(move || {
                            let agent = server::make_agent();
                            let (ok, message) = server::notify(
                                &agent,
                                &s,
                                "MMChecker: подключение установлено.\nУведомления о найденных матчах будут приходить в этот чат.",
                            );
                            let _ = tx.send(TaskMsg::ConnectNotify(ok, message));
                        });
                    }
                }
                TaskMsg::ConnectNotify(ok, message) => {
                    let _ = app.emit(
                        "notify-result",
                        serde_json::json!({ "kind": "connect", "ok": ok, "message": message }),
                    );
                    let mut c = core.lock().unwrap();
                    c.busy = Busy::None;
                    if ok {
                        c.set_result(
                            "Подключено. Тестовое сообщение отправлено.",
                            ResultKind::Success,
                        );
                    } else {
                        c.set_result(
                            &format!("Номер принят, но сообщение не доставлено: {message}"),
                            ResultKind::Error,
                        );
                    }
                    emit_state(&app, &c);
                }
                TaskMsg::TestNotify(ok, message) => {
                    let _ = app.emit(
                        "notify-result",
                        serde_json::json!({ "kind": "test", "ok": ok, "message": message }),
                    );
                    let mut c = core.lock().unwrap();
                    c.busy = Busy::None;
                    if ok {
                        c.tray.balloon("Telegram", "Тестовое сообщение доставлено.", 4000);
                    } else {
                        c.tray.balloon("Telegram", &message, 6000);
                        // Сервер сказал «код не найден» — значит, его отвязали в боте.
                        c.spawn_link_check();
                    }
                    emit_state(&app, &c);
                }
                TaskMsg::LatestUpdate { silent, result } => {
                    let mut c = core.lock().unwrap();
                    c.busy = Busy::None;
                    match result {
                        Err(e) => {
                            if !silent {
                                c.set_update_status(
                                    "Не удалось связаться с GitHub и сервером обновлений. Проверьте подключение к интернету.",
                                    ResultKind::Error,
                                );
                            }
                            let _ = app.emit(
                                "update-check",
                                serde_json::json!({ "state": "error", "message": e }),
                            );
                        }
                        Ok(None) => {
                            c.set_update_status(
                                "Установлена актуальная версия.",
                                ResultKind::Success,
                            );
                            let _ = app.emit(
                                "update-check",
                                serde_json::json!({ "state": "up_to_date" }),
                            );
                        }
                        Ok(Some(info)) => {
                            if !update::is_newer(&info.tag) {
                                c.set_update_status(
                                    "Установлена актуальная версия.",
                                    ResultKind::Success,
                                );
                                let _ = app.emit(
                                    "update-check",
                                    serde_json::json!({ "state": "up_to_date" }),
                                );
                            } else if info.tag.eq_ignore_ascii_case(&c.settings.skipped_update_tag)
                            {
                                // Пользователь уже скрывал именно эту версию — молчим.
                                let tag = info.tag.clone();
                                let _ = app.emit(
                                    "update-check",
                                    serde_json::json!({ "state": "skipped", "tag": tag }),
                                );
                            } else {
                                let tag = info.tag.clone();
                                c.update_info = Some(info);
                                c.update_prompt_silent = silent;
                                c.install_error = None;
                                let _ = app.emit(
                                    "update-check",
                                    serde_json::json!({ "state": "available", "tag": tag }),
                                );
                            }
                        }
                    }
                    emit_state(&app, &c);
                }
                TaskMsg::InstallUpdate(result) => {
                    match result {
                        Ok(()) => {
                            let _ = app.emit(
                                "update-install",
                                serde_json::json!({ "ok": true }),
                            );
                            // Перезапуск: освобождаем мьютекс, запускаем новый exe,
                            // выходим (порт on_prompt_install → InstallUpdate).
                            crate::single_instance::release();
                            if let Ok(exe) = std::env::current_exe() {
                                shell_execute(&exe.to_string_lossy(), "", "");
                            }
                            let mut c = core.lock().unwrap();
                            c.exit_requested = true;
                            drop(c);
                            app.exit(0);
                        }
                        Err(e) => {
                            let _ = app.emit(
                                "update-install",
                                serde_json::json!({ "ok": false, "message": e.clone() }),
                            );
                            let mut c = core.lock().unwrap();
                            c.tray.balloon(
                                "MMChecker",
                                &format!("Не удалось установить обновление: {e}"),
                                8000,
                            );
                            // Оверлей остаётся открытым (update_info не снят):
                            // ошибка видна в нём, «Да» нажимаема заново.
                            c.busy = Busy::None;
                            c.install_error = Some(e);
                            emit_state(&app, &c);
                        }
                    }
                }
                TaskMsg::MatchNotify { game, ok, message } => {
                    let _ = app.emit(
                        "notify-result",
                        serde_json::json!({
                            "kind": "match",
                            "game": game,
                            "ok": ok,
                            "message": message,
                        }),
                    );
                    let mut c = core.lock().unwrap();
                    c.events.add(&game, ok, Some(&message));
                    if !ok {
                        c.tray
                            .balloon("Telegram", &format!("Ошибка отправки: {message}"), 6000);
                        // Неудачная отправка может означать, что код отвязали
                        // в боте: проверим привязку (NotLinked сбросит код,
                        // Unreachable проигнорирует) — по образцу TestNotify.
                        c.spawn_link_check();
                    }
                }
            }
        }

        // ---- Таймеры ----
        {
            let mut c = core.lock().unwrap();
            let now = Instant::now();
            if let Some(until) = c.revert_at {
                if now >= until {
                    c.revert_at = None;
                    if !c.current_game.is_empty() {
                        let running = c.current_game.clone();
                        c.set_status(
                            StatusKind::Accent,
                            &format!("{running} запущена"),
                            GAME_RUNNING_SUBTITLE,
                        );
                        emit_state(&app, &c);
                    }
                }
            }
            // Потеря связи: каждые CONNECTION_RETRY_EVERY — новая тихая
            // проверка привязки (Linked снимет флаг, NotLinked сбросит код).
            if c.connection_lost {
                if let Some(at) = c.retry_at {
                    if now >= at {
                        c.retry_at = Some(now + CONNECTION_RETRY_EVERY);
                        c.spawn_link_check();
                    }
                }
            }
        }

        std::thread::sleep(DRAIN_TICK);
    }
}

// ---------- Команды (invoke) ----------

/// Полный снимок состояния для первичного рендера.
#[tauri::command]
pub fn app_state(core: State<SharedCore>) -> AppStateDto {
    snapshot(&core.lock().unwrap())
}

/// «Подключить»: проверка кода на сервере, затем подтверждающее уведомление
/// (порт on_connect_clicked). Результат — события `code-check` + `notify-result`.
#[tauri::command]
pub fn connect(code: String, core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    let code = code.trim().to_ascii_uppercase();
    if !server::is_valid_connection_code(&code) {
        c.set_result(
            "Код подключения не распознан. Скопируйте его из бота целиком (12 символов).",
            ResultKind::Error,
        );
        return snapshot(&c);
    }
    c.busy = Busy::Connect;
    c.set_result("Проверяю код на сервере…", ResultKind::Secondary);
    let s = c.settings.clone();
    let tx = c.task_tx.clone();
    let code2 = code.clone();
    drop(c);
    std::thread::spawn(move || {
        let agent = server::make_agent();
        let (ok, message) = server::check_code(&agent, &s, &code2);
        let _ = tx.send(TaskMsg::CodeCheck { ok, message, code: code2 });
    });
    snapshot(&core.lock().unwrap())
}

/// «Отключить»: чистим локальный код и сбрасываем состояние
/// (порт on_disconnect_clicked).
#[tauri::command]
pub fn disconnect(app: AppHandle, core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    c.settings.linked_code.clear();
    settings::save(&c.settings);
    c.conn_note = None;
    // Ручная отвязка: ретраи связи больше не нужны.
    c.connection_lost = false;
    c.retry_at = None;
    c.spawn_link_check();
    // Отвязка → пауза: монитор выключается до следующего reconnect.
    c.apply_tracking();
    c.set_result(
        "Telegram отключён в приложении. Чтобы отвязать номер и на сервере, отправьте боту команду /unlink.",
        ResultKind::Idle,
    );
    let dto = snapshot(&c);
    emit_state(&app, &c);
    dto
}

/// Ручная проверка связи (клик по орбу «Нет соединения»): тихая проверка
/// привязки; результат придёт событием LinkCheck — Linked снимет флаг потери
/// и вернёт отслеживание, Unreachable оставит статус как есть.
#[tauri::command]
pub fn check_connection(core: State<SharedCore>) -> AppStateDto {
    let c = core.lock().unwrap();
    c.spawn_link_check();
    snapshot(&c)
}

/// «Проверить уведомление»: тестовое сообщение в Telegram через сервер
/// (порт on_test_clicked). Результат — событие `notify-result`.
#[tauri::command]
pub fn send_test(core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    c.tray
        .balloon("MMChecker", "Отправляю тестовое сообщение в Telegram…", 6000);
    c.busy = Busy::Test;
    let s = c.settings.clone();
    let tx = c.task_tx.clone();
    drop(c);
    std::thread::spawn(move || {
        let agent = server::make_agent();
        let (ok, message) = server::notify(
            &agent,
            &s,
            "MMChecker: тестовое сообщение. Так будут приходить уведомления о найденных матчах.",
        );
        let _ = tx.send(TaskMsg::TestNotify(ok, message));
    });
    snapshot(&core.lock().unwrap())
}

/// Кнопка статуса: включить/выключить отслеживание (порт on_status_button —
/// часть без навигации; открытие настроек без подключения делает фронт).
#[tauri::command]
pub fn set_tracking(on: bool, app: AppHandle, core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    c.settings.tracking_enabled = on;
    settings::save(&c.settings);
    // Effective = on && код на месте: без кода включённый toggle всё равно
    // оставляет монитор на паузе; статус пересчитается с приоритетом ручного.
    c.apply_tracking();
    let dto = snapshot(&c);
    emit_state(&app, &c);
    dto
}

/// Патч настроек (порт OnAutostartChanged / OnStartInBackgroundChanged /
/// OnCloseBehaviorChanged / OnAutoPauseChanged + поле URL сервера).
#[derive(Deserialize)]
pub struct SettingPatch {
    pub autostart_enabled: Option<bool>,
    pub minimize_to_tray: Option<bool>,
    pub start_in_background: Option<bool>,
    pub auto_pause_during_game: Option<bool>,
    pub server_url: Option<String>,
}

#[tauri::command]
pub fn set_setting(patch: SettingPatch, core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    if let Some(v) = patch.autostart_enabled {
        c.settings.autostart_enabled = v;
        autostart::apply(&c.settings);
    }
    if let Some(v) = patch.minimize_to_tray {
        c.settings.minimize_to_tray = v;
    }
    if let Some(v) = patch.start_in_background {
        c.settings.start_in_background = v;
    }
    if let Some(v) = patch.auto_pause_during_game {
        c.settings.auto_pause_during_game = v;
        c.monitor.set_auto_pause(v);
    }
    if let Some(v) = patch.server_url {
        c.settings.server_url = v;
    }
    settings::save(&c.settings);
    snapshot(&c)
}

/// Проверка обновлений (порт кнопки «Проверить обновления»): manual — с
/// блокировкой и текстовым отчётом; silent — при старте. Результат — событие
/// `update-check`.
#[tauri::command]
pub fn check_updates(manual: bool, core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    let silent = !manual;
    if !silent {
        c.busy = Busy::CheckUpdates;
    }
    c.spawn_update_check(silent);
    snapshot(&c)
}

/// «Да» в оверлее обновления: скачивание и установка (порт on_prompt_install).
/// busy = install_update — оверлей показывает «Устанавливаю…» и не закрывается
/// до результата: успех → перезапуск (событие `update-install` {ok:true} и
/// выход); ошибка → busy = none, install_error в оверлее, «Да» нажимаема
/// заново (update_info не снимаем).
#[tauri::command]
pub fn install_update(core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    let Some(info) = c.update_info.clone() else {
        return snapshot(&c);
    };
    c.install_error = None;
    c.busy = Busy::InstallUpdate;
    c.tray.balloon("MMChecker", "Скачиваю обновление…", 4000);
    let tx = c.task_tx.clone();
    drop(c);
    std::thread::spawn(move || {
        let agent = server::make_agent();
        let result = update::download_and_apply(&agent, &info);
        let _ = tx.send(TaskMsg::InstallUpdate(result));
    });
    snapshot(&core.lock().unwrap())
}

/// Оверлей обновления: «Нет» — пропустить (skip) либо «Больше не предлагать»
/// (never) — скрыть именно эту версию (порт on_prompt_skip / on_prompt_never).
#[tauri::command]
pub fn dismiss_update(action: String, app: AppHandle, core: State<SharedCore>) -> AppStateDto {
    let mut c = core.lock().unwrap();
    if action == "never" {
        if let Some(info) = c.update_info.take() {
            c.settings.skipped_update_tag = info.tag;
            settings::save(&c.settings);
            if !c.update_prompt_silent {
                c.set_update_status(
                    "Предложения обновлений этой версии скрыты.",
                    ResultKind::Secondary,
                );
            }
        }
    } else {
        c.update_info = None;
    }
    c.busy = Busy::None;
    let dto = snapshot(&c);
    emit_state(&app, &c);
    dto
}

/// История событий о матчах (свежие сверху). Первый вызов грузит
/// events.json с диска (ленивое хранилище EventStore).
#[tauri::command]
pub fn get_history(core: State<SharedCore>) -> Vec<HistoryEntry> {
    let mut c = core.lock().unwrap();
    c.events
        .entries()
        .iter()
        .map(|e| HistoryEntry {
            time: e.time.format("%d.%m.%Y %H:%M:%S").to_string(),
            game: e.game.clone(),
            result: e.result.clone(),
        })
        .collect()
}

/// Папка данных %APPDATA%\MMChecker (порт OnOpenDataFolderClicked).
#[tauri::command]
pub fn open_data_folder() {
    let dir = crate::data_dir();
    shell_execute(&dir.to_string_lossy(), "", "");
}

/// Бот в Telegram: сначала tg://, при неудаче — веб-версия.
#[tauri::command]
pub fn open_bot() {
    if !shell_execute(BOT_URL, "", "") {
        shell_execute(BOT_URL_FALLBACK, "", "");
    }
}

/// Репозиторий на GitHub.
#[tauri::command]
pub fn open_github() {
    shell_execute(GITHUB_URL, "", "");
}

// ---------- Debug-команды (только debug-сборка; в release не компилируются) ----------

/// Debug: подставляет предложение обновления, чтобы проверить оверлей
/// «Доступно обновление» без ожидания нового тега на GitHub.
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_force_update(
    tag: String,
    app: AppHandle,
    core: State<SharedCore>,
) -> AppStateDto {
    let mut c = core.lock().unwrap();
    c.update_info = Some(UpdateInfo {
        tag,
        // URL пусты: для UI-проверки оверлея скачивание не требуется.
        exe_url: String::new(),
        checksum_url: String::new(),
    });
    c.install_error = None;
    let dto = snapshot(&c);
    emit_state(&app, &c);
    dto
}

/// Debug: подставляет запущенную игру (accent-статус + строка игры в
/// карточке) либо сбрасывает состояние (running=false — как GameStopped).
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_force_game(
    name: String,
    running: bool,
    app: AppHandle,
    core: State<SharedCore>,
) -> AppStateDto {
    let mut c = core.lock().unwrap();
    c.revert_at = None;
    if running {
        c.current_game = name;
        let game = c.current_game.clone();
        c.set_status(
            StatusKind::Accent,
            &format!("{game} запущена"),
            GAME_RUNNING_SUBTITLE,
        );
    } else {
        c.current_game.clear();
        c.set_status(
            StatusKind::Idle,
            "Ожидание запуска игры",
            WAITING_SUBTITLE,
        );
    }
    let dto = snapshot(&c);
    emit_state(&app, &c);
    dto
}

/// Debug: выставляет/снимает состояние «Нет соединения» (статус + орб +
/// таймер ретраев) для QA без обрыва сети.
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_force_connection(
    lost: bool,
    app: AppHandle,
    core: State<SharedCore>,
) -> AppStateDto {
    let mut c = core.lock().unwrap();
    c.connection_lost = lost;
    c.retry_at = if lost {
        Some(Instant::now() + CONNECTION_RETRY_EVERY)
    } else {
        None
    };
    c.apply_tracking();
    let dto = snapshot(&c);
    emit_state(&app, &c);
    if lost {
        surface_and_flash(&app);
    }
    dto
}

// ---------- Shell ----------

/// Открытие URL или пути через ShellExecuteW (порт app::shell_execute).
/// Успех — возвращённый HINSTANCE > 32.
fn shell_execute(file: &str, parameters: &str, directory: &str) -> bool {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let nul = |s: &str| -> Vec<u16> {
        if s.is_empty() {
            vec![0]
        } else {
            s.encode_utf16().chain(std::iter::once(0)).collect()
        }
    };
    let wf = nul(file);
    let wp = nul(parameters);
    let wd = nul(directory);
    unsafe {
        let res = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR::from_raw(wf.as_ptr()),
            PCWSTR::from_raw(wp.as_ptr()),
            PCWSTR::from_raw(wd.as_ptr()),
            SW_SHOWNORMAL,
        );
        (res.0 as isize) > 32
    }
}
