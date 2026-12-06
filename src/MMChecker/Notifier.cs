using System.Runtime.InteropServices;

namespace MMChecker;

/// <summary>Показывает уведомления через значок в системном трее и проигрывает звук.</summary>
public class Notifier
{
    // Флаги PlaySound: асинхронно, по псевдониму системного звука, без звука-заглушки.
    private const uint SND_ASYNC = 0x0001;
    private const uint SND_ALIAS = 0x00010000;
    private const uint SND_NODEFAULT = 0x0002;

    [DllImport("winmm.dll", CharSet = CharSet.Unicode)]
    private static extern bool PlaySound(string? pszSound, IntPtr hmod, uint fdwSound);

    private readonly NotifyIcon _trayIcon;
    private readonly Func<bool> _isSoundEnabled;

    public Notifier(NotifyIcon trayIcon, Func<bool> isSoundEnabled)
    {
        _trayIcon = trayIcon;
        _isSoundEnabled = isSoundEnabled;
    }

    public void Show(string title, string text, int durationMs = 6000)
    {
        try
        {
            _trayIcon.ShowBalloonTip(durationMs, title, text, ToolTipIcon.Info);
        }
        catch
        {
            // значок мог быть уже уничтожен — уведомление не критично
        }

        if (_isSoundEnabled())
        {
            TryPlayExclamationAsync();
        }
    }

    /// <summary>
    /// Проигрывает системный звук «восклицание» асинхронно (SND_ASYNC),
    /// чтобы не блокировать UI-поток — SystemSounds.Play() синхронный и
    /// подвешивает интерфейс на время воспроизведения.
    /// </summary>
    private static void TryPlayExclamationAsync()
    {
        try
        {
            PlaySound("SystemExclamation", IntPtr.Zero, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
        }
        catch
        {
            // звук недоступен — пропускаем
        }
    }
}