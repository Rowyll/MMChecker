using System.Diagnostics;
using System.Management;
using System.Runtime.InteropServices;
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
    // Контрольный опрос: быстрый — пока нет подтверждений работы WMI-подписки,
    // медленный (20 с) — когда события Win32_ProcessStartTrace/StopTrace приходят и подтверждают, что подписка жива.
    private static readonly TimeSpan FastPollInterval = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan SlowPollInterval = TimeSpan.FromSeconds(20);
    // Если свежих WMI-событий по играм не было дольше этого окна — считаем подписку неподтверждённой и ускоряем опрос.
    private static readonly TimeSpan WmiFreshWindow = TimeSpan.FromMinutes(5);
    private static readonly TimeSpan MatchDebounce = TimeSpan.FromMinutes(1);

    private readonly List<GameEntry> _games;
    private readonly HashSet<string> _processNames; // имена процессов игр, без расширений
    private readonly System.Windows.Threading.Dispatcher _dispatcher;
    private ManagementEventWatcher? _startWatcher;
    private ManagementEventWatcher? _stopWatcher;
    private readonly System.Windows.Threading.DispatcherTimer _timer;
    private FlashReceiver? _receiver;
    private bool _hookRegistered;
    private uint _gamePid;
    private IntPtr _gameHwnd;
    private string _currentGame = "";
    private DateTime _lastMatchAt = DateTime.MinValue;
    private DateTime _lastWmiEventAt = DateTime.MinValue;
    private System.Windows.Threading.DispatcherTimer? _settleTimer;

    /// <summary>Аргумент — имя игры, процесс которой появился.</summary>
    public event Action<string>? GameStarted;
    public event Action? GameStopped;
    /// <summary>Аргумент — имя игры, в которой найден матч.</summary>
    public event Action<string>? MatchFound;

    /// <summary>Игра сейчас запущена и отслеживается.</summary>
    public bool GameIsRunning => _gameHwnd != IntPtr.Zero;

    /// <summary>
    /// Автопауза (B6): если окно игры в фокусе, уведомление о матче не отправляется —
    /// пользователь и так видит игру. По умолчанию выключено; значение приходит из настроек.
    /// </summary>
    public bool AutoPauseDuringGame { get; set; }

    public GameMonitor(List<GameEntry> games)
    {
        _games = games;
        // Имена процессов в двух формах: без расширения (для Process.GetProcessesByName в Tick)
        // и с .exe (именно такой ProcessName приходит в событиях Win32_ProcessStartTrace/StopTrace
        // и используется WQL-фильтром) — иначе WMI-события мгновенной реакции отбрасывались бы.
        _processNames = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var game in games)
        {
            if (string.IsNullOrWhiteSpace(game.Process)) continue;
            var process = game.Process.Trim();
            if (process.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) process = process[..^4];
            _processNames.Add(process);
            _processNames.Add(process + ".exe");
        }
        _dispatcher = System.Windows.Threading.Dispatcher.CurrentDispatcher;
        _timer = new System.Windows.Threading.DispatcherTimer { Interval = FastPollInterval };
        _timer.Tick += (_, _) => Tick();

        // Одноразовый таймер «догрузки»: окно игры создаётся не мгновенно после старта процесса —
        // через ~300 мс делаем ещё одну проверку, чтобы поймать окно без ожидания следующего опроса.
        _settleTimer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(300) };
        _settleTimer.Tick += (_, _) =>
        {
            _settleTimer.Stop();
            Tick();
        };
    }

    public void Start()
    {
        if (!_timer.IsEnabled) _timer.Start(); // контрольный опрос — страховка на случай сбоя WMI-подписки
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
    /// WQL-запрос фильтруется по именам игр из games.json (WHERE ProcessName='...' OR ...),
    /// поэтому приложение просыпается только на процессы игр, а не на каждый процесс в системе.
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
            var query = _processNames.Count > 0
                ? $"SELECT * FROM {eventClass} WHERE {BuildProcessNameFilter()}"
                : $"SELECT * FROM {eventClass}";
            var watcher = new ManagementEventWatcher(new WqlEventQuery(query));
            watcher.EventArrived += OnProcessArrived;
            return watcher;
        }
        catch
        {
            return null; // подписка не удалась — останется контрольный опрос
        }
    }

    /// <summary>
    /// Собирает условие WQL: ProcessName='a' OR ProcessName='b'.
    /// Одиночные кавычки в именах процессов экранируются удвоением ('') — стандартный
    /// способ экранирования строк в WQL/WMIC. Имена процессов не содержат символов
    /// подстановки (% _), но даже при неожиданном имени лишний фильтр лишь расширит
    /// выборку — точную проверку имени делает OnProcessArrived.
    /// </summary>
    private string BuildProcessNameFilter()
    {
        var parts = new List<string>();
        foreach (var name in _processNames)
        {
            if (string.IsNullOrWhiteSpace(name)) continue;
            parts.Add($"ProcessName='{name.Replace("'", "''")}'");
        }
        return parts.Count > 0 ? string.Join(" OR ", parts) : "ProcessName='*'";
    }

    private void OnProcessArrived(object? sender, EventArrivedEventArgs e)
    {
        try
        {
            var name = e.NewEvent["ProcessName"]?.ToString();
            if (string.IsNullOrEmpty(name) || !_processNames.Contains(name)) return;

            DebugLog.Write($"WMI: процесс {name}");
            // Событие подтверждает, что WMI-подписка жива — замедляем контрольный опрос.
            _lastWmiEventAt = DateTime.Now;
            if (_timer.Interval != SlowPollInterval)
                _timer.Interval = SlowPollInterval;

            // Окно игры могло ещё не создаться к моменту события — через ~300 мс проверим ещё раз.
            _settleTimer?.Stop();
            _settleTimer?.Start();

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
        // Страховка: если долго не приходило ни одного WMI-события по играм,
        // возвращаем быстрый опрос — вдруг подписка отвалилась.
        if (_lastWmiEventAt != DateTime.MinValue
            && (DateTime.Now - _lastWmiEventAt) > WmiFreshWindow
            && _timer.Interval != FastPollInterval)
        {
            _timer.Interval = FastPollInterval;
        }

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
        }

        if (!_hookRegistered)
        {
            bool registered = NativeMethods.RegisterShellHookWindow(_receiver.Handle);
            _hookRegistered = registered;
            DebugLog.Write($"Attach: pid={pid} hwnd={hwnd} игра='{gameName}' hook={(registered ? "ok" : "ОШИБКА RegisterShellHookWindow, err=" + Marshal.GetLastWin32Error())}");
        }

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
            DebugLog.Write("Detach: hook снят");
        }

        if (wasAttached && fireStopped) GameStopped?.Invoke();
    }

    private void OnShellMessage(IntPtr flashingHwnd)
    {
        if (_gameHwnd == IntPtr.Zero) return;

        // Событие могло прийти от другого окна — проверяем, что оно принадлежит игре.
        NativeMethods.GetWindowThreadProcessId(flashingHwnd, out uint pid);
        DebugLog.Write($"HSHELL_FLASH: hwnd={flashingHwnd} pid={pid} игра_pid={_gamePid}");
        if (pid != _gamePid) return;

        // Автопауза (B6): если окно игры сейчас в фокусе — пользователь уже в игре,
        // уведомление не нужно. Проверка до дедупликации, чтобы не «съедать» интервал.
        if (AutoPauseDuringGame && NativeMethods.GetForegroundWindow() == flashingHwnd)
        {
            DebugLog.Write("B6: окно игры в фокусе — уведомление о матче пропущено");
            return;
        }

        // Игра может мигать иконкой несколько раз подряд (FLASHW_TIMERNOFG) —
        // дедуплицируем уведомления в разумном интервале.
        if ((DateTime.Now - _lastMatchAt) < MatchDebounce) return;
        _lastMatchAt = DateTime.Now;

        MatchFound?.Invoke(_currentGame);
    }

    /// <summary>
    /// Ищет видимое окно с заголовком, принадлежащее процессу (самое большое по площади).
    /// HSHELL_FLASH приходит только для окон, зарегистрированных в панели задач; у игры
    /// обычно одно такое окно, а при нескольких берётся самое крупное — оно и является главным.
    /// </summary>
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
        _settleTimer?.Stop();
        _timer.Stop();
        Detach(fireStopped: false);
        _receiver?.Dispose();
        GC.SuppressFinalize(this);
    }

    /// <summary>
    /// Скрытое message-only окно-приёмник, которое получает shell-сообщения (HSHELL_FLASH).
    /// Реализовано через HwndSource.AddHook — без WinForms NativeWindow.
    /// </summary>
    private sealed class FlashReceiver : IDisposable
    {
        private readonly System.Windows.Interop.HwndSource _source;

        public IntPtr Handle => _source.Handle;

        public FlashReceiver(Action<IntPtr> onFlash)
        {
            var parameters = new System.Windows.Interop.HwndSourceParameters("MMChecker.Flash")
            {
                ParentWindow = new IntPtr(-3), // message-only окно (HWND_MESSAGE) — как в TrayIconNative:
                                              // не участвует в Z-order, Alt-Tab и скриншотах
                Width = 0,
                Height = 0
            };
            _source = new System.Windows.Interop.HwndSource(parameters);
            _source.AddHook((IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled) =>
            {
                // Windows 11 (build 26xxx+) доставляет сообщения shell-хука завёрнутыми:
                // msg = зарегистрированное сообщение "SHELLHOOK" (ID получается в рантайме),
                // а настоящий код HSHELL лежит в wParam. На более старых версиях Windows
                // msg сам является кодом HSHELL — поддерживаем оба варианта.
                bool wrapped = msg == (int)NativeMethods.ShellHookMsgId;
                int code = wrapped ? wParam.ToInt32() : msg;

                if (code >= 0x8000 && code <= 0x8FFF)
                    DebugLog.Write($"ShellHook wrapped={wrapped} code=0x{code:X4} wp={wParam} lp={lParam}");

                if (code == NativeMethods.HSHELL_FLASH)
                    onFlash(lParam);
                return IntPtr.Zero;
            });
        }

        public void Dispose()
        {
            // Message-only окно уничтожится вместе с процессом; отдельного закрытия не требуется.
        }
    }
}