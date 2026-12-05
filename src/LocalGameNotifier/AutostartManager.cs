using Microsoft.Win32;

namespace LocalGameNotifier;

/// <summary>Управление автозапуском через ключ реестра HKCU\...\Run.</summary>
public static class AutostartManager
{
    private const string RunKeyPath = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string ValueName = "LocalGameNotifier";

    /// <summary>Приводит запись в реестре в соответствие с настройками и текущим путём к exe.</summary>
    public static void Apply(AppSettings settings)
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(RunKeyPath, writable: true);
            if (key == null) return;

            if (settings.AutostartEnabled)
            {
                string exePath = Environment.ProcessPath ?? Application.ExecutablePath;
                key.SetValue(ValueName, $"\"{exePath}\"");
            }
            else
            {
                key.DeleteValue(ValueName, throwOnMissingValue: false);
            }
        }
        catch
        {
            // отсутствие доступа к реестру не должно ломать приложение
        }
    }
}