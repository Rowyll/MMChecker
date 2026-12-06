namespace MMChecker;

/// <summary>Показывает уведомления через значок в системном трее.</summary>
public class Notifier
{
    private readonly TrayIconNative _trayIcon;

    public Notifier(TrayIconNative trayIcon)
    {
        _trayIcon = trayIcon;
    }

    public void Show(string title, string text, int durationMs = 6000)
    {
        try
        {
            _trayIcon.ShowBalloon(title, text, durationMs);
        }
        catch
        {
            // значок мог быть уже уничтожен — уведомление не критично
        }
    }
}