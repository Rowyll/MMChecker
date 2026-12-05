using System.Media;

namespace LocalGameNotifier;

/// <summary>Показывает уведомления через значок в системном трее и проигрывает звук.</summary>
public class Notifier
{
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
            try
            {
                SystemSounds.Exclamation.Play();
            }
            catch
            {
                // звук недоступен — пропускаем
            }
        }
    }
}