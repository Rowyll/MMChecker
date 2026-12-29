//! Win32-слой: message-only окно (трей + shell-хук), перечисление процессов,
//! разбор ICO, рабочая область экрана. Порт NativeMethods.cs + TrayIconFactory.cs.
//!
//! Message-only окно (родитель HWND_MESSAGE) живёт на главном потоке; winit
//! рассылает его сообщения в своём лупе, поэтому колбэки трея и shell-хука
//! выполняются в том же потоке, где крутится egui.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, EnumWindows,
    GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    GetWindowTextLengthW, GetWindowTextW, HWND_MESSAGE, IsWindow, IsWindowVisible,
    LR_DEFAULTCOLOR, MF_SEPARATOR, MF_STRING, RegisterClassExW, RegisterShellHookWindow,
    RegisterWindowMessageW, SetForegroundWindow, SPI_GETWORKAREA, SystemParametersInfoW,
    TrackPopupMenuEx, DeregisterShellHookWindow, WNDCLASSEXW,
};

// ---------- Константы (WinUser.h / shell) ----------

/// Сообщение shell-хука: окно мигает. HSHELL_FLASH = 0x8006.
pub const HSHELL_FLASH: u32 = 0x8006;
/// Собственное сообщение-обратный вызов от значка трея (диапазон WM_APP).
pub const TRAY_CALLBACK_MSG: u32 = 0x8001;
/// «Активируй окно» от второго экземпляра (single instance).
pub const WM_APP_ACTIVATE: u32 = 0x8002;

const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;

const TPM_RETURN_CMD: u32 = 0x0100;
const TPM_RIGHTBUTTON: u32 = 0x0002;

const IDM_OPEN: i32 = 1001;
const IDM_EXIT: i32 = 1002;

// ---------- Обработчики (устанавливает App::new) ----------

type Handler = Box<dyn Fn() + Send + Sync>;
type FlashHandler = Box<dyn Fn(isize) + Send + Sync>;

static TRAY_OPEN: OnceLock<Handler> = OnceLock::new();
static TRAY_EXIT: OnceLock<Handler> = OnceLock::new();
static ACTIVATE: OnceLock<Handler> = OnceLock::new();
static FLASH: OnceLock<FlashHandler> = OnceLock::new();
/// Сигнал пришёл до установки обработчиков (App::new ещё не выполнился).
static PENDING_ACTIVATE: AtomicBool = AtomicBool::new(false);

/// UI-хендлеры ставит App (открыть/выход/активировать окно).
pub fn set_ui_handlers(
    open: impl Fn() + Send + Sync + 'static,
    exit: impl Fn() + Send + Sync + 'static,
    activate: impl Fn() + Send + Sync + 'static,
) {
    let _ = TRAY_OPEN.set(Box::new(open));
    let _ = TRAY_EXIT.set(Box::new(exit));
    let _ = ACTIVATE.set(Box::new(activate));
}

/// Flash-хендлер ставит монитор (HSHELL_FLASH → команда в поток монитора).
pub fn set_flash_handler(flash: impl Fn(isize) + Send + Sync + 'static) {
    let _ = FLASH.set(Box::new(flash));
}

/// Сигнал активации от второго экземпляра: сразу в обработчик,
/// либо в отложенный флаг (App::new проверит его при старте).
pub fn fire_activate() {
    if let Some(h) = ACTIVATE.get() {
        h();
    } else {
        PENDING_ACTIVATE.store(true, Ordering::Relaxed);
    }
}

pub fn take_pending_activate() -> bool {
    PENDING_ACTIVATE.swap(false, Ordering::Relaxed)
}

// ---------- Message-only окно ----------

