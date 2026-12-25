//! UI приложения: единое окно без рамки Windows с внутренними страницами
//! (главная / настройки / история), update-оверлей, анимации, орб со status-pulse,
//! тумблеры и радиокнопки. Порт MainWindow.xaml(.cs) + HistoryWindow +
//! UpdatePromptWindow в immediate-mode: пиксель-в-пиксель повторение WPF-дизайна
//! (палитра и размеры — из theme.rs и App.xaml).
//!
//! Состояние живёт в App (главный поток); монитор и сеть работают в своих потоках
//! и шлют события/ответы через mpsc-каналы, которые опорожняются в tick_state.
//! Вся отрисовка — вручную (Painter + Shape), как в WPF: абсолютная разметка
//! от рамки окна, без flow-контейнеров.
//!
//! Координаты egui локальные (окно: 0,0 в левом верхнем углу); экранные
//! позиции нужны только ViewportCommand (позиция/размер) и хит-тестам.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, Context, CornerRadius, Event, FontId, Id, Key, MouseWheelUnit, Pos2, Rect,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, ViewportCommand,
};

use crate::{
    autostart,
    events::EventStore,
    monitor::{Monitor, MonitorEvent},
    native,
    server::{self},
    settings,
    theme,
    tray::TrayIcon,
    update::{self, UpdateInfo},
    widgets::{self, ToggleState},
};

// ---------- Константы интерфейса (порт размеров из XAML) ----------

/// Ширина окна главной страницы и настроек (высота — по содержимому, как SizeToContent в WPF).
pub const WINDOW_W: f32 = 470.0;
/// История — широкое «окно»-страница (в WPF это было отдельное окно 780×480).
const HISTORY_SIZE: Vec2 = Vec2::new(780.0, 480.0);
/// Высота строки таблицы истории.
const HISTORY_ROW_H: f32 = 24.0;
/// Высота шапки таблицы истории.
const HISTORY_HEAD_H: f32 = 26.0;

const PAGE_ANIM: Duration = Duration::from_millis(180);
const FADE_IN: Duration = Duration::from_millis(150);
const PULSE_PERIOD: Duration = Duration::from_millis(2400);
const MATCH_REVERT: Duration = Duration::from_secs(90);
const LINK_CHECK_EVERY: Duration = Duration::from_secs(5 * 60);

const GITHUB_URL: &str = "https://github.com/Rowyll/MMChecker";
const BOT_URL: &str = "tg://resolve?domain=mmchecking_bot";
const BOT_URL_FALLBACK: &str = "https://t.me/mmchecking_bot";

const GAME_RUNNING_SUBTITLE: &str = "Отслеживание активно — ждём сигнал о матче.";
const WAITING_SUBTITLE: &str = "Приложение активно. Уведомление придёт при поиске матча.";

// ---------- Команды из трея и второго экземпляра ----------

/// Команды Win32-обработчиков (трей, shell-хук, второй экземпляр) в UI-поток.
pub enum UiCmd {
    /// Двойной клик по значку или пункт «Открыть MMChecker».
    Open,
    /// Пункт контекстного меню «Выход».
    Exit,
    /// Сигнал активации от второго экземпляра.
    Activate,
}

// ---------- Фоновые задачи ----------

/// Ответы фоновых сетевых задач (всё блокирующее — в std::thread).
enum TaskMsg {
    /// Тихая проверка привязки кода на сервере.
    LinkCheck(server::LinkCheck),
    /// Проверка кода подключения (кнопка «Подключить»): результат + сам код
    /// (его применим UI, пока пользователь мог напечатать другой).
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

/// Какая сетевая операция выполняется (кнопки блокируются, как IsEnabled=false в WPF).
#[derive(Clone, Copy, PartialEq)]
enum Busy {
    None,
    Connect,
    Test,
    CheckUpdates,
}

// ---------- Страницы и статусы ----------

/// Страница внутри единого окна (порт трёх окон WPF).
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Main,
    Settings,
    History,
}

/// Семантика цветной схемы заголовка статуса.
#[derive(Clone, Copy, PartialEq)]
enum StatusKind {
    Idle,
    Accent,
    Success,
}

struct StatusInfo {
    kind: StatusKind,
    title: String,
    subtitle: String,
}

/// Этап кадра eframe. `logic()` и `ui()` вызываются в одном проходе и видят
/// одни и те же события, поэтому каждый жест закрепляем за своим этапом
/// (Escape — за Logic, колесо — за Ui), чтобы обработать его ровно один раз.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Logic,
    Ui,
}

/// Анимация перехода между страницами: размер + позиция окна (180 мс, cubic ease-in-out).
/// `measuring` — первый кадр новой страницы: цель ещё не зафиксирована (высота
/// контента известна только после первого кадра отрисовки).
#[derive(Clone)]
struct PageAnim {
    from_size: Vec2,
    to_size: Vec2,
    from_pos: Pos2,
    to_pos: Pos2,
    start: Instant,
    measuring: bool,
}

impl PageAnim {
    fn t(&self) -> f32 {
        (self.start.elapsed().as_secs_f32() / PAGE_ANIM.as_secs_f32()).clamp(0.0, 1.0)
    }
    fn done(&self) -> bool {
        self.t() >= 1.0
    }
}

// ---------- Приложение ----------

pub struct App {
    // Данные.
    settings: settings::AppSettings,
    monitor: Monitor,
    tray: TrayIcon,
    events: EventStore,
    version_text: String,

    // Каналы.
    monitor_rx: Receiver<MonitorEvent>,
    task_tx: Sender<TaskMsg>,
    task_rx: Receiver<TaskMsg>,
    ui_cmd_rx: Receiver<UiCmd>,

    // Состояние статусов и страниц.
    page: Page,
    current_game: String,
    status: StatusInfo,
    game_row_visible: bool,
    revert_at: Option<Instant>,
    /// «Время: HH:mm:ss» найденного матча ( Wall-clock момент события).
    match_time: String,

    // Настройки (виджеты). [0] — автозапуск, [1] — фон, [2] — автопауза.
    toggles: [ToggleState; 3],
    code_input: String,
    code_hovered: bool,
    code_focused: bool,
    result_text: String,
    result_color: Color32,
    conn_override: Option<String>,
    update_status: Option<(String, Color32)>,
    busy: Busy,
    update_prompt: Option<UpdateInfo>,

    // Анимации и окно.
    page_anim: Option<PageAnim>,
    win_outer: Rect,
    press_at: Option<Instant>,
    fade_at: Option<Instant>,
    app_hidden: bool,
    show_pending: bool,
    /// Верхний край окна, к которому привязывается переход на настройки
    /// ( restored при возврате на главную — как _topBeforeSettings в WPF).
    top_before_settings: Option<f32>,

    // Выход и позиционные снапшоты.
    exit_requested: bool,
    /// Снапшот страницы/размера/позиции до открытия истории — точный возврат.
    prev_page_rect: Option<(Page, Vec2, Pos2)>,

    // История событий (страница): ручной скролл таблицы.
    history_scroll: f32,
    history_thumb_drag: Option<(f32, f32)>, // (y курсора при grab'е, scroll на grab'е)

    // Оверлей обновления: silent-режим (тихая проверка при старте).
    update_prompt_silent: bool,

    // Таймеры.
    started: Instant,
    last_link_check: Instant,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, tray: TrayIcon, message_hwnd: isize) -> Self {
        let ctx = cc.egui_ctx.clone();
        let settings = settings::load();
        let games = crate::games::load();
        let events = EventStore::load();
        let games_count = games.len();

        let (task_tx, task_rx) = mpsc::channel();
        // Канал команд Win32-обработчиков (трей, shell-хук, второй экземпляр) → UI-поток.
        // Обработчики ставятся один раз (OnceLock в native) и будят луп репернтом:
        // окно может быть скрыто (трей-режим), тогда работает только App::logic.
        let (ui_cmd_tx, ui_cmd_rx) = mpsc::channel();
        native::set_ui_handlers(
            {
                let (tx, ctx) = (ui_cmd_tx.clone(), ctx.clone());
                move || {
                    let _ = tx.send(UiCmd::Open);
                    ctx.request_repaint();
                }
            },
            {
                let (tx, ctx) = (ui_cmd_tx.clone(), ctx.clone());
                move || {
                    let _ = tx.send(UiCmd::Exit);
                    ctx.request_repaint();
                }
            },
            {
                let (tx, ctx) = (ui_cmd_tx, ctx.clone());
                move || {
                    let _ = tx.send(UiCmd::Activate);
                    ctx.request_repaint();
                }
            },
        );
        let mut monitor = Monitor::spawn(
            games,
            ctx.clone(),
            message_hwnd,
            settings.tracking_enabled,
        );
        // Автопауза (B6): флаг живёт в потоке монитора — синхронизируем при старте.
        monitor.set_auto_pause(settings.auto_pause_during_game);
        // Receiver забираем из Monitor до перемещения самого Monitor в App
        // (Receiver не Clone — владеем им отдельно).
        let monitor_rx = monitor.event_rx.take().unwrap();

        // Синхронизируем автозапуск с настройками и текущим путём к exe (как WPF:
        // события Checked/Unchecked срабатывают при начальной установке IsChecked).
        autostart::apply(&settings);

        let (maj, min, patch) = update::current_version();
        let version_text = format!("v{maj}.{min}.{patch}");

        let mut app = Self {
            settings: settings.clone(),
            monitor,
            tray,
            events,
            version_text,
            monitor_rx,
            task_tx: task_tx.clone(),
            task_rx,
            ui_cmd_rx,
            page: Page::Main,
            current_game: String::new(),
            status: base_status(&settings),
            game_row_visible: false,
            revert_at: None,
            match_time: String::new(),
            toggles: [
                ToggleState::new(settings.autostart_enabled),
                ToggleState::new(settings.start_in_background),
                ToggleState::new(settings.auto_pause_during_game),
            ],
            code_input: String::new(),
            code_hovered: false,
            code_focused: false,
            result_text: String::new(),
            result_color: theme::TEXT_SECONDARY,
            conn_override: None,
            update_status: None,
            busy: Busy::None,
            update_prompt: None,
            page_anim: None,
            win_outer: Rect::from_min_size(Pos2::ZERO, Vec2::new(WINDOW_W, 269.0)),
            press_at: None,
            fade_at: None,
            app_hidden: false,
            show_pending: false,
            exit_requested: false,
            top_before_settings: None,
            prev_page_rect: None,
            history_scroll: 0.0,
            history_thumb_drag: None,
            update_prompt_silent: false,
            started: Instant::now(),
            last_link_check: Instant::now(),
        };

        // «Запускать в фон»: вместе с автозапуском окно не показываем — программа
        // тихо работает из трева; окно откроется двойным кликом по значку.
        let start_in_background = settings.autostart_enabled && settings.start_in_background;
        if start_in_background {
            app.app_hidden = true;
        } else {
            // Мягкое появление окна (~150 мс) — как FadeIn в WPF.
            app.fade_at = Some(Instant::now());
        }
        if native::take_pending_activate() {
            // Сигнал пришёл до установки обработчиков — покажем окно на первом кадре.
            app.show_pending = true;
        }

        app.update_tray_tooltip();
        // Тихие проверки при запуске: привязка кода + обновления — не блокируют интерфейс.
        app.spawn_link_check(&ctx);
        app.spawn_update_check(&ctx, true);
        crate::debuglog::write(&format!(
            "App: запущен {}, игр в каталоге: {games_count}, трей-иконка: {}",
            app.version_text,
            if app.tray_alive() { "ok" } else { "нет HICON" }
        ));
        app
    }
}

