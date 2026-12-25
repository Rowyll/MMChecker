//! Значок в системном трее через чистый Win32 (Shell_NotifyIconW) — порт TrayIconNative.cs.
//! Message-only окно-приёмник messages рассылает winit: двойной клик открывает
//! приложение, правый клик показывает контекстное меню «Открыть / Выход».

use std::sync::Mutex;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NOTIFYICONDATAW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
    NIM_ADD, NIM_DELETE, NIM_MODIFY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

/// Значок трея. Методы callable из любого потока (Shell_NotifyIconW thread-safe),
/// состояние — под Mutex.
pub struct TrayIcon {
    nid: Mutex<NOTIFYICONDATAW>,
    hicon: isize,
}

/// NOTIFYICONDATAW содержит HWND (*mut c_void) — не Send. Фактически тип
/// потокобезопасен: HWND принадлежит message-only окну главного потока, а
/// Shell_NotifyIconW вызывается под собственным Mutex из любого потока.
unsafe impl Send for TrayIcon {}

impl TrayIcon {
    /// `hwnd` — message-only окно (родитель HWND_MESSAGE), `hicon` — HICON из app.ico.
    pub fn new(hwnd: isize, hicon: isize) -> Self {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = HWND(hwnd as _);
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = crate::native::TRAY_CALLBACK_MSG;
        nid.hIcon = HICON(hicon as *mut _);
        set_wstr(&mut nid.szTip, "MMChecker");
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
        Self {
            nid: Mutex::new(nid),
            hicon,
        }
    }

    /// Всплывающая подсказка при наведении на значок (обрезается до 127 символов).
    pub fn set_text(&self, text: &str) {
        let mut nid = self.nid.lock().unwrap();
        set_wstr(&mut nid.szTip, text);
        nid.uFlags = NIF_TIP;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &*nid);
        }
    }

    /// Всплывающее уведомление (balloon) от значка в трее.
    pub fn balloon(&self, title: &str, text: &str, duration_ms: u32) {
        let mut nid = self.nid.lock().unwrap();
        nid.uFlags = NIF_INFO;
        set_wstr(&mut nid.szInfoTitle, title);
        set_wstr(&mut nid.szInfo, text);
        nid.Anonymous.uTimeout = duration_ms;
        nid.dwInfoFlags = NIIF_INFO;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &*nid);
        }
    }

    /// Есть ли валидный HICON (значок реально виден в трее).
    pub fn has_icon(&self) -> bool {
        self.hicon != 0
    }

    /// Удаляет значок из трея и уничтожает HICON (при выходе из приложения).
    pub fn remove(&self) {
        let nid = self.nid.lock().unwrap();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &*nid);
            let _ = DestroyIcon(nid.hIcon);
        }
    }
}

/// Копирует строку в UTF-16 буфер с нулевым терминатором (обрезает по размеру).
fn set_wstr(buf: &mut [u16], s: &str) {
    buf.fill(0);
    let encoded: Vec<u16> = s.encode_utf16().take(buf.len().saturating_sub(1)).collect();
    buf[..encoded.len()].copy_from_slice(&encoded);
}