/// Создаёт message-only окно (родитель HWND_MESSAGE): не участвует в Z-order,
/// Alt-Tab и скриншотах, но получает сообщения трея и shell-хука.
pub fn create_message_window() -> isize {
    unsafe {
        let hinstance = GetModuleHandleW(PCWSTR::null())
            .map(|h| HINSTANCE(h.0))
            .unwrap_or_default();
        let class = w!("MMChecker.MessageWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: Default::default(),
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: Default::default(),
            hIconSm: Default::default(),
            hCursor: Default::default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class,
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            Default::default(),
            class,
            w!("MMChecker"),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance),
            None,
        );
        match hwnd {
            Ok(h) => h.0 as isize,
            Err(_) => 0,
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        TRAY_CALLBACK_MSG => {
            // lParam содержит сообщение мыши от значка в трее.
            match lparam.0 as u32 {
                WM_LBUTTONDBLCLK => {
                    if let Some(h) = TRAY_OPEN.get() {
                        h();
                    }
                }
                WM_RBUTTONUP => show_tray_menu(hwnd),
                _ => {}
            }
        }
        WM_APP_ACTIVATE => {
            if let Some(h) = ACTIVATE.get() {
                h();
            }
        }
        _ => {
            // Shell-хук. Windows 11 (build 26xxx+) доставляет сообщения завёрнутыми:
            // msg = зарегистрированное сообщение "SHELLHOOK" (ID в рантайме),
            // настоящий код HSHELL лежит в wParam. На старых Windows msg сам является
            // кодом HSHELL — поддерживаем оба варианта.
            let shell_id = shell_hook_msg_id();
            let code = if shell_id != 0 && msg == shell_id {
                wparam.0 as u32
            } else {
                msg
            };
            if code == HSHELL_FLASH {
                if let Some(h) = FLASH.get() {
                    h(lparam.0);
                }
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Контекстное меню трея: «Открыть MMChecker» / разделитель / «Выход».
unsafe fn show_tray_menu(hwnd: HWND) {
    let _ = SetForegroundWindow(hwnd);
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN as usize, w!("Открыть MMChecker"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, w!(""));
    let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT as usize, w!("Выход"));

    let mut pt = POINT::default();
    if GetCursorPos(&mut pt).is_ok() {
        // TPM_RETURN_CMD: возвращает ID выбранного пункта вместо просто BOOL.
        let cmd = TrackPopupMenuEx(
            menu,
            TPM_RETURN_CMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            hwnd,
            None,
        )
        .0;
        if cmd as i32 == IDM_OPEN {
            if let Some(h) = TRAY_OPEN.get() {
                h();
            }
        } else if cmd as i32 == IDM_EXIT {
            if let Some(h) = TRAY_EXIT.get() {
                h();
            }
        }
    }
    let _ = DestroyMenu(menu);
}

// ---------- Тонкие обёртки Win32 ----------

static SHELL_HOOK_MSG: AtomicU32 = AtomicU32::new(0);

/// ID зарегистрированного сообщения "SHELLHOOK" — различается между системами,
/// поэтому получается в рантайме (RegisterWindowMessageW), а не хардкодится.
pub fn shell_hook_msg_id() -> u32 {
    let v = SHELL_HOOK_MSG.load(Ordering::Relaxed);
    if v != 0 {
        return v;
    }
    let v = unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) };
    SHELL_HOOK_MSG.store(v, Ordering::Relaxed);
    v
}

pub fn register_shell_hook(hwnd_isize: isize) -> bool {
    unsafe { RegisterShellHookWindow(HWND(hwnd_isize as _)).as_bool() }
}

pub fn deregister_shell_hook(hwnd_isize: isize) {
    unsafe {
        let _ = DeregisterShellHookWindow(HWND(hwnd_isize as _));
    }
}

pub fn is_window(hwnd_isize: isize) -> bool {
    unsafe { IsWindow(Some(HWND(hwnd_isize as _))).as_bool() }
}

/// PID, которому принадлежит окно.
pub fn window_pid(hwnd_isize: isize) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(HWND(hwnd_isize as _), Some(&mut pid));
    }
    pid
}

pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Мигает кнопкой окна в панели задач (иконка мигает в таскбаре). Окно без
/// рамки (decorations:false) — caption не виден, поэтому FlashWindowEx по
/// hwnd окна — единственный способ привлечь внимание к окну. count — число
/// миганий (dwTimeout = 0: скорость по умолчанию).
pub fn flash_window(hwnd: isize, count: u32) {
    use windows::Win32::UI::WindowsAndMessaging::{FlashWindowEx, FLASHWINFO, FLASHW_ALL};

    let info = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        hwnd: HWND(hwnd as _),
        dwFlags: FLASHW_ALL,
        uCount: count,
        dwTimeout: 0,
    };
    unsafe {
        let _ = FlashWindowEx(&info);
    }
}

/// Рабочая область экрана (пиксели): (left, top, right, bottom).
#[allow(dead_code)] // пригодится для позиционирования окна в полном UI
pub fn work_area() -> (f32, f32, f32, f32) {
    let mut rect = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(std::ptr::from_mut(&mut rect).cast::<std::ffi::c_void>()),
            Default::default(),
        );
    }
    (
        rect.left as f32,
        rect.top as f32,
        rect.right as f32,
        rect.bottom as f32,
    )
}

// ---------- Перечисление процессов (Toolhelp32) ----------

/// Все процессы системы: (имя с .exe, PID). Один снапшот на весь список игр —
/// дешевле, чем отдельный поиск на каждую игру (Process.GetProcessesByName).
pub fn process_list() -> Vec<(String, u32)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let mut out = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut entry: PROCESSENTRY32W = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let name = wide_to_string(&entry.szExeFile);
                out.push((name, entry.th32ProcessID));
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    out
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

// ---------- Поиск главного окна процесса ----------

struct EnumCtx {
    pid: u32,
    best: isize,
    best_area: i64,
}

thread_local! {
    static ENUM_CTX: std::cell::RefCell<EnumCtx> = const {
        std::cell::RefCell::new(EnumCtx {
            pid: 0,
            best: 0,
            best_area: 0,
        })
    };
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let pid = lparam.0 as u32;
    ENUM_CTX.with(|cell| {
        let mut ctx = cell.borrow_mut();
        if ctx.pid != pid {
            return BOOL(1);
        }
        if !IsWindow(Some(hwnd)).as_bool() || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return BOOL(1);
        }
        let mut window_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut window_pid));
        if window_pid != pid {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len == 0 {
            return BOOL(1); // служебные окна без заголовка пропускаем
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        GetWindowTextW(hwnd, &mut buf);
        if buf[0] == 0 {
            return BOOL(1);
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            let area = (rect.right - rect.left) as i64 * (rect.bottom - rect.top) as i64;
            if area > ctx.best_area {
                ctx.best_area = area;
                ctx.best = hwnd.0 as isize;
            }
        }
        BOOL(1)
    })
}

/// Ищет видимое окно с заголовком, принадлежащее процессу (самое большое по
/// площади). HSHELL_FLASH приходит только для окон, зарегистрированных в панели
/// задач; у игры обычно одно такое окно, а при нескольких берётся самое крупное.
pub fn find_main_window(pid: u32) -> isize {
    ENUM_CTX.with(|cell| {
        *cell.borrow_mut() = EnumCtx {
            pid,
            best: 0,
            best_area: 0,
        }
    });
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(pid as isize));
    }
    ENUM_CTX.with(|cell| cell.borrow().best)
}

// ---------- ICO: HICON для трея и RGBA для иконки окна ----------

