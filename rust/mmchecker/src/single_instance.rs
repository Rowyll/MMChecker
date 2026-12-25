//! Защита от нескольких экземпляров приложения. Порт SingleInstance.cs.
//!
//! Механизм: именованный mutex (Local\MMChecker_SingleInstance) + именованное
//! авто-сбрасываемое событие (Local\MMChecker_Activate). Второй экземпляр не
//! поднимает WMI-подписки, shell-хук и трей-иконку — лишь сигналит первому
//! показать и активировать окно, затем завершается. Префикс "Local\" изолирует
//! объекты по сессии пользователя — несколько пользователей RDP не мешают.

use std::sync::atomic::Ordering;

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, ReleaseMutex, SetEvent,
    SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};

const INFINITE: u32 = u32::MAX;

/// Держим дескрипторы всю жизнь процесса (иначе финализатор освободил бы
/// mutex/событие раньше времени) — поэтому хендлы намеренно «утекают».
static EVENT_HANDLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static MUTEX_HANDLE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Пытается стать единственным экземпляром. Если приложение уже запущено —
/// сигналит ему активировать окно и возвращает false (запускаться не нужно).
pub fn try_begin() -> bool {
    unsafe {
        // Mutex: если уже существует — второй экземпляр.
        let mutex = match CreateMutexW(None, true, w!("Local\\MMChecker_SingleInstance")) {
            Ok(h) => h,
            Err(_) => return false,
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            return false;
        }
        // Хендл мьютекса храним до конца процесса: объект живёт, пока открыт
        // хендл или есть владелец. release() закрывает его перед перезапуском
        // при установке обновления — новый экземпляр должен увидеть свежий мьютекс.
        MUTEX_HANDLE.store(mutex.0 as isize, Ordering::Relaxed);
        // Событие создаётся первым экземпляром один раз; второй его просто открывает.
        let Ok(event) = CreateEventW(None, false, false, w!("Local\\MMChecker_Activate")) else {
            return true;
        };
        EVENT_HANDLE.store(event.0 as isize, Ordering::Relaxed);

        // Поток-ожидатель: по сигналу второго экземпляра будит UI первого.
        // (Сырой HANDLE не Send — передаём через isize.)
        let raw = event.0 as isize;
        std::thread::spawn(move || loop {
            WaitForSingleObject(windows::Win32::Foundation::HANDLE(raw as *mut _), INFINITE);
            crate::native::fire_activate();
        });
        true
    }
}

/// Сигнал уже запущенному экземпляру показать своё окно (вызывается вторым).
pub fn signal_running() {
    unsafe {
        // Открываем событие первого экземпляра по имени и сигналит.
        if let Ok(event) = windows::Win32::System::Threading::OpenEventW(
            SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE,
            false,
            w!("Local\\MMChecker_Activate"),
        ) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

/// Освобождает мьютекс единственного экземпляра (порт SingleInstance.Release из
/// WPF: вызывается при выходе и перед перезапуском при установке обновления —
/// новый процесс должен увидеть свежий мьютекс, а не «занятый» старым).
pub fn release() {
    let h = MUTEX_HANDLE.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let handle = windows::Win32::Foundation::HANDLE(h as *mut _);
            let _ = ReleaseMutex(handle);
            let _ = CloseHandle(handle);
        }
    }
}

/// Забирает сохранённый хендл события (для отладки/расширений).
#[allow(dead_code)]
pub fn event_handle() -> isize {
    EVENT_HANDLE.load(Ordering::Relaxed)
}