impl eframe::App for App {
    // ---------- Жизненный цикл eframe ----------

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Прозрачное окно: рамку (градиент + hairline + тень) рисуем сами.
        [0.0, 0.0, 0.0, 0.0]
    }

    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // Окно скрыто/минимизировано/окклюдировано — работает только логика:
        // дренаж каналов, таймеры, close-обработка.
        self.tick_state(ctx, Phase::Logic);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Фактический прямоугольник окна — источник истины для рамки и анимаций.
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            self.win_outer = outer;
        }
        // Локальные координаты: (0,0) — левый верхний угол окна; content_rect —
        // весь прямоугольник окна (safe area на Windows пуста).
        let local = ctx.input(|i| i.content_rect());

        self.tick_state(&ctx, Phase::Ui);
        let alpha = self.fade_alpha();
        let now = Instant::now();

        // Рамка окна (градиент + hairline + тень) — на фоне, под контентом;
        // draw_window_frame сам inset'ит WIN_MARGIN.
        {
            let painter = ctx.layer_painter(egui::LayerId::background());
            theme::draw_window_frame(&painter, local, alpha);
        }

        // Контент страниц — видимая рамка окна (локальный rect минус прозрачное
        // поле); разметка абсолютная со своими полями (как Grid внутри Border).
        let content = local.shrink(theme::WIN_MARGIN);
        let desired_width = match self.page {
            Page::Main | Page::Settings => WINDOW_W,
            Page::History => HISTORY_SIZE.x,
        };
        let desired_height;
        {
            // Клон painter'а: рисование и ui.interact не конфликтуют заимствований.
            let painter = ui.painter().clone();
            desired_height = match self.page {
                Page::Main => self.draw_main_page(ui, &ctx, &painter, content, alpha, now),
                Page::Settings => self.draw_settings_page(ui, &ctx, &painter, content, alpha, now),
                Page::History => self.draw_history_page(ui, &ctx, &painter, content, alpha, now),
            };
            // Оверлей обновления — модалка-блокер: после страницы, до кнопок оверлея.
            if self.update_prompt.is_some() {
                self.draw_update_overlay(ui, &ctx, &painter, local, alpha);
            }
        }

        // Геометрия окна: переход между страницами (анимация) либо SizeToContent.
        self.apply_window_geometry(&ctx, desired_width, desired_height);
    }

    fn on_exit(&mut self) {
        self.tray.remove();
        self.monitor.stop();
        // Порт WPF OnExit → SingleInstance.Release(): освобождаем мьютекс,
        // чтобы следующий запуск (или перезапуск при обновлении) увидел свежий объект.
        crate::single_instance::release();
        crate::debuglog::write("App: выход");
    }
}
impl App {
    // ---------- Тик состояния: каналы, таймеры, close-флоу ----------

    /// Опорожнение каналов, таймеры и обработка жестов. `phase` различает Logic
    /// и Ui: eframe вызывает logic() и ui() в одном проходе над одними и теми
    /// же событиями, поэтому Escape закрепляем за Logic, колесо — за Ui (ровно
    /// один обработчик на жест). При скрытом окне работает только Logic-ветка.
    fn tick_state(&mut self, ctx: &Context, phase: Phase) {
        let now = Instant::now();

        // Команды трея и второго экземпляра.
        while let Ok(cmd) = self.ui_cmd_rx.try_recv() {
            match cmd {
                UiCmd::Open | UiCmd::Activate => self.show_from_tray(ctx),
                UiCmd::Exit => self.on_exit_requested(ctx),
            }
        }

        // События монитора игр.
        while let Ok(ev) = self.monitor_rx.try_recv() {
            match ev {
                MonitorEvent::GameStarted(game) => {
                    self.current_game = game.clone();
                    self.game_row_visible = true;
                    self.set_status(
                        StatusKind::Accent,
                        &format!("{game} запущена"),
                        GAME_RUNNING_SUBTITLE,
                    );
                }
                MonitorEvent::GameStopped => {
                    self.revert_at = None;
                    self.game_row_visible = false;
                    self.current_game.clear();
                    self.set_status(StatusKind::Idle, "Ожидание запуска игры", WAITING_SUBTITLE);
                }
                MonitorEvent::MatchFound(game) => {
                    crate::debuglog::write(&format!("MATCH FOUND: {game}"));
                    let time = chrono::Local::now().format("%H:%M:%S").to_string();
                    self.match_time = time.clone();
                    self.set_status(StatusKind::Success, "Матч найден", &format!("Время: {time}"));
                    // Через 90 секунд статус возвращается к «Игра запущена».
                    self.revert_at = Some(now + MATCH_REVERT);
                    // Отправка в Telegram не блокирует интерфейс.
                    let s = self.settings.clone();
                    let tx = self.task_tx.clone();
                    let ctx2 = ctx.clone();
                    let game2 = game.clone();
                    std::thread::spawn(move || {
                        let agent = server::make_agent();
                        let text =
                            format!("{game2} — матч найден! ({time})\nВозвращайтесь в игру.");
                        let (ok, message) = server::notify(&agent, &s, &text);
                        crate::debuglog::write(&format!("Notify матч: ok={ok} сообщение='{message}'"));
                        let _ = tx.send(TaskMsg::MatchNotify { game: game2, ok, message });
                        ctx2.request_repaint();
                    });
                }
            }
        }

        // Ответы сетевых задач.
        while let Ok(msg) = self.task_rx.try_recv() {
            self.on_task_msg(ctx, msg);
        }

        // Таймеры — работают и в скрытом окне.
        if let Some(until) = self.revert_at {
            if now >= until {
                self.revert_at = None;
                if !self.current_game.is_empty() {
                    self.set_status(
                        StatusKind::Accent,
                        &format!("{} запущена", self.current_game),
                        GAME_RUNNING_SUBTITLE,
                    );
                }
            }
        }
        if now.duration_since(self.last_link_check) >= LINK_CHECK_EVERY {
            self.last_link_check = now;
            self.spawn_link_check(ctx);
        }

        // Close-флоу и Escape — только на этапе Logic (команды этого кадра).
        if phase == Phase::Logic {
            if ctx.input(|i| i.viewport().close_requested()) {
                if self.exit_requested || !self.settings.minimize_to_tray {
                    // Выход: CancelClose не шлём — eframe завершит луп и вызовет on_exit().
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    self.hide_to_tray();
                }
            }
            let events = ctx.input(|i| i.events.clone());
            for ev in &events {
                if let Event::Key { key: Key::Escape, pressed: true, repeat: false, .. } = ev {
                    if self.page == Page::History {
                        self.close_history();
                    } else {
                        self.on_close_clicked(ctx);
                    }
                }
            }
        }

        // Скрытое окно (трей-режим): держим его скрытым и будим луп, чтобы
        // Drain каналов и таймеры продолжали работать.
        if self.app_hidden {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            ctx.request_repaint();
            return;
        }
        if self.show_pending {
            self.show_pending = false;
            self.show_from_tray(ctx);
        }

        // Колесо мыши — прокрутка истории (только этап Ui).
        if phase == Phase::Ui && self.page == Page::History {
            let mut dy = 0.0;
            let events = ctx.input(|i| i.events.clone());
            for ev in &events {
                if let Event::MouseWheel { unit, delta, .. } = ev {
                    dy += -delta.y * match unit {
                        MouseWheelUnit::Line => 48.0,
                        MouseWheelUnit::Page => 480.0,
                        MouseWheelUnit::Point => 1.0,
                    };
                }
            }
            if dy != 0.0 {
                self.history_scroll = (self.history_scroll + dy).max(0.0);
            }
        }

        // Анимации: репернт, пока что-то движется.
        let mut animating = false;
        for t in self.toggles.iter_mut() {
            t.progress(now);
            if t.animating() {
                animating = true;
            }
        }
        if animating {
            ctx.request_repaint();
        }
        if let Some(at) = self.press_at {
            if at.elapsed() >= Duration::from_millis(140) {
                self.press_at = None;
            } else {
                ctx.request_repaint();
            }
        }
        if self.page_anim.is_some() {
            ctx.request_repaint();
        }
        if self.fade_at.is_some() {
            ctx.request_repaint();
        }
        // Дышащая pulse-волна орба — непрерывный repaint, пока открыта главная.
        if self.page == Page::Main {
            ctx.request_repaint();
        }
    }

    // ---------- Ответы фоновых задач ----------

