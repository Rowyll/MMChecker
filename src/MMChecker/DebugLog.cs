using System.IO;
using System.Text;

namespace MMChecker;

/// <summary>
/// Простой файловый журнал для диагностики (%APPDATA%\MMChecker\debug.log).
/// Пишет строки с меткой времени; файл обрезается при превышении ~256 КБ.
/// </summary>
internal static class DebugLog
{
    private static readonly object Gate = new();
    private static readonly string Path_ = System.IO.Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "MMChecker", "debug.log");

    public static void Write(string message)
    {
        try
        {
            lock (Gate)
            {
                var dir = System.IO.Path.GetDirectoryName(Path_)!;
                if (!Directory.Exists(dir)) Directory.CreateDirectory(dir);

                // Обрезка: если файл больше 256 КБ — оставляем последнюю половину.
                try
                {
                    var fi = new FileInfo(Path_);
                    if (fi.Exists && fi.Length > 256 * 1024)
                    {
                        var all = File.ReadAllText(Path_);
                        File.WriteAllText(Path_, all[(all.Length / 2)..]);
                    }
                }
                catch { /* не критично */ }

                File.AppendAllText(Path_, $"{DateTime.Now:HH:mm:ss.fff} {message}{Environment.NewLine}", Encoding.UTF8);
            }
        }
        catch
        {
            // Журнал не должен ронять приложение.
        }
    }
}