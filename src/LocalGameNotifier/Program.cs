using System.Threading;

namespace LocalGameNotifier;

internal static class Program
{
    private const string MutexName = "LocalGameNotifier.SingleInstance";

    [STAThread]
    private static void Main()
    {
        // Только один экземпляр приложения.
        using var mutex = new Mutex(true, MutexName, out bool createdNew);
        if (!createdNew) return;

        // Корректная идентификация уведомлений Windows.
        NativeMethods.SetCurrentProcessExplicitAppUserModelID("LocalGameNotifier.App");

        Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);

        var settings = SettingsStore.Load();

        // Держим запись автозапуска в реестре актуальной (путь мог измениться).
        AutostartManager.Apply(settings);

        Application.Run(new MainForm(settings));
    }
}