    fn on_task_msg(&mut self, ctx: &Context, msg: TaskMsg) {
        match msg {
            TaskMsg::LinkCheck(check) => {
                // Тихая проверка: код отвязали в боте — сбрасываем подключение.
                if check == server::LinkCheck::NotLinked && !self.settings.linked_code.is_empty() {
                    self.settings.linked_code.clear();
                    settings::save(&self.settings);
                    self.apply_connection_state(Some("Неверный код"));
                    self.update_status_for_state();
                    self.tray.balloon(
                        "MMChecker",
                        "Код был отвязан в боте. Подключение сброшено — введите новый код, чтобы снова получать уведомления.",
                        8000,
                    );
                }
            }
            TaskMsg::CodeCheck { ok, message, code } => {
                if !ok {
                    self.set_result(&message, theme::ERROR);
                    self.busy = Busy::None;
                } else {
                    // Применяем код (пока ждали, пользователь мог напечатать другой).
                    self.settings.linked_code = code;
                    settings::save(&self.settings);
                    self.apply_connection_state(None);
                    self.spawn_link_check(ctx);
                    self.update_status_for_state();
                    self.set_result(
                        "Номер подтверждён сервером. Отправляю подтверждение…",
                        theme::TEXT_SECONDARY,
                    );
                    // Подтверждающее уведомление (busy остаётся Connect).
                    let s = self.settings.clone();
                    let tx = self.task_tx.clone();
                    let ctx2 = ctx.clone();
                    std::thread::spawn(move || {
                        let agent = server::make_agent();
                        let (ok, message) = server::notify(
                            &agent,
                            &s,
                            "MMChecker: подключение установлено.\nУведомления о найденных матчах будут приходить в этот чат.",
                        );
                        let _ = tx.send(TaskMsg::ConnectNotify(ok, message));
                        ctx2.request_repaint();
                    });
                }
            }
            TaskMsg::ConnectNotify(ok, message) => {
                self.busy = Busy::None;
                if ok {
                    self.set_result("Подключено. Тестовое сообщение отправлено.", theme::SUCCESS);
                } else {
                    self.set_result(
                        &format!("Номер принят, но сообщение не доставлено: {message}"),
                        theme::ERROR,
                    );
                }
            }
            TaskMsg::TestNotify(ok, message) => {
                self.busy = Busy::None;
                if ok {
                    self.tray.balloon("Telegram", "Тестовое сообщение доставлено.", 4000);
                } else {
                    self.tray.balloon("Telegram", &message, 6000);
                    // Сервер сказал «код не найден» — значит, его отвязали в боте.
                    self.spawn_link_check(ctx);
                }
            }
            TaskMsg::LatestUpdate { silent, result } => {
                self.busy = Busy::None;
                match result {
                    Err(_) => {
                        if !silent {
                            self.set_update_status(
                                "Не удалось связаться с GitHub и сервером обновлений. Проверьте подключение к интернету.",
                                theme::ERROR,
                            );
                        }
                    }
                    Ok(None) => {
                        self.set_update_status("Установлена актуальная версия.", theme::SUCCESS);
                    }
                    Ok(Some(info)) => {
                        if !update::is_newer(&info.tag) {
                            self.set_update_status("Установлена актуальная версия.", theme::SUCCESS);
                        } else if info.tag.eq_ignore_ascii_case(&self.settings.skipped_update_tag) {
                            // Пользователь уже скрывал именно эту версию — молчим.
                        } else {
                            self.update_prompt = Some(info);
                            self.update_prompt_silent = silent;
                        }
                    }
                }
            }
            TaskMsg::InstallUpdate(result) => {
                match result {
                    Ok(()) => {
                        // Перезапуск: освобождаем мьютекс, запускаем новый exe, закрываемся.
                        crate::single_instance::release();
                        if let Ok(exe) = std::env::current_exe() {
                            self.shell_execute(&exe.to_string_lossy(), "", "");
                        }
                        self.exit_requested = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    Err(e) => {
                        self.tray.balloon(
                            "MMChecker",
                            &format!("Не удалось установить обновление: {e}"),
                            8000,
                        );
                        self.busy = Busy::None;
                        self.update_prompt = None;
                    }
                }
            }
            TaskMsg::MatchNotify { game, ok, message } => {
                self.events.add(&game, ok, Some(&message));
                if !ok {
                    self.tray.balloon("Telegram", &format!("Ошибка отправки: {message}"), 6000);
                }
            }
        }
    }
    // ---------- Жизненный цикл окна ----------

    /// Показать окно (двойной клик по значку, «Открыть MMChecker», второй экземпляр):
    /// мягкое появление ~150 мс, позиция сохраняется (окно не уничтожалось).
    fn show_from_tray(&mut self, ctx: &Context) {
        self.app_hidden = false;
        self.fade_at = Some(Instant::now());
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    }

    /// Свернуть в трей (кнопка закрытия / Escape при «остаётся в трее»).
    fn hide_to_tray(&mut self) {
        self.app_hidden = true;
    }

    /// Кнопка закрытия / Escape: сворачивание в трей либо полный выход.
    fn on_close_clicked(&mut self, ctx: &Context) {
        if self.settings.minimize_to_tray {
            self.hide_to_tray();
        } else {
            self.on_exit_requested(ctx);
        }
    }

    /// Полный выход (значок «Выход», перезапуск обновления, Alt+F4 без сворачивания).
    fn on_exit_requested(&mut self, ctx: &Context) {
        self.exit_requested = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Альфа fade-in окна (CubicEase EaseOut, 150 мс); по завершении сбрасывается.
    fn fade_alpha(&mut self) -> f32 {
        let Some(at) = self.fade_at else {
            return 1.0;
        };
        let t = at.elapsed().as_secs_f32() / FADE_IN.as_secs_f32();
        if t >= 1.0 {
            self.fade_at = None;
            return 1.0;
        }
        theme::cubic_out(t)
    }

    /// Сжатие орба при нажатии: 1 → 0.92 → 1 по 70 мс (cubic-out), тактильный
    /// отклик в духе macOS (порт AnimateStatusPress).
    fn press_scale(&self) -> f32 {
        const DOWN: f32 = 0.070;
        const UP: f32 = 0.070;
        let Some(at) = self.press_at else {
            return 1.0;
        };
        let e = at.elapsed().as_secs_f32();
        if e < DOWN {
            1.0 - 0.08 * theme::cubic_out(e / DOWN)
        } else if e < DOWN + UP {
            0.92 + 0.08 * theme::cubic_out((e - DOWN) / UP)
        } else {
            1.0
        }
    }

    // ---------- Навигация между страницами ----------

    /// Начать переход: фиксируем исходные размер/позицию, цель — на measuring-кадре.
    fn begin_transition(&mut self, target: Page) {
        if self.page == target || self.page_anim.is_some() {
            return;
        }
        self.press_at = None;
        if target == Page::History {
            // Снапшот страницы до истории — точный возврат (позиция + размер).
            self.prev_page_rect = Some((self.page, self.win_outer.size(), self.win_outer.min));
        }
        self.page = target;
        self.page_anim = Some(PageAnim {
            from_size: self.win_outer.size(),
            to_size: Vec2::ZERO,
            from_pos: self.win_outer.min,
            to_pos: Pos2::ZERO,
            start: Instant::now(),
            measuring: true,
        });
    }

    /// Вертикальная посадка перехода (порт anchorTop в ShowSettingsPage):
    /// нижний край окна должен остаться в рабочей области.
    fn transition_target(&self, ctx: &Context, size: Vec2) -> Pos2 {
        let cur = self.win_outer.min;
        if self.page == Page::History {
            // История — отдельное широкое «окно»: центрируем в рабочей области.
            let scale = ctx.pixels_per_point().max(0.01);
            let (l, t, r, b) = native::work_area();
            let work = Rect::from_two_pos(
                Pos2::new(l / scale, t / scale),
                Pos2::new(r / scale, b / scale),
            );
            let x = (work.center().x - size.x / 2.0).max(work.left());
            let y = (work.center().y - size.y / 2.0).max(work.top());
            return Pos2::new(x, y);
        }
        // Главная/настройки: якорь — верхний край (до настроек — сохранённый).
        let anchor = if self.page == Page::Settings {
            cur.y
        } else {
            self.top_before_settings.unwrap_or(cur.y)
        };
        let scale = ctx.pixels_per_point().max(0.01);
        let (_, t, _, b) = native::work_area();
        let work_top = t / scale;
        let work_bottom = b / scale;
        let y = anchor.max(work_top).min((work_bottom - size.y).max(work_top));
        Pos2::new(cur.x, y)
    }

    /// Геометрия окна: анимация перехода (180 мс, cubic ease-in-out) либо
    /// SizeToContent (высота = высота контента, как в WPF).
    fn apply_window_geometry(&mut self, ctx: &Context, desired_width: f32, desired_height: f32) {
        // Measuring-кадр: фиксируем цель перехода от первого кадра новой страницы.
        if self.page_anim.as_ref().is_some_and(|a| a.measuring) {
            let mut target: Option<(Vec2, Pos2)> = None;
            if self.page != Page::History {
                // Возврат из истории — точный снапшот страницы-владельца.
                if let Some((_, size, pos)) = self.prev_page_rect {
                    target = Some((size, pos));
                }
            }
            if target.is_none() {
                let size = Vec2::new(desired_width, desired_height);
                let pos = self.transition_target(ctx, size);
                target = Some((size, pos));
            }
            if let (Some((size, pos)), Some(anim)) = (target, self.page_anim.as_mut()) {
                anim.measuring = false;
                anim.to_size = size;
                anim.to_pos = pos;
            }
            if self.page != Page::History {
                self.prev_page_rect = None;
            }
        }

        if let Some(anim) = self.page_anim.clone() {
            if anim.done() {
                // Цель зафиксирована — переход завершён, дальше SizeToContent.
                self.page_anim = None;
                if self.page == Page::Settings {
                    self.top_before_settings = Some(anim.from_pos.y);
                } else {
                    self.top_before_settings = None;
                }
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(anim.to_size));
                if (anim.from_pos - anim.to_pos).length() > 0.5 {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(anim.to_pos));
                }
                return;
            }
            let e = theme::cubic_in_out(anim.t());
            let size = theme::lerp_vec2(anim.from_size, anim.to_size, e);
            let pos = theme::lerp_pos2(anim.from_pos, anim.to_pos, e);
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            return;
        }

        // SizeToContent: шлём целевой размер, если он отличается более чем на полпикселя.
        let current = ctx
            .input(|i| i.viewport().inner_rect.map(|r| r.size()))
            .unwrap_or(Vec2::ZERO);
        let target = Vec2::new(desired_width, desired_height);
        if (target - current).length() > 0.5 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(target));
        }
    }

    // ---------- Обработчики навигации ----------

    /// Шестерёнка: мгновенное локальное состояние подключения + тихая проверка
    /// на сервере, затем переход на настройки.
    fn open_settings(&mut self, ctx: &Context) {
        self.apply_connection_state(None);
        self.spawn_link_check(ctx);
        self.begin_transition(Page::Settings);
    }

    /// «Назад»: переход на главную + обновление статуса под текущее состояние.
    fn go_back(&mut self, _ctx: &Context) {
        self.begin_transition(Page::Main);
        self.update_status_for_state();
    }

    /// Ссылка «История событий»: внутренняя страница 780×480 (порт отдельного окна).
    fn open_history(&mut self) {
        self.history_scroll = 0.0;
        self.history_thumb_drag = None;
        self.begin_transition(Page::History);
    }

    /// Закрытие истории: точный возврат на страницу-владелец.
    fn close_history(&mut self) {
        let target = self.prev_page_rect.map(|s| s.0).unwrap_or(Page::Main);
        self.begin_transition(target);
    }
    // ---------- Фоновые задачи ----------

    /// Тихая проверка привязки кода на сервере (порт VerifyConnectionWithServerAsync).
    fn spawn_link_check(&self, ctx: &Context) {
        if self.settings.linked_code.trim().is_empty() {
            return;
        }
        let s = self.settings.clone();
        let tx = self.task_tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let agent = server::make_agent();
            let check = server::check_link(&agent, &s, &s.linked_code);
            let _ = tx.send(TaskMsg::LinkCheck(check));
            ctx2.request_repaint();
        });
    }

    /// Проверка обновлений (порт CheckForUpdatesAsync): silent — при старте,
    /// без текстового отчёта; manual — с «Проверяю обновления…» и блокировкой кнопки.
    fn spawn_update_check(&mut self, ctx: &Context, silent: bool) {
        if !silent {
            self.set_update_status("Проверяю обновления…", theme::TEXT_SECONDARY);
        }
        let s = self.settings.clone();
        let tx = self.task_tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let gh = update::make_github_agent();
            let agent = server::make_agent();
            let result = update::get_latest(&gh, &agent, &s);
            let _ = tx.send(TaskMsg::LatestUpdate { silent, result });
            ctx2.request_repaint();
        });
    }

    // ---------- Кнопки настроек: Telegram ----------

    /// «Подключить»: проверка кода на сервере, затем подтверждающее уведомление.
    fn on_connect_clicked(&mut self, ctx: &Context) {
        let code = self.code_input.trim().to_ascii_uppercase();
        if !server::is_valid_connection_code(&code) {
            self.set_result(
                "Код подключения не распознан. Скопируйте его из бота целиком (12 символов).",
                theme::ERROR,
            );
            return;
        }
        self.busy = Busy::Connect;
        self.set_result("Проверяю код на сервере…", theme::TEXT_SECONDARY);
        let s = self.settings.clone();
        let tx = self.task_tx.clone();
        let ctx2 = ctx.clone();
        let code2 = code.clone();
        std::thread::spawn(move || {
            let agent = server::make_agent();
            let (ok, message) = server::check_code(&agent, &s, &code2);
            let _ = tx.send(TaskMsg::CodeCheck { ok, message, code: code2 });
            ctx2.request_repaint();
        });
    }

    /// «Отключить»: чистим локальный код и сбрасываем состояние.
    fn on_disconnect_clicked(&mut self, ctx: &Context) {
        self.settings.linked_code.clear();
        settings::save(&self.settings);
        self.apply_connection_state(None);
        self.spawn_link_check(ctx);
        self.update_status_for_state();
        self.set_result(
            "Telegram отключён в приложении. Чтобы отвязать номер и на сервере, отправьте боту команду /unlink.",
            theme::IDLE,
        );
    }

    /// «Проверить уведомление»: тестовое сообщение в Telegram через сервер.
    fn on_test_clicked(&mut self, ctx: &Context) {
        self.tray.balloon("MMChecker", "Отправляю тестовое сообщение в Telegram…", 6000);
        self.busy = Busy::Test;
        let s = self.settings.clone();
        let tx = self.task_tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let agent = server::make_agent();
            let (ok, message) = server::notify(
                &agent,
                &s,
                "MMChecker: тестовое сообщение. Так будут приходить уведомления о найденных матчах.",
            );
            let _ = tx.send(TaskMsg::TestNotify(ok, message));
            ctx2.request_repaint();
        });
    }

    // ---------- Кнопка статуса и статус ----------

    /// Круглая кнопка статуса: без подключения — открывает настройки,
    /// иначе переключает отслеживание (порт OnStatusButtonClick).
    fn on_status_button(&mut self, ctx: &Context) {
        self.press_at = Some(Instant::now());
        if self.settings.linked_code.trim().is_empty() {
            self.open_settings(ctx);
            return;
        }
        self.settings.tracking_enabled = !self.settings.tracking_enabled;
        settings::save(&self.settings);
        self.monitor.set_enabled(self.settings.tracking_enabled);
        self.update_status_for_state();
    }

    /// Порт UpdateStatusForCurrentState: заголовок/подзаголовок статуса.
    /// Орб и футер рисуются из тех же данных в draw_main_page.
    fn update_status_for_state(&mut self) {
        if !self.settings.tracking_enabled {
            self.set_status(
                StatusKind::Idle,
                "Отслеживание выключено",
                "Нажмите кнопку запуска, чтобы включить отслеживание.",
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

    /// Порт SetStatus: заголовок + подзаголовок + подсказка значка в трее.
    fn set_status(&mut self, kind: StatusKind, title: &str, subtitle: &str) {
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
    // ---------- Состояния и цвета ----------

    /// Цвет заголовка статуса: Idle — primary, Accent — осветлённый акцент
    /// (контраст ≥ 4.5:1 по HIG), Success — зелёный.
    fn status_title_color(&self) -> Color32 {
        match self.status.kind {
            StatusKind::Idle => theme::TEXT_PRIMARY,
            StatusKind::Accent => theme::ACCENT_TEXT,
            StatusKind::Success => theme::SUCCESS,
        }
    }

    /// Состояние орба — чистая функция от (привязка, отслеживание):
    /// не привязан → жёлтый «!»; отслеживание → красный стоп; иначе → пуск.
    fn orb_state(&self) -> (Color32, widgets::OrbGlyph) {
        if self.settings.linked_code.trim().is_empty() {
            (theme::WARNING, widgets::OrbGlyph::Warning)
        } else if self.settings.tracking_enabled {
            (theme::ERROR, widgets::OrbGlyph::Stop)
        } else {
            (theme::SUCCESS, widgets::OrbGlyph::Play)
        }
    }

    /// Порт ApplyConnectionState: подпись «Неверный код» для случая отвязки
    /// в боте. Остальное (точка, кнопки, поле) выводится из settings в отрисовке.
    fn apply_connection_state(&mut self, invalid_code_text: Option<&str>) {
        self.conn_override = invalid_code_text.map(|s| s.to_owned());
    }

    fn set_result(&mut self, text: &str, color: Color32) {
        self.result_text = text.to_owned();
        self.result_color = color;
    }

    fn set_update_status(&mut self, text: &str, color: Color32) {
        self.update_status = Some((text.to_owned(), color));
    }

    fn tray_alive(&self) -> bool {
        self.tray.has_icon()
    }

    // ---------- Оверлей обновления ----------

    /// «Да»: скачивание и установка (busy остаётся CheckUpdates — кнопка
    /// блокирована, как await в WPF).
    fn on_prompt_install(&mut self, ctx: &Context) {
        let Some(info) = self.update_prompt.take() else {
            return;
        };
        self.tray.balloon("MMChecker", "Скачиваю обновление…", 4000);
        let tx = self.task_tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let agent = server::make_agent();
            let result = update::download_and_apply(&agent, &info);
            let _ = tx.send(TaskMsg::InstallUpdate(result));
            ctx2.request_repaint();
        });
    }

    /// «Нет»: пропустить этот раз.
    fn on_prompt_skip(&mut self) {
        self.update_prompt = None;
        self.busy = Busy::None;
    }

    /// «Больше не предлагать»: скрываем именно эту версию.
    fn on_prompt_never(&mut self) {
        if let Some(info) = self.update_prompt.take() {
            self.settings.skipped_update_tag = info.tag;
            settings::save(&self.settings);
            if !self.update_prompt_silent {
                self.set_update_status(
                    "Предложения обновлений этой версии скрыты.",
                    theme::TEXT_SECONDARY,
                );
            }
        }
        self.busy = Busy::None;
    }

    // ---------- Shell ----------

    /// Открытие URL или пути через ShellExecuteW (порт Process.Start
    /// UseShellExecute=true). Успех — возвращённый HINSTANCE > 32.
    fn shell_execute(&self, file: &str, parameters: &str, directory: &str) -> bool {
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

    /// Бот в Telegram: сначала tg://, при неудаче — веб-версия.
    fn open_bot(&self) {
        if !self.shell_execute(BOT_URL, "", "") {
            self.shell_execute(BOT_URL_FALLBACK, "", "");
        }
    }

    fn open_github(&self) {
        self.shell_execute(GITHUB_URL, "", "");
    }

    /// Папка данных %APPDATA%\MMChecker (порт OnOpenDataFolderClicked).
    fn open_data_folder(&self) {
        let dir = crate::data_dir();
        self.shell_execute(&dir.to_string_lossy(), "", "");
    }
}

/// Начальное состояние статуса (порт конструктора: UpdateStatusForCurrentState
/// до первого кадра; GameStarted/Stopped придут событиями монитора).
fn base_status(settings: &settings::AppSettings) -> StatusInfo {
    if !settings.tracking_enabled {
        StatusInfo {
            kind: StatusKind::Idle,
            title: "Отслеживание выключено".to_owned(),
            subtitle: "Нажмите кнопку запуска, чтобы включить отслеживание.".to_owned(),
        }
    } else {
        StatusInfo {
            kind: StatusKind::Idle,
            title: "Ожидание запуска игры".to_owned(),
            subtitle: WAITING_SUBTITLE.to_owned(),
        }
    }
}
impl App {
    // ---------- Главная страница ----------

    /// Рисует главную страницу; возвращает итоговую высоту окна
    /// (низ контента + нижнее поле 18 + прозрачное поле рамки).
    fn draw_main_page(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        painter: &egui::Painter,
        content: Rect,
        alpha: f32,
        now: Instant,
    ) -> f32 {
        let frame = content; // видимая рамка окна (локальный rect минус WIN_MARGIN)
        let page_x = frame.left() + 20.0;
        let page_w = frame.width() - 40.0;
        let pulse_t =
            (now - self.started).as_secs_f32() % PULSE_PERIOD.as_secs_f32() / PULSE_PERIOD.as_secs_f32();

        // ----- Titlebar: название + шестерёнка + крестик (Margin 20,14,12,0) -----
        let tb_y = frame.top() + 14.0;
        let tb_h = 32.0;
        let close_size = widgets::icon_button_size(painter, widgets::IconButtonContent::Close);
        let gear_size = widgets::icon_button_size(painter, widgets::IconButtonContent::Gear);
        let close_rect = Rect::from_min_size(
            Pos2::new(frame.right() - 12.0 - close_size.x, tb_y),
            close_size,
        );
        let gear_rect = Rect::from_min_size(
            Pos2::new(close_rect.left() - gear_size.x, tb_y),
            gear_size,
        );
        // Перетаскивание окна — вся строка заголовка кроме зон кнопок.
        let drag_rect = Rect::from_two_pos(
            Pos2::new(frame.left(), tb_y),
            Pos2::new(gear_rect.left(), tb_y + tb_h),
        );
        let drag_resp = ui.interact(drag_rect, Id::unique("tb_drag_main"), Sense::click_and_drag());
        if drag_resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        // Wordmark по центру строки (стиль macOS-заголовка, HIG).
        painter.text(
            Pos2::new(frame.center().x, tb_y + tb_h / 2.0),
            Align2::CENTER_CENTER,
            "MMChecker",
            theme::font_bold(16.0),
            theme::fade(theme::TEXT_PRIMARY, alpha),
        );
        let gear = widgets::draw_icon_button(
            ui,
            painter,
            gear_rect,
            widgets::IconButtonContent::Gear,
            alpha,
            Id::unique("main_gear"),
        );
        if gear.clicked {
            self.open_settings(ctx);
        }
        let close = widgets::draw_icon_button(
            ui,
            painter,
            close_rect,
            widgets::IconButtonContent::Close,
            alpha,
            Id::unique("main_close"),
        );
        if close.clicked {
            self.on_close_clicked(ctx);
        }

        // ----- Карточка статуса (Padding 18,18; орб 64×64 + текстовая колонка) -----
        let card_top = frame.top() + 52.0;
        let orb_size = 64.0;
        let text_w = 292.0;
        let title_galley =
            painter.layout_no_wrap(self.status.title.clone(), theme::font_bold(16.0), Color32::WHITE);
        let title_h = title_galley.size().y;
        let mut fmt = egui::TextFormat::simple(theme::font_body(13.0), Color32::WHITE);
        fmt.line_height = Some(18.0);
        let mut job = egui::text::LayoutJob::simple_format(self.status.subtitle.clone(), fmt);
        job.wrap.max_width = text_w;
        let sub_galley = painter.layout_job(job);
        let text_h = title_h + 5.0 + sub_galley.size().y;
        let card_h = 36.0 + text_h.max(orb_size);
        let card_rect = Rect::from_min_size(
            Pos2::new(frame.left() + 20.0, card_top),
            Vec2::new(page_w, card_h),
        );
        widgets::card(painter, card_rect, alpha);

        // Орб статуса: свечение + pulse + диск + кольцо + глиф; клик — кнопка статуса.
        let orb_rect = Rect::from_min_size(
            Pos2::new(card_rect.left() + 18.0, card_rect.center().y - orb_size / 2.0),
            Vec2::splat(orb_size),
        );
        let (orb_color, orb_glyph) = self.orb_state();
        let scale = self.press_scale();
        let orb_btn = widgets::draw_orb(
            ui,
            painter,
            orb_rect,
            orb_color,
            orb_glyph,
            pulse_t,
            0.55,
            scale,
            alpha,
            Id::unique("status_orb"),
        );
        if orb_btn.clicked {
            self.on_status_button(ctx);
        }

        // Текстовая колонка: заголовок (цвет по состоянию) + подзаголовок (перенос).
        let text_x = orb_rect.right() + 18.0;
        let ty = card_rect.center().y - text_h / 2.0;
        painter.text(
            Pos2::new(text_x, ty),
            Align2::LEFT_TOP,
            &self.status.title,
            theme::font_bold(16.0),
            theme::fade(self.status_title_color(), alpha),
        );
        painter.galley(
            Pos2::new(text_x, ty + title_h + 5.0),
            sub_galley,
            theme::fade(theme::TEXT_SECONDARY, alpha),
        );
        // ----- Строка об игре (AccentSoft + живая точка; Margin 0,12,0,0; Padding 16,11) -----
        let mut y = card_rect.bottom() + 12.0;
        if self.game_row_visible && !self.current_game.is_empty() {
            let game_font = theme::font_bold(13.0);
            let text = format!("Отслеживаются игры: {}", self.current_game);
            let galley = painter.layout_no_wrap(text.clone(), game_font.clone(), Color32::WHITE);
            let row_h = galley.size().y + 22.0; // Padding 11×2
            let row_rect = Rect::from_min_size(Pos2::new(page_x, y), Vec2::new(page_w, row_h));
            painter.add(Shape::rect_filled(
                row_rect,
                CornerRadius::same(12),
                theme::fade(theme::ACCENT_SOFT, alpha),
            ));
            painter.add(Shape::rect_stroke(
                row_rect,
                CornerRadius::same(12),
                Stroke::new(1.0, theme::fade(theme::ACCENT_SOFT_BORDER, alpha)),
                StrokeKind::Inside,
            ));
            // Правый блок (DockPanel.Dock=Right): точка 7 + «запущена» 13 SemiBold.
            let state_font = theme::font_bold(13.0);
            let state_galley =
                painter.layout_no_wrap("запущена".to_owned(), state_font.clone(), Color32::WHITE);
            let state_w = 7.0 + 7.0 + state_galley.size().x; // точка + Margin 7,0,0,0
            let state_x = row_rect.right() - 16.0 - state_w;
            painter.add(Shape::circle_filled(
                Pos2::new(state_x + 3.5, row_rect.center().y),
                3.5,
                theme::fade(theme::ACCENT_TEXT, alpha),
            ));
            painter.text(
                Pos2::new(state_x + 14.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                "запущена",
                state_font,
                theme::fade(theme::ACCENT_TEXT, alpha),
            );
            // Левый текст с CharacterEllipsis.
            let max_text_w = row_rect.width() - 32.0 - state_w - 12.0; // Padding + Margin 12
            ellipsis(
                painter,
                Pos2::new(row_rect.left() + 16.0, row_rect.center().y),
                max_text_w,
                &text,
                game_font,
                theme::fade(theme::TEXT_PRIMARY, alpha),
            );
            y = row_rect.bottom();
        }

        // ----- Состояние Telegram (FooterText: HintText, Margin 4,14,4,0) -----
        y += 14.0;
        let connected = !self.settings.linked_code.trim().is_empty();
        let footer = if connected {
            format!(
                "Telegram: подключено — код {}. Уведомления о матчах будут приходить в Telegram.",
                self.settings.linked_code.trim()
            )
        } else {
            "Telegram: не подключено. Откройте бота, отправьте ему любое сообщение и введите полученный код подключения в настройках.".to_owned()
        };
        let footer_h = widgets::hint_text(
            painter,
            Pos2::new(page_x + 4.0, y),
            page_w - 8.0,
            &footer,
            alpha,
        );
        y += footer_h;

        // ----- История событий + версия (DockPanel Margin 4,10,4,0) -----
        y += 10.0;
        let (_, link_clicked) = widgets::linked_hint(
            ui,
            painter,
            Pos2::new(page_x + 4.0, y),
            page_w - 8.0,
            &[widgets::Run {
                text: "История событий",
                link: true,
            }],
            alpha,
            Id::unique("main_history_link"),
        );
        if link_clicked == Some(0) {
            self.open_history();
        }
        painter.text(
            Pos2::new(frame.right() - 24.0, y),
            Align2::RIGHT_TOP,
            &self.version_text,
            theme::font_mono(11.0),
            theme::fade(theme::TERTIARY, alpha),
        );
        y += 17.0; // строка истории — одна (LinkHeight 17)

        // Итоговая высота окна: низ контента + нижнее поле 18 + поле рамки.
        y + 18.0 + theme::WIN_MARGIN
    }
}

// ---------- Хелперы разметки ----------

/// Высота FieldLabel (11, полужирный) — для раскладки секций настроек.
fn field_label_height(painter: &egui::Painter, text: &str) -> f32 {
    painter
        .layout_no_wrap(text.to_owned(), theme::font_bold(11.0), Color32::WHITE)
        .size()
        .y
}

/// Текст с обрезкой по ширине и многоточием (CharacterEllipsis). `pos` — левый
/// центр строки. Возвращает обрезанную строку (для отладки/заголовков).
fn ellipsis(painter: &egui::Painter, pos: Pos2, max_w: f32, text: &str, font: FontId, color: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
    if galley.size().x <= max_w {
        painter.text(pos, Align2::LEFT_CENTER, text, font, color);
        return;
    }
    // Бинарный поиск префикса, который влезает в ширину (с учётом «…» и пробела).
    let ell = "…";
    let mut lo = 0usize;
    let mut hi = text.chars().count();
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let cand: String = text.chars().take(mid).collect();
        let g = painter.layout_no_wrap(
            format!("{cand}{ell}"),
            font.clone(),
            Color32::WHITE,
        );
        if g.size().x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = text.chars().take(lo).collect();
    // Хвостовой пробел перед многоточием убираем (как CharacterEllipsis).
    while out.ends_with(' ') {
        out.pop();
    }
    out.push('…');
    painter.text(pos, Align2::LEFT_CENTER, &out, font, color);
}
impl App {
    // ---------- Страница настроек ----------

    /// Рисует страницу настроек; возвращает итоговую высоту окна.
    /// Раскладка — абсолютная, секции карточками (порт SettingsPage из XAML):
    /// TELEGRAM / ПОВЕДЕНИЕ / ОБНОВЛЕНИЯ / ДАННЫЕ.
    fn draw_settings_page(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        painter: &egui::Painter,
        content: Rect,
        alpha: f32,
        now: Instant,
    ) -> f32 {
        let frame = content;
        let page_x = frame.left() + 20.0;
        let page_w = frame.width() - 40.0;

        // ----- Titlebar: «Назад» слева, крестик справа (Margin 20,14,12,0) -----
        let tb_y = frame.top() + 14.0;
        let tb_h = 32.0;
        let back_size = widgets::icon_button_size(painter, widgets::IconButtonContent::Back);
        let close_size = widgets::icon_button_size(painter, widgets::IconButtonContent::Close);
        let back_rect = Rect::from_min_size(Pos2::new(frame.left() + 20.0, tb_y), back_size);
        let close_rect = Rect::from_min_size(
            Pos2::new(frame.right() - 12.0 - close_size.x, tb_y),
            close_size,
        );
        let drag_rect = Rect::from_two_pos(
            Pos2::new(back_rect.right() + 4.0, tb_y),
            Pos2::new(close_rect.left(), tb_y + tb_h),
        );
        let drag_resp = ui.interact(drag_rect, Id::unique("tb_drag_settings"), Sense::click_and_drag());
        if drag_resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let back = widgets::draw_icon_button(
            ui,
            painter,
            back_rect,
            widgets::IconButtonContent::Back,
            alpha,
            Id::unique("settings_back"),
        );
        if back.clicked {
            self.go_back(ctx);
        }
        let close = widgets::draw_icon_button(
            ui,
            painter,
            close_rect,
            widgets::IconButtonContent::Close,
            alpha,
            Id::unique("settings_close"),
        );
        if close.clicked {
            self.on_close_clicked(ctx);
        }

        // ----- Контент -----
        let mut y = frame.top() + 52.0;
        let cx = page_x + 18.0; // контент карточки (Padding 18,14)
        let cw = page_w - 36.0;

        // Замер высоты подсказки (HintText: 11.5, LineHeight 17, перенос).
        let measure_hint = |text: &str, width: f32| -> f32 {
            let mut fmt = egui::TextFormat::simple(theme::font_body(11.5), Color32::WHITE);
            fmt.line_height = Some(17.0);
            let mut job = egui::text::LayoutJob::simple_format(text.to_owned(), fmt);
            job.wrap.max_width = width;
            painter.layout_job(job).size().y
        };

        let connected = !self.settings.linked_code.trim().is_empty();

        // ===== TELEGRAM =====
        widgets::field_label(painter, Pos2::new(page_x + 2.0, y), "TELEGRAM", alpha);
        y += field_label_height(painter, "TELEGRAM") + 8.0;

        // Замеры содержимого карточки.
        let test_label = if self.busy == Busy::Test {
            "Проверяю…"
        } else {
            "Проверить уведомление"
        };
        let test_size = widgets::button_size(painter, test_label, widgets::ButtonStyle::Secondary);
        let conn_row_h = test_size.y.max(20.0);
        let code_label_h = field_label_height(painter, "Номер подключения");
        let code_h = 33.0f32; // InputTextBox: padding 12,8 + моноширинный 13
        let btn_label = if connected { "Отключить" } else { "Подключить" };
        let btn_style = if connected {
            widgets::ButtonStyle::Secondary
        } else {
            widgets::ButtonStyle::Accent
        };
        let btn_size = widgets::button_size(painter, btn_label, btn_style);
        let code_row_h = code_h.max(btn_size.y);
        let bot_hint_text = "Чтобы получить номер, откройте @mmchecking_bot в Telegram и отправьте ему любое сообщение — бот пришлёт ваш уникальный номер подключения.";
        let bot_hint_h = measure_hint(bot_hint_text, cw);
        let result_h = measure_hint(&self.result_text, cw);

        let card1_h = 28.0 + conn_row_h + 29.0 + code_label_h + 6.0 + code_row_h + 12.0
            + bot_hint_h + 8.0 + result_h;
        let card1 = Rect::from_min_size(Pos2::new(page_x, y), Vec2::new(page_w, card1_h));
        widgets::card(painter, card1, alpha);

        let mut cy = card1.top() + 14.0;

        // Статус подключения: точка + подпись слева, «Проверить уведомление» справа.
        let dot_color = if connected { theme::SUCCESS } else { theme::IDLE };
        painter.add(Shape::circle_filled(
            Pos2::new(cx + 4.0, cy + conn_row_h / 2.0),
            4.0,
            theme::fade(dot_color, alpha),
        ));
        let conn_text = if connected {
            "Подключено".to_owned()
        } else {
            self.conn_override.clone().unwrap_or_else(|| "Не подключено".to_owned())
        };
        let conn_max_w = (cw - test_size.x - 12.0 - 16.0).max(40.0);
        ellipsis(
            painter,
            Pos2::new(cx + 16.0, cy + conn_row_h / 2.0),
            conn_max_w,
            &conn_text,
            theme::font_body(13.0),
            theme::fade(theme::TEXT_PRIMARY, alpha),
        );
        let test_enabled = self.busy != Busy::Connect && self.busy != Busy::Test;
        let test_btn = widgets::draw_button(
            ui,
            painter,
            Rect::from_min_size(
                Pos2::new(card1.right() - 18.0 - test_size.x, cy),
                test_size,
            ),
            test_label,
            widgets::ButtonStyle::Secondary,
            alpha,
            test_enabled,
            Id::unique("settings_test_btn"),
        );
        if test_btn.clicked && test_enabled {
            self.on_test_clicked(ctx);
        }

        cy += conn_row_h + 14.0;
        widgets::separator(painter, cx, cx + cw, cy, alpha);
        cy += 15.0;

        // Номер подключения: поле кода + «Подключить»/«Отключить».
        widgets::field_label(painter, Pos2::new(cx, cy), "Номер подключения", alpha);
        cy += code_label_h + 6.0;

        let code_hovered = self.code_hovered;
        let code_focused = self.code_focused;
        let code_rect = Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(180.0, code_h));
        let (h, f) = widgets::code_box(
            ui,
            code_rect,
            &mut self.code_input,
            alpha,
            !connected,
            code_hovered,
            code_focused,
            Id::unique("settings_code_box"),
        );
        self.code_hovered = h;
        self.code_focused = f;

        let btn_rect = Rect::from_min_size(
            Pos2::new(
                card1.right() - 18.0 - btn_size.x,
                cy + (code_row_h - btn_size.y) / 2.0,
            ),
            btn_size,
        );
        let btn_enabled = self.busy != Busy::Connect;
        let conn_btn = widgets::draw_button(
            ui,
            painter,
            btn_rect,
            btn_label,
            btn_style,
            alpha,
            btn_enabled,
            Id::unique("settings_connect_btn"),
        );
        if conn_btn.clicked && btn_enabled {
            if connected {
                self.on_disconnect_clicked(ctx);
            } else {
                self.on_connect_clicked(ctx);
            }
        }

        cy += code_row_h + 12.0;

        // Подсказка про бота со ссылкой @mmchecking_bot.
        let (_, bot_link) = widgets::linked_hint(
            ui,
            painter,
            Pos2::new(cx, cy),
            cw,
            &[
                widgets::Run {
                    text: "Чтобы получить номер, откройте ",
                    link: false,
                },
                widgets::Run {
                    text: "@mmchecking_bot",
                    link: true,
                },
                widgets::Run {
                    text: " в Telegram и отправьте ему любое сообщение — бот пришлёт ваш уникальный номер подключения.",
                    link: false,
                },
            ],
            alpha,
            Id::unique("settings_bot_link"),
        );
        if bot_link == Some(0) {
            self.open_bot();
        }

        cy += bot_hint_h + 8.0;

        // Результат последней операции (цвет — как в WPF SetResult).
        if !self.result_text.is_empty() {
            hint_colored(
                painter,
                Pos2::new(cx, cy),
                cw,
                &self.result_text,
                self.result_color,
                alpha,
            );
        }

        y = card1.bottom() + 18.0;
        // ===== ПОВЕДЕНИЕ =====
        widgets::field_label(painter, Pos2::new(page_x + 2.0, y), "ПОВЕДЕНИЕ", alpha);
        y += field_label_height(painter, "ПОВЕДЕНИЕ") + 8.0;

        let hint1 = "Работает вместе с автозапуском: программа тихо стартует в трее, окно откроется двойным кликом по значку.";
        let hint2 = "Полезно, если вы обычно сидите в игре во время поиска матча — мигание на панели задач и так заметно.";
        let hint1_h = measure_hint(hint1, cw - 2.0);
        let hint2_h = measure_hint(hint2, cw - 2.0);
        let card2_h = 28.0 + 24.0 + 10.0 + 24.0 + 6.0 + hint1_h + 29.0 + 20.0 + 8.0 + 20.0
            + 29.0 + 24.0 + 6.0 + hint2_h;
        let card2 = Rect::from_min_size(Pos2::new(page_x, y), Vec2::new(page_w, card2_h));
        widgets::card(painter, card2, alpha);

        let mut cy = card2.top() + 14.0;

        // Автозапуск при входе в Windows.
        if widgets::draw_toggle_row(
            ui,
            painter,
            Pos2::new(cx, cy),
            cw,
            "Автозапуск при входе в Windows",
            &mut self.toggles[0],
            alpha,
            now,
            Id::unique("set_autostart"),
        ) {
            self.settings.autostart_enabled = self.toggles[0].value;
            autostart::apply(&self.settings);
            settings::save(&self.settings);
        }
        cy += 24.0 + 10.0;

        // Запускать в фон — без окна, сразу в трей.
        if widgets::draw_toggle_row(
            ui,
            painter,
            Pos2::new(cx, cy),
            cw,
            "Запускать в фон — без окна, сразу в трей",
            &mut self.toggles[1],
            alpha,
            now,
            Id::unique("set_background"),
        ) {
            self.settings.start_in_background = self.toggles[1].value;
            settings::save(&self.settings);
        }
        cy += 24.0 + 6.0;
        widgets::hint_text(painter, Pos2::new(cx + 2.0, cy), cw - 2.0, hint1, alpha);
        cy += hint1_h + 14.0;

        widgets::separator(painter, cx, cx + cw, cy, alpha);
        cy += 15.0;

        // Поведение кнопки закрытия: трей либо полный выход.
        if widgets::draw_radio_row(
            ui,
            painter,
            Pos2::new(cx, cy),
            cw,
            "Программа остаётся в трее",
            self.settings.minimize_to_tray,
            alpha,
            Id::unique("set_radio_tray"),
        ) {
            self.settings.minimize_to_tray = true;
            settings::save(&self.settings);
        }
        cy += 20.0 + 8.0;
        if widgets::draw_radio_row(
            ui,
            painter,
            Pos2::new(cx, cy),
            cw,
            "Программа закрывается полностью",
            !self.settings.minimize_to_tray,
            alpha,
            Id::unique("set_radio_exit"),
        ) {
            self.settings.minimize_to_tray = false;
            settings::save(&self.settings);
        }
        cy += 20.0 + 14.0;

        widgets::separator(painter, cx, cx + cw, cy, alpha);
        cy += 15.0;

        // Автопауза уведомлений, пока окно игры в фокусе.
        if widgets::draw_toggle_row(
            ui,
            painter,
            Pos2::new(cx, cy),
            cw,
            "Не отправлять уведомление, если окно игры в фокусе",
            &mut self.toggles[2],
            alpha,
            now,
            Id::unique("set_autopause"),
        ) {
            self.settings.auto_pause_during_game = self.toggles[2].value;
            settings::save(&self.settings);
            self.monitor.set_auto_pause(self.settings.auto_pause_during_game);
        }
        cy += 24.0 + 6.0;
        widgets::hint_text(painter, Pos2::new(cx + 2.0, cy), cw - 2.0, hint2, alpha);

        y = card2.bottom() + 18.0;

        // ===== ОБНОВЛЕНИЯ =====
        widgets::field_label(painter, Pos2::new(page_x + 2.0, y), "ОБНОВЛЕНИЯ", alpha);
        y += field_label_height(painter, "ОБНОВЛЕНИЯ") + 8.0;

        let check_size =
            widgets::button_size(painter, "Проверить обновления", widgets::ButtonStyle::Secondary);
        let gh_size = widgets::button_size(painter, "GitHub", widgets::ButtonStyle::Secondary);
        let buttons_w = check_size.x + 8.0 + gh_size.x;
        let status_text: Option<(String, Color32)> = self.update_status.clone();
        let status_w = (cw - buttons_w - 12.0).max(80.0);
        let status_h = status_text
            .as_ref()
            .map(|(t, _)| measure_hint(t, status_w))
            .unwrap_or(0.0);
        let upd_row_h = check_size.y.max(status_h).max(gh_size.y);
        let card3 = Rect::from_min_size(Pos2::new(page_x, y), Vec2::new(page_w, 28.0 + upd_row_h));
        widgets::card(painter, card3, alpha);

        let cy = card3.top() + 14.0;
        let check_enabled = self.busy != Busy::CheckUpdates;
        let check_y = cy + (upd_row_h - check_size.y) / 2.0;
        let check_btn = widgets::draw_button(
            ui,
            painter,
            Rect::from_min_size(Pos2::new(cx, check_y), check_size),
            "Проверить обновления",
            widgets::ButtonStyle::Secondary,
            alpha,
            check_enabled,
            Id::unique("settings_check_updates"),
        );
        if check_btn.clicked && check_enabled {
            self.busy = Busy::CheckUpdates;
            self.spawn_update_check(ctx, false);
        }
        let gh_btn = widgets::draw_button(
            ui,
            painter,
            Rect::from_min_size(
                Pos2::new(cx + check_size.x + 8.0, check_y),
                gh_size,
            ),
            "GitHub",
            widgets::ButtonStyle::Secondary,
            alpha,
            true,
            Id::unique("settings_github"),
        );
        if gh_btn.clicked {
            self.open_github();
        }
        if let Some((text, color)) = status_text {
            let ty = cy + (upd_row_h - status_h) / 2.0;
            hint_colored(
                painter,
                Pos2::new(cx + buttons_w + 12.0, ty),
                status_w,
                &text,
                color,
                alpha,
            );
        }

        y = card3.bottom() + 18.0;

        // ===== ДАННЫЕ =====
        widgets::field_label(painter, Pos2::new(page_x + 2.0, y), "ДАННЫЕ", alpha);
        y += field_label_height(painter, "ДАННЫЕ") + 8.0;

        let data_btn_label = "Открыть папку данных";
        let data_btn_size =
            widgets::button_size(painter, data_btn_label, widgets::ButtonStyle::Secondary);
        let data_hint = "settings.json, games.json, история событий и debug.log в %APPDATA%\\MMChecker.";
        let data_hint_h = measure_hint(data_hint, cw - data_btn_size.x - 12.0);
        let data_row_h = data_btn_size.y.max(data_hint_h);
        let card4 = Rect::from_min_size(Pos2::new(page_x, y), Vec2::new(page_w, 28.0 + data_row_h));
        widgets::card(painter, card4, alpha);

        let cy = card4.top() + 14.0;
        let data_btn = widgets::draw_button(
            ui,
            painter,
            Rect::from_min_size(
                Pos2::new(cx, cy + (data_row_h - data_btn_size.y) / 2.0),
                data_btn_size,
            ),
            data_btn_label,
            widgets::ButtonStyle::Secondary,
            alpha,
            true,
            Id::unique("settings_data_folder"),
        );
        if data_btn.clicked {
            self.open_data_folder();
        }
        widgets::hint_text(
            painter,
            Pos2::new(
                cx + data_btn_size.x + 12.0,
                cy + (data_row_h - data_hint_h) / 2.0,
            ),
            cw - data_btn_size.x - 12.0,
            data_hint,
            alpha,
        );

        // Итоговая высота окна: низ контента + нижнее поле 18 + поле рамки.
        card4.bottom() + 18.0 + theme::WIN_MARGIN
    }
}

/// Подсказка произвольного цвета — ResultLabel и UpdateStatusText в WPF
/// меняют Foreground; размер и leading как у HintText (11.5 / 17).
fn hint_colored(
    painter: &egui::Painter,
    pos: Pos2,
    max_w: f32,
    text: &str,
    color: Color32,
    alpha: f32,
) -> f32 {
    let mut fmt = egui::TextFormat::simple(theme::font_body(11.5), theme::fade(color, alpha));
    fmt.line_height = Some(17.0);
    let mut job = egui::text::LayoutJob::simple_format(text.to_owned(), fmt);
    job.wrap.max_width = max_w;
    let galley = painter.layout_job(job);
    let h = galley.size().y;
    painter.galley(pos, galley, theme::fade(color, alpha));
    h
}
impl App {
    // ---------- Страница истории событий ----------

    /// Рисует историю событий (порт отдельного окна 780×480): таблица
    /// «Время / Игра / Результат» со скроллом и зеброй. Возвращает фиксированную
    /// высоту страницы.
    fn draw_history_page(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        painter: &egui::Painter,
        content: Rect,
        alpha: f32,
        _now: Instant,
    ) -> f32 {
        let frame = content;

        // ----- Шапка: заголовок + крестик (Grid Margin 20,14,20,18) -----
        let tb_y = frame.top() + 14.0;
        let tb_h = 32.0;
        let close_size = widgets::icon_button_size(painter, widgets::IconButtonContent::Close);
        let close_rect = Rect::from_min_size(
            Pos2::new(frame.right() - 20.0 - close_size.x, tb_y),
            close_size,
        );
        let drag_rect = Rect::from_two_pos(
            Pos2::new(frame.left() + 20.0, tb_y),
            Pos2::new(close_rect.left(), tb_y + tb_h),
        );
        let drag_resp = ui.interact(drag_rect, Id::unique("tb_drag_history"), Sense::click_and_drag());
        if drag_resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        painter.text(
            Pos2::new(frame.left() + 20.0, tb_y + tb_h / 2.0),
            Align2::LEFT_CENTER,
            "История событий",
            theme::font_bold(16.0),
            theme::fade(theme::TEXT_PRIMARY, alpha),
        );
        let close = widgets::draw_icon_button(
            ui,
            painter,
            close_rect,
            widgets::IconButtonContent::Close,
            alpha,
            Id::unique("history_close"),
        );
        if close.clicked {
            self.close_history();
        }

        // ----- Таблица -----
        let tx = frame.left() + 20.0;
        let tw = frame.width() - 40.0;
        let col_w = [160.0f32, 180.0, 340.0];
        let cols_total: f32 = col_w.iter().sum();
        let head_y = tb_y + tb_h + 12.0; // Grid Margin 0,12,0,0
        let view_top = head_y + HISTORY_HEAD_H;
        let view_bottom = frame.bottom() - 18.0;
        let view_h = (view_bottom - view_top).max(1.0);

        let entries = self.events.entries();
        let rows_h = entries.len() as f32 * HISTORY_ROW_H;
        let max_scroll = (rows_h - view_h).max(0.0);
        self.history_scroll = self.history_scroll.clamp(0.0, max_scroll);
        let scroll = self.history_scroll;

        // Заголовки колонок (11, secondary, padding 8,5) + hairline-каёмка.
        let head_font = theme::font_body(11.0);
        let mut col_x = tx;
        for (name, w) in [("Время", col_w[0]), ("Игра", col_w[1]), ("Результат", col_w[2])] {
            painter.text(
                Pos2::new(col_x + 8.0, head_y + HISTORY_HEAD_H / 2.0),
                Align2::LEFT_CENTER,
                name,
                head_font.clone(),
                theme::fade(theme::TEXT_SECONDARY, alpha),
            );
            col_x += w;
        }
        widgets::separator(painter, tx, tx + cols_total, head_y + HISTORY_HEAD_H, alpha);

        // Строки (клип по области таблицы): зебра у чётных, время — моноширинным.
        let view_rect = Rect::from_min_size(Pos2::new(tx, view_top), Vec2::new(tw, view_h));
        {
            let mut p = painter.clone();
            p.set_clip_rect(view_rect);
            let first = (scroll / HISTORY_ROW_H).floor().max(0.0) as usize;
            let last = (((scroll + view_h) / HISTORY_ROW_H).ceil() as usize).min(entries.len());
            let row_font = theme::font_body(12.0);
            let time_font = theme::font_mono(12.0);
            for idx in first..last {
                let e = &entries[idx];
                let row_y = view_top + idx as f32 * HISTORY_ROW_H - scroll;
                if idx % 2 == 1 {
                    p.add(Shape::rect_filled(
                        Rect::from_min_size(Pos2::new(tx, row_y), Vec2::new(tw, HISTORY_ROW_H)),
                        CornerRadius::same(0),
                        theme::fade(theme::ROW_ZEBRA, alpha),
                    ));
                }
                let mid_y = row_y + HISTORY_ROW_H / 2.0;
                let time = e.time.format("%d.%m.%Y %H:%M:%S").to_string();
                p.text(
                    Pos2::new(tx + 8.0, mid_y),
                    Align2::LEFT_CENTER,
                    &time,
                    time_font.clone(),
                    theme::fade(theme::TEXT_SECONDARY, alpha),
                );
                ellipsis(
                    &p,
                    Pos2::new(tx + col_w[0] + 8.0, mid_y),
                    col_w[1] - 16.0,
                    &e.game,
                    row_font.clone(),
                    theme::fade(theme::TEXT_PRIMARY, alpha),
                );
                ellipsis(
                    &p,
                    Pos2::new(tx + col_w[0] + col_w[1] + 8.0, mid_y),
                    col_w[2] - 16.0,
                    &e.result,
                    row_font.clone(),
                    theme::fade(theme::TEXT_SECONDARY, alpha),
                );
            }
        }

        // Пустая история.
        if entries.is_empty() {
            painter.text(
                view_rect.center(),
                Align2::CENTER_CENTER,
                "Действий нет",
                theme::font_body(13.0),
                theme::fade(theme::TEXT_SECONDARY, alpha),
            );
        }

        // ----- Скроллбар (10 px, ползунок 6 px CR5, #34/#4D/#66) -----
        if max_scroll > 0.0 {
            let sb_x = tx + tw - 10.0;
            let track = Rect::from_min_size(Pos2::new(sb_x, view_top), Vec2::new(10.0, view_h));
            let thumb_h =
                (view_h * view_h / (view_h + max_scroll)).clamp(24.0, view_h);
            let thumb_y = view_top + (view_h - thumb_h) * (scroll / max_scroll);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(sb_x + 2.0, thumb_y),
                Vec2::new(6.0, thumb_h),
            );

            // Интеракция: ползунок (drag) и трек (клик = страница вверх/вниз).
            let track_resp =
                ui.interact(track, Id::unique("hist_track"), Sense::click());
            let thumb_resp =
                ui.interact(thumb_rect, Id::unique("hist_thumb"), Sense::drag());
            if thumb_resp.drag_started() {
                if let Some(ptr) = thumb_resp.interact_pointer_pos() {
                    self.history_thumb_drag = Some((ptr.y, scroll));
                }
            }
            if thumb_resp.drag_stopped() {
                self.history_thumb_drag = None;
            }
            if let Some((grab_y, grab_scroll)) = self.history_thumb_drag {
                if let Some(ptr) = ctx.input(|i| i.pointer.latest_pos()) {
                    let scale = max_scroll / (view_h - thumb_h).max(1.0);
                    self.history_scroll = grab_scroll + (ptr.y - grab_y) * scale;
                }
            }
            if track_resp.clicked() && self.history_thumb_drag.is_none() {
                if let Some(ptr) = track_resp.interact_pointer_pos() {
                    let dir = if ptr.y < thumb_rect.center().y { -1.0 } else { 1.0 };
                    self.history_scroll += dir * view_h;
                }
            }

            let dragging = self.history_thumb_drag.is_some();
            let hovered = thumb_resp.hovered() && !thumb_resp.is_pointer_button_down_on();
            let thumb_color = if dragging {
                Color32::from_rgba_premultiplied(255, 255, 255, 102) // #66FFFFFF
            } else if hovered {
                theme::SCROLL_THUMB_HOVER
            } else {
                theme::SCROLL_THUMB
            };
            painter.add(Shape::rect_filled(
                thumb_rect,
                CornerRadius::same(5),
                theme::fade(thumb_color, alpha),
            ));
        } else {
            self.history_thumb_drag = None;
        }

        HISTORY_SIZE.y
    }
    // ---------- Оверлей обновления ----------

    /// Панель «Доступно обновление» поверх текущей страницы: модалка-блокер
    /// (порт UpdatePromptWindow, 420 × по содержимому, Margin 22,20).
    fn draw_update_overlay(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        painter: &egui::Painter,
        local: Rect,
        alpha: f32,
    ) {
        // Блокер: гасит клики по странице под панелью (later-added wins в egui,
        // поэтому кнопки панели ниже получают ввод первыми).
        ui.interact(local, Id::unique("overlay_blocker"), Sense::click());

        let Some(info) = self.update_prompt.clone() else {
            return;
        };
        let (maj, min, patch) = update::current_version();
        let version_text = format!(
            "Вышла версия {} (сейчас установлена {}.{}.{}). Установить обновление? Приложение закроется, обновится и откроется заново.",
            info.tag.trim_start_matches(['v', 'V']),
            maj,
            min,
            patch,
        );

        // Замеры: высота по содержимому (SizeToContent в WPF).
        let panel_w = 420.0;
        let content_w = panel_w - 44.0;
        let title_h = painter
            .layout_no_wrap(
                "Доступно обновление".to_owned(),
                theme::font_bold(16.0),
                Color32::WHITE,
            )
            .size()
            .y;
        let fmt = egui::TextFormat::simple(theme::font_body(13.0), Color32::WHITE);
        let mut job = egui::text::LayoutJob::simple_format(version_text.clone(), fmt);
        job.wrap.max_width = content_w;
        let version_h = painter.layout_job(job).size().y;
        let yes_size = widgets::button_size(painter, "Да", widgets::ButtonStyle::Accent);
        let no_size = widgets::button_size(painter, "Нет", widgets::ButtonStyle::Secondary);
        let never_size =
            widgets::button_size(painter, "Больше не предлагать", widgets::ButtonStyle::Secondary);
        let btn_row_h = yes_size.y.max(no_size.y).max(never_size.y);

        let panel_h = 20.0 + title_h + 8.0 + version_h + 20.0 + btn_row_h + 20.0;
        let panel = Rect::from_center_size(
            local.center(),
            Vec2::new(panel_w, panel_h),
        );
        theme::draw_panel_frame(painter, panel, alpha);

        let cx = panel.left() + 22.0;
        let mut cy = panel.top() + 20.0;
        painter.text(
            Pos2::new(cx, cy),
            Align2::LEFT_TOP,
            "Доступно обновление",
            theme::font_bold(16.0),
            theme::fade(theme::TEXT_PRIMARY, alpha),
        );
        cy += title_h + 8.0;
        let fmt2 =
            egui::TextFormat::simple(theme::font_body(13.0), theme::fade(theme::TEXT_SECONDARY, alpha));
        let mut job2 = egui::text::LayoutJob::simple_format(version_text, fmt2);
        job2.wrap.max_width = content_w;
        let galley = painter.layout_job(job2);
        painter.galley(Pos2::new(cx, cy), galley, theme::fade(theme::TEXT_SECONDARY, alpha));

        // Кнопки: Да (акцент) / Нет / Больше не предлагать (Margin 8,0,0,0).
        let by = panel.bottom() - 20.0 - btn_row_h;
        let yes = widgets::draw_button(
            ui,
            painter,
            Rect::from_min_size(Pos2::new(cx, by), Vec2::new(yes_size.x, btn_row_h)),
            "Да",
            widgets::ButtonStyle::Accent,
            alpha,
            true,
            Id::unique("overlay_yes"),
        );
        if yes.clicked {
            self.on_prompt_install(ctx);
        }
        let no_x = cx + yes_size.x + 8.0;
        let no = widgets::draw_button(
            ui,
            painter,
            Rect::from_min_size(Pos2::new(no_x, by), Vec2::new(no_size.x, btn_row_h)),
            "Нет",
            widgets::ButtonStyle::Secondary,
            alpha,
            true,
            Id::unique("overlay_no"),
        );
        if no.clicked {
            self.on_prompt_skip();
        }
        let never_x = no_x + no_size.x + 8.0;
        let never = widgets::draw_button(
            ui,
            painter,
            Rect::from_min_size(
                Pos2::new(never_x, by),
                Vec2::new(never_size.x, btn_row_h),
            ),
            "Больше не предлагать",
            widgets::ButtonStyle::Secondary,
            alpha,
            true,
            Id::unique("overlay_never"),
        );
        if never.clicked {
            self.on_prompt_never();
        }
    }
}
