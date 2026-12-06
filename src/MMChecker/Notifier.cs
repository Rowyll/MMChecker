namespace MMChecker;

/// <summary>Показывает уведомления через значок в системном трее.</summary>
public class Notifier
{
    private readonly NotifyIcon _trayIcon;

    public Notifier(NotifyIcon trayIcon)
    {
        _trayIcon = trayIcon;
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
    }
}