using System.Diagnostics;
using System.Text;

namespace LocalGameNotifier;

/// <summary>
/// Следит за процессами игр из списка (games.json) и ловит событие HSHELL_FLASH
/// (мигание иконки на панели задач) через shell-хук окна. Никакой инъекции
/// в процесс игры — только стандартные Win32 API, безопасно для античитов.
/// </summary>
public class GameMonitor : IDisposable
{
    private static readonly TimeSpan PollInterval = TimeSpan.FromSeconds(2);
    private static readonly TimeSpan MatchDebounce = TimeSpan.FromSeconds(30);

    private readonly List<GameEntry> _games;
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
        _timer = new System.Windows.Forms.Timer { Interval = (int)PollInterval.TotalMilliseconds };
        _timer.Tick += (_, _) => Tick();
    }

    public void Start()
    {
        if (!_timer.Enabled) _timer.Start();
        Tick(); // сразу проверить, не запущена ли игра уже сейчас
    }

    public void Stop()
    {
        _timer.Stop();
        Detach(fireStopped: true);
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