/// Разбирает ICO-контейнер (ICONDIR + записи по 16 байт) и создаёт HICON
/// из выбранного изображения. Для трея — предпочитая 32 px. Порт TrayIconFactory.cs.
pub fn icon_from_ico(bytes: &[u8]) -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::CreateIconFromResourceEx;

    if bytes.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if count == 0 {
        return None;
    }

    let mut best_index = usize::MAX;
    let mut best_width = i32::MAX;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > bytes.len() {
            break;
        }
        let width = if bytes[off] == 0 { 256 } else { bytes[off] as i32 };
        if width >= 16 && width < best_width {
            best_width = width;
            best_index = i;
        }
        if width == 32 {
            // Без перезаписи best на 32-й записи break оставлял выбранную
            // меньшую (16/24 px) — ICO отсортирован по возрастанию.
            best_index = i;
            best_width = width;
            break; // идеальный размер для трея — берём сразу
        }
    }
    if best_index == usize::MAX {
        return None;
    }

    let entry = 6 + best_index * 16;
    let size = i32::from_le_bytes([bytes[entry + 8], bytes[entry + 9], bytes[entry + 10], bytes[entry + 11]]);
    let offset =
        i32::from_le_bytes([bytes[entry + 12], bytes[entry + 13], bytes[entry + 14], bytes[entry + 15]]);
    if size <= 0 || offset < 0 || (offset + size) as usize > bytes.len() {
        return None;
    }
    let height = if bytes[entry + 1] == 0 { 256 } else { bytes[entry + 1] as i32 };

    // Срез изображения записи — это BITMAPINFOHEADER + маски, формат icon resource.
    let slice = &bytes[offset as usize..(offset + size) as usize];
    let hicon = unsafe {
        CreateIconFromResourceEx(slice, true, 0x00030000, best_width, height, LR_DEFAULTCOLOR)
    };
    match hicon {
        Ok(h) if !h.0.is_null() => Some(h.0 as isize),
        _ => None,
    }
}

/// То же изображение в RGBA (для иконки окна/панели задач): выбираем запись
/// с 32-битным изображением, разворачиваем BITMAPINFOHEADER + XOR-маску BGRA.
#[allow(dead_code)] // пригодится для иконки окна/панели задач в полном UI
pub fn icon_rgba_from_ico(bytes: &[u8], prefer_width: i32) -> Option<(Vec<u8>, u32, u32)> {
    if bytes.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;

    let mut best: Option<(usize, i32)> = None; // (index, distance от prefer)
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > bytes.len() {
            break;
        }
        let width = if bytes[off] == 0 { 256 } else { bytes[off] as i32 };
        let bit_count = u16::from_le_bytes([bytes[off + 4], bytes[off + 5]]);
        if bit_count != 32 || !(16..=64).contains(&width) {
            continue;
        }
        let dist = (width - prefer_width).abs();
        if best.map(|(_, d)| dist < d).unwrap_or(true) {
            best = Some((i, dist));
        }
    }
    let (index, _) = best?;

    let entry = 6 + index * 16;
    let size = i32::from_le_bytes([bytes[entry + 8], bytes[entry + 9], bytes[entry + 10], bytes[entry + 11]]);
    let offset =
        i32::from_le_bytes([bytes[entry + 12], bytes[entry + 13], bytes[entry + 14], bytes[entry + 15]]);
    if size <= 0 || offset < 0 || (offset + size) as usize > bytes.len() {
        return None;
    }

    // BITMAPINFOHEADER: biWidth/biHeight — в начале среза; высота удвоена (XOR + AND).
    let img = &bytes[offset as usize..(offset + size) as usize];
    if img.len() < 40 {
        return None;
    }
    let w = i32::from_le_bytes([img[4], img[5], img[6], img[7]]);
    let h2 = i32::from_le_bytes([img[8], img[9], img[10], img[11]]);
    let h = h2 / 2;
    if w <= 0 || h <= 0 {
        return None;
    }
    let xor_start = 40;
    let need = (w * h * 4) as usize;
    if img.len() < xor_start + need {
        return None;
    }

    // XOR-маска: BGRA снизу вверх → RGBA сверху вниз.
    let mut rgba = vec![0u8; need];
    for y in 0..h {
        for x in 0..w {
            let src = xor_start + ((h - 1 - y) * w + x) as usize * 4;
            let dst = (y * w + x) as usize * 4;
            rgba[dst] = img[src + 2]; // R <- B
            rgba[dst + 1] = img[src + 1];
            rgba[dst + 2] = img[src]; // B <- R
            rgba[dst + 3] = img[src + 3];
        }
    }
    Some((rgba, w as u32, h as u32))
}