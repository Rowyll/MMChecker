//! Win32-обвязка силуэта окна: скругление углов + запрет maximize.
//!
//! Скругление силуэта: DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND (~8 px,
//! как rounded-lg в App.tsx). Именно DWM-corner preference, а не GDI-region:
//! Mica/Acrylic-backdrop (DWMWA_SYSTEMBACKDROP_TYPE) игнорирует SetWindowRgn
//! и рисует квадрат на весь rect HWND — DONOTROUND оставлял у углов прямую
//! полку backdrop'а вне CSS-дуги; ROUND скругляет и backdrop, и окно целиком
//! (DWMWCP_SMALLROUND = 4 px слишком остро). GDI-region (SetWindowRgn, радиус
//! из CORNER_RADIUS, пересчёт на WM_SIZE с учётом DPI) оставлен как спящая
//! биссекция: включается env'ом MMC_REGION, но с Mica'ой даёт полку между
//! дугами (region 12 px внутри 8-px alpha), поэтому по умолчанию выключен.
//! Region сам по себе включает у DWM caption-полосу (иконка+заголовок+кнопки
//! поверх контента) — её гасит WS_POPUP; таскбар/alt-tab держатся на
//! WS_EX_APPWINDOW. Ресайза нет намеренно (resizable:false в tauri.conf.json —
//! tao не ставит WS_THICKFRAME): окно фиксировано 640×455, минимальные размеры
//! из конфига остаются guard'ами; drag-перемещение — на drag-зоне тайтбара.
//!
//! Тот же subclass гасит WM_SYSCOMMAND SC_MAXIMIZE: Win+Up, меню таскбара
//! и snap-раскладки не разворачивают окно на весь экран. Кнопка maximize
//! убрана из тайтбара, в конфиге maximizable:false — double-click по
//! drag-зоне (internal_toggle_maximize) тоже не максимизирует.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GetWindowLongPtrW, GetWindowRect, GWL_STYLE, GWLP_WNDPROC,
    NCCALCSIZE_PARAMS, SC_MAXIMIZE, SetWindowLongPtrW, SetWindowPos, SWP_FRAMECHANGED,
    SWP_NOMOVE, SWP_NOZORDER, SWP_NOSIZE, WM_NCCALCSIZE, WM_SIZE, WM_SYSCOMMAND,
};

/// WS_POPUP — см. install(): popup-окна не получают caption-полосу.
const WS_POPUP: i64 = 0x8000_0000;

/// Радиус region-пути (MMC_REGION, спящий — см. шапку модуля) в логических
/// px; активный силуэт задаёт DWMWCP_ROUND (~8 px = rounded-lg в App.tsx).
pub const CORNER_RADIUS: f32 = 12.0;

/// Исходный wnd_proc (wry/tao): на всё, кроме SC_MAXIMIZE, уходим через него.
static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
/// Region-путь включается env'ом MMC_REGION — см. шапку модуля.
static REGION_ON: AtomicBool = AtomicBool::new(false);

type WndProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Subclass окна: гасит maximize и держит region по текущему размеру.
unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Win+Up / меню таскбара / snap-раскладки шлют SC_MAXIMIZE (младшие биты
    // wparam — флаги, не код команды). Гасим до DefWindowProc.
    if msg == WM_SYSCOMMAND && (wp.0 as u32 & 0xFFF0) == SC_MAXIMIZE {
        return LRESULT(0);
    }
    // Клиент = весь HWND: borderless-окно без NC-полосы. Иначе DWM держит
    // caption-зону и вебвью ставится ниже верха окна.
    if msg == WM_NCCALCSIZE && wp.0 == 0 {
        let p = (lp.0 as usize) as *mut NCCALCSIZE_PARAMS;
        let mut np = unsafe { *p };
        np.rgrc[1] = np.rgrc[0]; // новый client-rect = rect всего окна
        unsafe { *p = np };
        return LRESULT(0);
    }
    let res = call_orig(hwnd, msg, wp, lp);
    if msg == WM_SIZE && REGION_ON.load(Ordering::Relaxed) {
        apply_round_region(hwnd);
    }
    res
}

unsafe fn call_orig(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let prev = ORIG_WNDPROC.load(Ordering::Relaxed);
    if prev == 0 {
        return LRESULT(0);
    }
    let proc: WndProcFn = unsafe { std::mem::transmute::<isize, WndProcFn>(prev) };
    unsafe { CallWindowProcW(Some(proc), hwnd, msg, wp, lp) }
}

/// Ставит subclass и скругление углов (вызывается из setup после создания окна).
pub fn install(hwnd: HWND) {
    REGION_ON.store(std::env::var_os("MMC_REGION").is_some(), Ordering::Relaxed);
    unsafe {
        let proc_ptr = wnd_proc as *const ();
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc_ptr as isize);
        ORIG_WNDPROC.store(prev, Ordering::Relaxed);
        // WS_POPUP: overlapped-окно с region'ом получает нативную caption-
        // полосу поверх контента; popup — нет. Таскбар/alt-tab живут на
        // WS_EX_APPWINDOW. WS_THICKFRAME не ставим (resizable:false).
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as i64;
        if style & WS_POPUP == 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, (style | WS_POPUP) as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        // A/B-биссекция силуэта: DWMWCP_ROUND (2) скругляет и DWM-backdrop
        // (Mica), который игнорирует SetWindowRgn, — Silhouette 8 px у всех
        // четырёх углов; DONOTROUND (1) оставлял квадратный backdrop.
        let pref: i32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        if REGION_ON.load(Ordering::Relaxed) {
            apply_round_region(hwnd);
        }
    }
}

/// Скруглённый region по текущему размеру окна (px, физический DPI).
/// SetWindowRgn забирает владение region'ом — старый освобождает окно.
unsafe fn apply_round_region(hwnd: HWND) {
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return;
    }
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    if w <= 0 || h <= 0 {
        return; // свёрнуто/скрыто — region не трогаем
    }
    let dpi = GetDpiForWindow(hwnd);
    let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
    let radius = (CORNER_RADIUS * scale).round().max(1.0) as i32;
    // +1 по краям: GDI-регион иначе может недотянуть последний пиксель —
    // тонкий прозрачный шов у правого/нижнего края.
    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2);
    if !rgn.is_invalid() {
        let _ = SetWindowRgn(hwnd, Some(rgn), true);
    }
}