using System.Diagnostics;
using System.Management;
using System.Text;

namespace MMChecker;

/// <summary>
/// Следит за процессами игр из списка (games.json). Появление и исчезновение
/// процесса игры определяет сама Windows через WMI-события
/// (Win32_ProcessStartTrace / Win32_ProcessStopTrace) — мгновенная реакция
/// без постоянного опроса. Медленный контрольный опрос раз в 5 секунд служит
/// страховкой, если подписка вдруг отвалится.
/// Событие найденного матча — HSHELL_FLASH (мигание иконки на панели задач),
/// ловится shell-хуком окна. Никакой инъекции в процесс игры — только
/// стандартные Win32 API, безопасно для античитов.
/// </summary>
public class GameMonitor : IDisposable
{
    private static readonly TimeSpan FallbackPollInterval = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan MatchDebounce = TimeSpan.FromSeconds(30);

    private readonly List<GameEntry> _games;
    private readonly HashSet<string> _processNames; // имена процессов игр, без расширений
    private readonly System.Windows.Threading.Dispatcher _dispatcher;
    private ManagementEventWatcher? _startWatcher;
    private ManagementEventWatcher? _stopWatcher;
    private readonly System.Windows.Forms.Timer _timer;
    private FlashReceiver? _receiver;
    private bool _hookRegistered;
    private uint _gamePid;
    private IntPtr _gameHwnd;
    private string _currentGame = "";
    private DateTime _lastMatchAt = DateTime.MinValue;

    /// <summary>Аргумент — имя игры, процесс которой появился.</summary>
    public event Action<string>? GameStarted;
    public event Action? GameStopped;
    /// <summary>Аргумент — имя игры, в которой найден матч.</summary>
    public event Action<string>? MatchFound;

    /// <summary>Игра сейчас запущена и отслеживается.</summary>
    public bool GameIsRunning => _gameHwnd != IntPtr.Zero;

    public GameMonitor(List<GameEntry> games)
    {
        _games = games;
        _processNames = new HashSet<string>(games.Select(g => g.Process), StringComparer.OrdinalIgnoreCase);
        _dispatcher = System.Windows.Threading.Dispatcher.CurrentDispatcher;
        _timer = new System.Windows.Forms.Timer { Interval = (int)FallbackPollInterval.TotalMilliseconds };
        _timer.Tick += (_, _) => Tick();
    }

    public void Start()
    {
        if (!_timer.Enabled) _timer.Start(); // контрольный опрос — страховка на случай сбоя WMI-подписки
        TryStartWmiWatchers();
        Tick(); // сразу проверить, не запущена ли игра уже сейчас
    }

    public void Stop()
    {
        _timer.Stop();
        StopWmiWatchers();
        Detach(fireStopped: true);
    }

    /// <summary>
    /// Подписывается на системные события запуска/остановки процессов.
    /// Windows сама присылает событие при старте и завершении любого процесса;
    /// отбор по имени игры делаем на стороне приложения.
    /// </summary>
    private void TryStartWmiWatchers()
    {
        _startWatcher ??= CreateWatcher("Win32_ProcessStartTrace");
        _stopWatcher ??= CreateWatcher("Win32_ProcessStopTrace");
        try { _startWatcher?.Start(); } catch { /* контрольный опрос всё равно прикроет */ }
        try { _stopWatcher?.Start(); } catch { }
    }

    private void StopWmiWatchers()
    {
        try { _startWatcher?.Stop(); } catch { }
        try { _stopWatcher?.Stop(); } catch { }
    }

    private ManagementEventWatcher? CreateWatcher(string eventClass)
    {
        try
        {
            var watcher = new ManagementEventWatcher(new WqlEventQuery($"SELECT * FROM {eventClass}"));
            watcher.EventArrived += OnProcessArrived;
            return watcher;
        }
        catch
        {
            return null; // подписка не удалась — останется контрольный опрос
        }
    }

    private void OnProcessArrived(object? sender, EventArrivedEventArgs e)
    {
        try
        {
            var name = e.NewEvent["ProcessName"]?.ToString();
            if (string.IsNullOrEmpty(name) || !_processNames.Contains(name)) return;
            // Состояние меняем только в UI-потоке.
            _dispatcher.BeginInvoke(new Action(Tick));
        }
        catch
        {
            // ошибки WMI не должны мешать работе — страховочный опрос продолжит
        }
    }

