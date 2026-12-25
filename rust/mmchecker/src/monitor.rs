//! Монитор игр: WMI-события запуска/остановки процессов + shell-хук (HSHELL_FLASH)
//! для сигнала о матче + контрольный опрос процессов через Toolhelp32.
//! Порт GameMonitor.cs.
//!
//! Всё состояние конечного автомата живёт в потоке монитора; наружу уходят
//! события (mpsc) и команды (mpsc). Потоки WMI не Send — каждый создаёт
//! собственное WMIConnection внутри своего потока.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::{AppHandle, Emitter};

use crate::games::GameEntry;
use crate::native;

const FAST_POLL: Duration = Duration::from_secs(5);
const SLOW_POLL: Duration = Duration::from_secs(20);
/// Если свежих WMI-событий по играм не было дольше этого окна — считаем
/// подписку неподтверждённой и ускоряем контрольный опрос.
const WMI_FRESH_WINDOW: Duration = Duration::from_secs(5 * 60);
/// Дедупликация уведомлений о матче: игра может мигать иконкой несколько раз подряд.
const MATCH_DEBOUNCE: Duration = Duration::from_secs(60);
/// Окно игры создаётся не мгновенно после старта процесса — через ~300 мс
/// делаем ещё одну проверку, чтобы поймать окно без ожидания следующего опроса.
const SETTLE: Duration = Duration::from_millis(300);

/// События монитора → UI.
#[derive(Clone, Debug)]
pub enum MonitorEvent {
    /// Игра запущена и отслеживается (имя игры).
    GameStarted(String),
    /// Игра закрылась.
    GameStopped,
    /// Найден матч (имя игры).
    MatchFound(String),
}

/// Команды → поток монитора.
enum MonitorCmd {
    /// Пришло WMI-событие о процессе игры (любом из двух классов).
    WmiEvent,
    /// HSHELL_FLASH от окна `hwnd`.
    Flash(isize),
    /// Обновить флаг автопаузы (из настроек).
    SetAutoPause(bool),
    /// Включить/выключить отслеживание (кнопка статуса). Выключенное
    /// отслеживание отвязывает игру, но подписки остаются живы.
    SetEnabled(bool),
    /// Немедленный tick (например, после включения отслеживания).
    Tick,
    Stop,
}

/// Событие WMI (Win32_ProcessStartTrace / Win32_ProcessStopTrace).
/// Имена полей — как в WMI (PascalCase); serde сопоставляет их напрямую.
#[derive(Deserialize)]
#[allow(non_snake_case, dead_code)]
struct ProcessTrace {
    ProcessName: String,
}

pub struct Monitor {
    cmd_tx: Sender<MonitorCmd>,
    pub event_rx: Option<Receiver<MonitorEvent>>,
}

impl Monitor {
    /// Запускает поток монитора, два потока WMI и shell-хук.
    /// `app` клонируется: каждое событие шлётся во фронт emit'ом ("monitor") —
    /// замена egui request_repaint; состояние при этом живёт только в потоке
    /// монитора, наружу уходят и mpsc-события (дренаж в state.rs).
    /// `message_hwnd` — message-only окно главного потока (трей + shell-хук).
    /// `tracking_enabled` — начальное состояние отслеживания (кнопка статуса):
    /// выключенное состояние не привязывает игру, но подписки живы.
    pub fn spawn(
        games: Vec<GameEntry>,
        app: AppHandle,
        message_hwnd: isize,
        tracking_enabled: bool,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<MonitorCmd>();
        let (event_tx, event_rx) = mpsc::channel::<MonitorEvent>();

        // Имена процессов в двух формах: без расширения (для опроса Toolhelp32)
        // и с .exe (именно такой ProcessName приходит в WMI-событиях и
        // используется WQL-фильтром).
        let mut names: HashSet<String> = HashSet::new();
        for game in &games {
            let process = game.process.trim();
            if process.is_empty() {
                continue;
            }
            let base = strip_exe(process);
            names.insert(base.clone());
            names.insert(format!("{}.exe", base));
        }

        // WQL-фильтр по именам: приложение просыпается только на процессы игр.
        // В самом цикле `names` не нужны (опрос сверяется со games через
        // Toolhelp32) — живут только здесь, в фильтре подписки.
        let filter = build_wql_filter(&names);

        let ctx = MonitorCtx {
            cmd_rx,
            cmd_tx: cmd_tx.clone(),
            event_tx,
            app,
            games,
            message_hwnd,
            tracking_enabled,
        };
        std::thread::spawn(move || monitor_loop(ctx));

        // Поток-подписчик на запуск процессов.
        spawn_wmi_thread("start", &filter, cmd_tx.clone());
        // Поток-подписчик на остановку процессов.
        spawn_wmi_thread("stop", &filter, cmd_tx.clone());

        Self { cmd_tx, event_rx: Some(event_rx) }
    }

