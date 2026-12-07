using WpfApplication = System.Windows.Application;

namespace MMChecker;

public partial class App : WpfApplication
{
    protected override void OnStartup(System.Windows.StartupEventArgs e)
    {
        // Программный рендеринг: интерфейс простой и в основном статичный,
        // поэтому аппаратное ускорение не нужно — оно экономит ~15–20 МБ памяти процесса.
        System.Windows.Media.RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        base.OnStartup(e);

        // Защита от нескольких экземпляров: если приложение уже запущено, второй процесс
        // не поднимает WMI-подписки, shell-хук и трей-иконку — лишь сигналит первому
        // показать окно и сразу завершается. Окно создаём вручную (без StartupUri),
        // чтобы точно не запускать его во втором экземпляре.
        if (!SingleInstance.TryBeginSingleInstance())
        {
            SingleInstance.SignalRunningInstance();
            Shutdown();
            return;
        }

        var window = new MainWindow();
        window.Show();
    }

    protected override void OnExit(System.Windows.ExitEventArgs e)
    {
        SingleInstance.Release();
        base.OnExit(e);
    }
}