    private void Tick()
    {
        // Ищем любую игру из списка среди процессов.
        GameEntry? found = null;
        int foundPid = 0;

        foreach (var game in _games)
        {
            try
            {
                var processes = Process.GetProcessesByName(game.Process);
                if (processes.Length > 0)
                {
                    found = game;
                    foundPid = processes[0].Id;
                    break;
                }
            }
            catch
            {
                // отдельный процесс может быть недоступен — пропускаем
            }
        }

        if (found == null)
        {
            Detach(fireStopped: true);
            return;
        }

        uint pid = (uint)foundPid;

        // Текущее окно игры всё ещё валидно — ничего не делаем.
        if (_gameHwnd != IntPtr.Zero && NativeMethods.IsWindow(_gameHwnd))
        {
            NativeMethods.GetWindowThreadProcessId(_gameHwnd, out uint currentPid);
            if (currentPid == pid) return;
        }

        // Ищем главное окно игры и привязываем к нему приём shell-сообщений.
        IntPtr hwnd = FindMainWindow(pid);
        if (hwnd != IntPtr.Zero) Attach(pid, hwnd, found.Name);
    }

    private void Attach(uint pid, IntPtr hwnd, string gameName)
    {
        bool wasAttached = _gameHwnd != IntPtr.Zero;
        _gamePid = pid;
        _gameHwnd = hwnd;
        _currentGame = gameName;

        if (_receiver == null)
        {
            _receiver = new FlashReceiver(OnShellMessage);
            _receiver.CreateHandle(new CreateParams());
        }

        if (!_hookRegistered && NativeMethods.RegisterShellHookWindow(_receiver.Handle))
            _hookRegistered = true;

        if (!wasAttached) GameStarted?.Invoke(_currentGame);
    }

    private void Detach(bool fireStopped)
    {
        bool wasAttached = _gameHwnd != IntPtr.Zero;
        _gamePid = 0;
        _gameHwnd = IntPtr.Zero;
        _currentGame = "";

        if (_hookRegistered && _receiver != null)
        {
            NativeMethods.DeregisterShellHookWindow(_receiver.Handle);
            _hookRegistered = false;
        }

        if (wasAttached && fireStopped) GameStopped?.Invoke();
    }

    private void OnShellMessage(IntPtr flashingHwnd)
    {
        if (_gameHwnd == IntPtr.Zero) return;

        // Событие могло прийти от другого окна — проверяем, что оно принадлежит игре.
        NativeMethods.GetWindowThreadProcessId(flashingHwnd, out uint pid);
        if (pid != _gamePid) return;

        // Игра может мигать иконкой несколько раз подряд (FLASHW_TIMERNOFG) —
        // дедуплицируем уведомления в разумном интервале.
        if ((DateTime.Now - _lastMatchAt) < MatchDebounce) return;
        _lastMatchAt = DateTime.Now;

        MatchFound?.Invoke(_currentGame);
    }

    /// <summary>Ищет видимое окно с заголовком, принадлежащее процессу (самое большое по площади).</summary>
    private static IntPtr FindMainWindow(uint pid)
    {
        IntPtr best = IntPtr.Zero;
        long bestArea = 0;

        NativeMethods.EnumWindows((hWnd, _) =>
        {
            if (!NativeMethods.IsWindowVisible(hWnd)) return true;

            NativeMethods.GetWindowThreadProcessId(hWnd, out uint windowPid);
            if (windowPid != pid) return true;

            int length = NativeMethods.GetWindowTextLength(hWnd);
            if (length == 0) return true; // служебные окна без заголовка пропускаем

            var builder = new StringBuilder(length + 1);
            NativeMethods.GetWindowText(hWnd, builder, builder.Capacity);
            if (builder.Length == 0) return true;

            if (NativeMethods.GetWindowRect(hWnd, out var rect))
            {
                long area = (long)(rect.Right - rect.Left) * (rect.Bottom - rect.Top);
                if (area > bestArea)
                {
                    bestArea = area;
                    best = hWnd;
                }
            }

            return true;
        }, IntPtr.Zero);

        return best;
    }

    public void Dispose()
    {
        StopWmiWatchers();
        _startWatcher?.Dispose();
        _stopWatcher?.Dispose();
        _timer.Dispose();
        Detach(fireStopped: false);
        if (_receiver != null && _receiver.Handle != IntPtr.Zero)
            _receiver.DestroyHandle();
        GC.SuppressFinalize(this);
    }

    /// <summary>Скрытое окно-приёмник, которое получает shell-сообщения.</summary>
    private sealed class FlashReceiver : NativeWindow
    {
        private readonly Action<IntPtr> _onFlash;

        public FlashReceiver(Action<IntPtr> onFlash) => _onFlash = onFlash;

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == NativeMethods.HSHELL_FLASH)
                _onFlash(m.LParam);

            base.WndProc(ref m);
        }
    }
}