    pub fn set_auto_pause(&self, enabled: bool) {
        let _ = self.cmd_tx.send(MonitorCmd::SetAutoPause(enabled));
    }

    /// Включить/выключить отслеживание: выключенное состояние отвязывает игру.
    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.cmd_tx.send(MonitorCmd::SetEnabled(enabled));
    }

    pub fn stop(&self) {
        let _ = self.cmd_tx.send(MonitorCmd::Stop);
    }
}

/// Подписка на Win32_ProcessStartTrace / Win32_ProcessStopTrace в своём потоке.
/// Итератор блокируется до следующего события; каждое событие будит луп монитора.
fn spawn_wmi_thread(kind: &'static str, filter: &str, cmd_tx: Sender<MonitorCmd>) {
    let filter = filter.to_owned();
    std::thread::spawn(move || {
        let class = if kind == "start" {
            "Win32_ProcessStartTrace"
        } else {
            "Win32_ProcessStopTrace"
        };
        let query = if filter.is_empty() {
            format!("SELECT * FROM {}", class)
        } else {
            format!("SELECT * FROM {} WHERE {}", class, filter)
        };
        let wmi_tx = cmd_tx.clone();

        loop {
            // WMIConnection не Send/Sync — создаём внутри потока.
            let conn = match wmi::WMIConnection::new() {
                Ok(c) => c,
                Err(e) => {
                    crate::debuglog::write(&format!(
                        "Monitor: WMI-подписка {} не подписалась: {}",
                        kind, e
                    ));
                    // Подписка не удалась — контрольный опрос всё прикроет,
                    // но попробуем ещё раз через минуту.
                    std::thread::sleep(Duration::from_secs(60));
                    continue;
                }
            };
            match conn.raw_notification::<ProcessTrace>(&query) {
                Ok(iter) => {
                    for event in iter {
                        match event {
                            Ok(_trace) => {
                                let _ = wmi_tx.send(MonitorCmd::WmiEvent);
                            }
                            Err(e) => {
                                crate::debuglog::write(&format!(
                                    "Monitor: ошибка WMI-события {}: {}",
                                    kind, e
                                ));
                                break; // переподписка
                            }
                        }
                    }
                }
                Err(e) => {
                    crate::debuglog::write(&format!(
                        "Monitor: WMI-итератор {} не завёлся: {}",
                        kind, e
                    ));
                    break;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// Собирает условие WQL: ProcessName='a' OR ProcessName='b'.
/// Одиночные кавычки экранируются удвоением ('') — стандарт WQL/WMIC.
fn build_wql_filter(names: &HashSet<String>) -> String {
    let mut parts: Vec<String> = names
        .iter()
        .filter(|n| !n.trim().is_empty())
        .map(|n| format!("ProcessName='{}'", n.replace('\'', "''")))
        .collect();
    parts.sort();
    if parts.is_empty() {
        String::new()
    } else {
        parts.join(" OR ")
    }
}

fn strip_exe(process: &str) -> String {
    let t = process.trim();
    if t.len() >= 4 && t[t.len() - 4..].eq_ignore_ascii_case(".exe") {
        t[..t.len() - 4].to_owned()
    } else {
        t.to_owned()
    }
}

/// Состояние конечного автомата (живёт только в потоке монитора).
struct MonitorState {
    game_pid: u32,
    game_hwnd: isize,
    current_game: String,
    last_match_at: Option<Instant>,
    hook_registered: bool,
    last_wmi_event_at: Option<Instant>,
    auto_pause: bool,
    /// Отслеживание включено (кнопка статуса). Выключено — tick отвязывает игру.
    enabled: bool,
    /// Момент, до которого нужно перепроверить окно игры (settle после WMI-события).
    settle_until: Option<Instant>,
    message_hwnd: isize,
}

/// Всё, что нужно потоку монитора: каналы команд/событий, хендл приложения,
/// список игр и message-only окно. Собирается в Monitor::spawn и уходит в
/// поток одним владением; monitor_loop и его хелперы работают по &ctx.
struct MonitorCtx {
    cmd_rx: Receiver<MonitorCmd>,
    cmd_tx: Sender<MonitorCmd>,
    event_tx: Sender<MonitorEvent>,
    app: AppHandle,
    games: Vec<GameEntry>,
    message_hwnd: isize,
    tracking_enabled: bool,
}

fn monitor_loop(ctx: MonitorCtx) {
    let mut state = MonitorState {
        game_pid: 0,
        game_hwnd: 0,
        current_game: String::new(),
        last_match_at: None,
        hook_registered: false,
        last_wmi_event_at: None,
        auto_pause: false,
        enabled: ctx.tracking_enabled,
        settle_until: None,
        message_hwnd: ctx.message_hwnd,
    };

    let mut interval = FAST_POLL;

    // Shell-хук и трей-колбэки рассылает winit-луп главного потока: обработчик
    // flash шлёт команду в поток монитора, где живёт состояние.
    crate::native::set_flash_handler({
        let cmd_tx = ctx.cmd_tx.clone();
        move |hwnd: isize| {
            let _ = cmd_tx.send(MonitorCmd::Flash(hwnd));
        }
    });

    // Сразу проверить, не запущена ли игра уже сейчас.
    tick(&mut state, &ctx);

    loop {
        // До settle-проверки просыпаемся раньше обычного интервала.
        let wait = match state.settle_until {
            Some(until) => {
                let left = until.saturating_duration_since(Instant::now());
                Some(interval.min(left.max(Duration::from_millis(1))))
            }
            None => Some(interval),
        };

        let cmd = match wait {
            Some(d) => ctx.cmd_rx.recv_timeout(d),
            None => Ok(MonitorCmd::Tick),
        };

        match cmd {
            Ok(MonitorCmd::WmiEvent) => {
                state.last_wmi_event_at = Some(Instant::now());
                interval = SLOW_POLL; // подписка жива — замедляем контрольный опрос.
                state.settle_until = Some(Instant::now() + SETTLE);
                crate::debuglog::write("WMI: событие процесса игры");
                tick(&mut state, &ctx);
            }
            Ok(MonitorCmd::Flash(hwnd)) => on_flash(&mut state, hwnd, &ctx),
            Ok(MonitorCmd::SetAutoPause(enabled)) => state.auto_pause = enabled,
            Ok(MonitorCmd::SetEnabled(enabled)) => {
                state.enabled = enabled;
                // Включение — сразу проверить, не запущена ли игра уже сейчас.
                tick(&mut state, &ctx);
            }
            Ok(MonitorCmd::Tick) => {
                tick(&mut state, &ctx);
            }
            Ok(MonitorCmd::Stop) => break,
            Err(_) => {
                // Таймер контрольного опроса.
                if let Some(last) = state.last_wmi_event_at {
                    if last.elapsed() > WMI_FRESH_WINDOW && interval != FAST_POLL {
                        interval = FAST_POLL;
                    }
                }
                state.settle_until = None;
                tick(&mut state, &ctx);
            }
        }
    }

    detach(&mut state, true, &ctx);
}

/// Ищет любую игру из списка среди процессов; привязывает/отвязывает окно игры.
fn tick(state: &mut MonitorState, ctx: &MonitorCtx) {
    // Отслеживание выключено — игра не привязывается (подписки остаются живы).
    if !state.enabled {
        detach(state, true, ctx);
        return;
    }

    let processes = native::process_list();

    let mut found: Option<(&GameEntry, u32)> = None;
    for game in &ctx.games {
        let base = strip_exe(&game.process);
        // Toolhelp32 отдаёт имена с .exe — сверяем без расширения.
        if processes
            .iter()
            .any(|(pname, _pid)| pname.eq_ignore_ascii_case(&base) || pname.eq_ignore_ascii_case(&format!("{}.exe", base)))
        {
            // PID первого совпавшего процесса.
            if let Some((_, pid)) = processes.iter().find(|(pname, _)| {
                pname.eq_ignore_ascii_case(&base) || pname.eq_ignore_ascii_case(&format!("{}.exe", base))
            }) {
                found = Some((game, *pid));
                break;
            }
        }
    }

    let Some((game, pid)) = found else {
        detach(state, true, ctx);
        return;
    };

    // Текущее окно игры всё ещё валидно — ничего не делаем.
    if state.game_hwnd != 0
        && native::is_window(state.game_hwnd)
        && native::window_pid(state.game_hwnd) == pid
    {
        return;
    }

    // Ищем главное окно игры и привязываем к нему приём shell-сообщений.
    let hwnd = native::find_main_window(pid);
    if hwnd != 0 {
        attach(state, pid, hwnd, &game.name, ctx);
    }
}

fn attach(
    state: &mut MonitorState,
    pid: u32,
    hwnd: isize,
    game_name: &str,
    ctx: &MonitorCtx,
) {
    let was_attached = state.game_hwnd != 0;
    state.game_pid = pid;
    state.game_hwnd = hwnd;
    state.current_game = game_name.to_owned();

    if !state.hook_registered {
        let registered = native::register_shell_hook(state.message_hwnd);
        state.hook_registered = registered;
        crate::debuglog::write(&format!(
            "Attach: pid={} hwnd={} игра='{}' hook={}",
            pid,
            hwnd,
            game_name,
            if registered { "ok" } else { "ОШИБКА RegisterShellHookWindow" }
        ));
    }

    if !was_attached {
        let _ = ctx
            .event_tx
            .send(MonitorEvent::GameStarted(state.current_game.clone()));
        // Событие во фронт (замена egui request_repaint).
        let _ = ctx.app.emit(
            "monitor",
            serde_json::json!({ "event": "started", "game": state.current_game }),
        );
    }
}

fn detach(state: &mut MonitorState, fire_stopped: bool, ctx: &MonitorCtx) {
    let was_attached = state.game_hwnd != 0;
    state.game_pid = 0;
    state.game_hwnd = 0;
    state.current_game = String::new();

    if state.hook_registered {
        native::deregister_shell_hook(state.message_hwnd);
        state.hook_registered = false;
        crate::debuglog::write("Detach: hook снят");
    }

    if was_attached && fire_stopped {
        let _ = ctx.event_tx.send(MonitorEvent::GameStopped);
        // Событие во фронт (замена egui request_repaint).
        let _ = ctx.app.emit("monitor", serde_json::json!({ "event": "stopped" }));
    }
}

/// HSHELL_FLASH: окно игры мигает — найден матч.
fn on_flash(state: &mut MonitorState, flashing_hwnd: isize, ctx: &MonitorCtx) {
    if state.game_hwnd == 0 {
        return;
    }

    // Событие могло прийти от другого окна — проверяем, что оно принадлежит игре.
    let pid = native::window_pid(flashing_hwnd);
    if pid != state.game_pid {
        return;
    }

    // Автопауза (B6): если окно игры сейчас в фокусе — пользователь уже в игре,
    // уведомление не нужно. Проверка до дедупликации, чтобы не «съедать» интервал.
    if state.auto_pause && native::foreground_window() == flashing_hwnd {
        crate::debuglog::write("B6: окно игры в фокусе — уведомление о матче пропущено");
        return;
    }

    // Игра может мигать иконкой несколько раз подряд (FLASHW_TIMERNOFG) —
    // дедуплицируем уведомления в разумном интервале.
    if let Some(last) = state.last_match_at {
        if last.elapsed() < MATCH_DEBOUNCE {
            return;
        }
    }
    state.last_match_at = Some(Instant::now());

    crate::debuglog::write(&format!(
        "MatchFound: игра='{}' hwnd={}",
        state.current_game, flashing_hwnd
    ));
    let _ = ctx
        .event_tx
        .send(MonitorEvent::MatchFound(state.current_game.clone()));
    // Событие во фронт (замена egui request_repaint).
    let _ = ctx.app.emit(
        "monitor",
        serde_json::json!({ "event": "match", "game": state.current_game }),
    );
}
