using System.Runtime.InteropServices;
using System.Windows.Interop;

namespace MMChecker;

/// <summary>
/// Значок в системном трее через чистый Win32 (Shell_NotifyIconW) — без WinForms.
/// Скрытое message-only окно принимает сообщения от значка: двойной клик открывает
/// приложение, правый клик показывает контекстное меню «Открыть / Выход».
/// </summary>
public sealed class TrayIconNative : IDisposable
{
    private const uint NIM_ADD = 0x00;
    private const uint NIM_MODIFY = 0x01;
    private const uint NIM_DELETE = 0x02;

    private const uint NIF_MESSAGE = 0x01;
    private const uint NIF_ICON = 0x02;
    private const uint NIF_TIP = 0x04;
    private const uint NIF_INFO = 0x10;
    private const uint NIIF_INFO = 0x01;

    // Собственное сообщение-обратный вызов (диапазон WM_APP приложения).
    private const int CallbackMessage = 0x8001;
    private const int WmLButtonDblClk = 0x0203;
    private const int WmRButtonUp = 0x0205;

    private const uint TpmReturnCmd = 0x0100;
    private const uint TpmRightButton = 0x0002;
    private const uint MfString = 0x0000;
    private const uint MfSeparator = 0x0800;

    private const int IdmOpen = 1001;
    private const int IdmExit = 1002;

    private readonly IntPtr _hIcon;
    private readonly HwndSource _source;
    private NativeMethods.NOTIFYICONDATAW _nid;
    private bool _disposed;

    /// <summary>Двойной клик по значку или пункт меню «Открыть MMChecker».</summary>
    public event Action? OpenRequested;
    /// <summary>Пункт меню «Выход».</summary>
    public event Action? ExitRequested;

    public TrayIconNative(IntPtr hIcon)
    {
        _hIcon = hIcon;

        // Message-only окно (родитель HWND_MESSAGE) — только для приёма сообщений,
        // в панели задач и альт-табе не появляется.
        var parameters = new HwndSourceParameters("MMChecker.Tray")
        {
            ParentWindow = new IntPtr(-3),
            Width = 0,
            Height = 0
        };
        _source = new HwndSource(parameters);

        _nid = new NativeMethods.NOTIFYICONDATAW
        {
            cbSize = (uint)Marshal.SizeOf<NativeMethods.NOTIFYICONDATAW>(),
            hWnd = _source.Handle,
            uID = 1,
            uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage = (uint)CallbackMessage,
            hIcon = hIcon,
            szTip = "MMChecker"
        };
        NativeMethods.Shell_NotifyIconW(NIM_ADD, ref _nid);

        _source.AddHook(Hook);
    }

    /// <summary>Всплывающая подсказка при наведении на значок.</summary>
    public string Text
    {
        set
        {
            if (_disposed) return;
            _nid.szTip = Truncate(value ?? "", 127);
            var data = _nid;
            data.uFlags = NIF_TIP;
            NativeMethods.Shell_NotifyIconW(NIM_MODIFY, ref data);
        }
    }

    /// <summary>Всплывающее уведомление (balloon) от значка в трее.</summary>
    public void ShowBalloon(string title, string text, int durationMs)
    {
        if (_disposed) return;
        try
        {
            var data = _nid;
            data.uFlags = NIF_INFO;
            data.szInfoTitle = Truncate(title ?? "", 63);
            data.szInfo = Truncate(text ?? "", 255);
            data.uTimeoutOrVersion = (uint)Math.Max(durationMs, 0);
            data.dwInfoFlags = NIIF_INFO;
            NativeMethods.Shell_NotifyIconW(NIM_MODIFY, ref data);
        }
        catch
        {
            // Уведомление не критично — глотаем ошибки оболочки.
        }
    }

    private IntPtr Hook(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == CallbackMessage)
        {
            // lParam содержит сообщение мыши от значка в трее.
            switch (lParam.ToInt32())
            {
                case WmLButtonDblClk:
                    OpenRequested?.Invoke();
                    handled = true;
                    break;
                case WmRButtonUp:
                    ShowContextMenu(hwnd);
                    handled = true;
                    break;
            }
        }
        return IntPtr.Zero;
    }

    private void ShowContextMenu(IntPtr hwnd)
    {
        NativeMethods.SetForegroundWindow(hwnd);

        IntPtr menu = NativeMethods.CreatePopupMenu();
        if (menu == IntPtr.Zero) return;
        try
        {
            NativeMethods.AppendMenuW(menu, MfString, new UIntPtr((uint)IdmOpen), "Открыть MMChecker");
            NativeMethods.AppendMenuW(menu, MfSeparator, UIntPtr.Zero, null);
            NativeMethods.AppendMenuW(menu, MfString, new UIntPtr((uint)IdmExit), "Выход");

            if (!NativeMethods.GetCursorPos(out var pt)) return;
            int cmd = NativeMethods.TrackPopupMenuEx(menu, TpmReturnCmd | TpmRightButton, pt.X, pt.Y, hwnd, IntPtr.Zero);
            switch (cmd)
            {
                case IdmOpen: OpenRequested?.Invoke(); break;
                case IdmExit: ExitRequested?.Invoke(); break;
            }
        }
        finally
        {
            NativeMethods.DestroyMenu(menu);
        }
    }

    private static string Truncate(string value, int max) => value.Length <= max ? value : value[..max];

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;

        try
        {
            var data = _nid;
            NativeMethods.Shell_NotifyIconW(NIM_DELETE, ref data);
        }
        catch
        {
            // значок мог быть уже удалён — не критично
        }

        if (_hIcon != IntPtr.Zero) NativeMethods.DestroyIcon(_hIcon);
    }
}