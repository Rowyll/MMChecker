using System.Threading;

namespace MMChecker;

/// <summary>
/// Защита от нескольких экземпляров приложения.
/// Механизм: именованный mutex (Local\MMChecker_SingleInstance) + именованное авто-сбрасываемое
/// событие (Local\MMChecker_Activate). Второй экземпляр не создаёт WMI-подписок, shell-хуков
/// и значков трей-иконки: он лишь сигналит первому показать и активировать окно, затем выходит.
/// Префикс "Local\" изолирует объекты по сессии пользователя — несколько пользователей RDP
/// не мешают друг другу.
/// </summary>
internal static class SingleInstance
{
    private const string MutexName = @"Local\MMChecker_SingleInstance";
    private const string ActivateEventName = @"Local\MMChecker_Activate";

    // Держим ссылки всю жизнь процесса: иначе финализатор может освободить mutex/событие раньше времени.
    private static Mutex? _mutex;
    private static EventWaitHandle? _activateEvent;
    private static RegisteredWaitHandle? _registration;

    /// <summary>
    /// Пытается стать единственным экземпляром. Если приложение уже запущено —
    /// сигналит ему активировать окно и возвращает false (запускаться не нужно).
    /// </summary>
    public static bool TryBeginSingleInstance()
    {
        bool createdNew;
        _mutex = new Mutex(true, MutexName, out createdNew);
        if (!createdNew) return false;

        // Событие создаётся первым экземпляром один раз; второй экземпляр его просто открывает и сигналит.
        _activateEvent = new EventWaitHandle(false, EventResetMode.AutoReset, ActivateEventName, out _);
        _registration = ThreadPool.RegisterWaitForSingleObject(_activateEvent, OnActivateSignal, null, Timeout.Infinite, executeOnlyOnce: false);
        return true;
    }

    /// <summary>Сигнал уже запущенному экземпляру показать своё окно (вызывается вторым экземпляром).</summary>
    public static void SignalRunningInstance()
    {
        try
        {
            using var ev = EventWaitHandle.OpenExisting(ActivateEventName);
            ev.Set();
        }
        catch (WaitHandleCannotBeOpenedException)
        {
            // Первого экземпляра нет в сессии (mutex мог «пережить» его при жёстком убийстве) —
            // не критично: текущий процесс всё равно завершится.
        }
    }

    private static void OnActivateSignal(object? state, bool timedOut)
    {
        // Колбэк выполняется в пуле потоков — выходим в UI-поток первого экземпляра.
        var app = System.Windows.Application.Current;
        app?.Dispatcher.BeginInvoke(() =>
        {
            var win = app.MainWindow;
            if (win == null) return;
            win.Show();
            win.Activate();
        });
    }

    /// <summary>Освобождает ресурсы единственного экземпляра при выходе из приложения.</summary>
    public static void Release()
    {
        try { _registration?.Unregister(_activateEvent); } catch { /* не критично */ }
        _registration = null;

        try { _activateEvent?.Dispose(); } catch { /* не критично */ }
        _activateEvent = null;

        if (_mutex != null)
        {
            try { _mutex.ReleaseMutex(); } catch { /* mutex мог быть освобождён вместе с процессом */ }
            try { _mutex.Dispose(); } catch { /* не критично */ }
            _mutex = null;
        }
    }
}