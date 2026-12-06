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
    }
}
