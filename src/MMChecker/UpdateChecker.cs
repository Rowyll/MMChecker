using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Reflection;
using System.Text.Json;

namespace MMChecker;

/// <summary>Информация о новой версии, найденной в релизах GitHub.</summary>
public record UpdateInfo(string Tag, string ExeUrl);

/// <summary>
/// Проверка обновлений через релизы GitHub-репозитория проекта.
/// Приложение сравнивает тег последнего релиза со своей версией и при наличии
/// новой версии скачивает свежий standalone-exe, заменяет текущий файл и перезапускается.
/// </summary>
public static class UpdateChecker
{
    private const string Owner = "Rowyll";
    private const string Repo = "MMChecker";

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(20) };

    static UpdateChecker()
    {
        Http.DefaultRequestHeaders.UserAgent.ParseAdd("MMChecker-Updater");
    }

    /// <summary>Версия текущего приложения (из атрибута Version в csproj).</summary>
    public static Version CurrentVersion => Assembly.GetEntryAssembly()?.GetName().Version ?? new Version(0, 0, 0);

    /// <summary>Получает последний релиз с GitHub. Бросает исключение при ошибке сети.</summary>
    public static async Task<UpdateInfo?> GetLatestAsync()
    {
        using var response = await Http.GetAsync($"https://api.github.com/repos/{Owner}/{Repo}/releases/latest");
        if (!response.IsSuccessStatusCode)
            throw new HttpRequestException($"GitHub API вернул {(int)response.StatusCode}");

        using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync());
        var root = doc.RootElement;
        string tag = root.TryGetProperty("tag_name", out var tagEl) ? tagEl.GetString() ?? "" : "";
        if (tag.Length == 0) return null;

        // Ищем ассет с exe — берём первый standalone-файл, подходящий по имени.
        string? exeUrl = null;
        if (root.TryGetProperty("assets", out var assets) && assets.ValueKind == JsonValueKind.Array)
        {
            foreach (var asset in assets.EnumerateArray())
            {
                var name = asset.TryGetProperty("name", out var nameEl) ? nameEl.GetString() ?? "" : "";
                if (name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
                {
                    exeUrl = asset.TryGetProperty("browser_download_url", out var urlEl) ? urlEl.GetString() : null;
                    break;
                }
            }
        }

        return new UpdateInfo(tag, exeUrl ?? "");
    }

    /// <summary>Сравнение тега релиза («v1.2.0») с текущей версией приложения.</summary>
    public static bool IsNewer(string tag)
    {
        var clean = tag.TrimStart('v', 'V');
        // Отбрасываем возможный суффикс вида 1.2.0-beta
        int dash = clean.IndexOf('-');
        if (dash >= 0) clean = clean[..dash];
        return Version.TryParse(clean, out var v) && v > CurrentVersion;
    }

    /// <summary>
    /// Скачивает новый exe, заменяет текущий файл и запускает обновлённое приложение.
    /// Выполняется в фоне: переименовываем работающий exe (Windows это разрешает),
    /// копируем новый на его место и стартуем.
    /// </summary>
    public static async Task DownloadAndApplyAsync(UpdateInfo info)
    {
        string exePath = Environment.ProcessPath ?? throw new InvalidOperationException("Неизвестен путь к exe");
        string tempDir = Path.Combine(Path.GetTempPath(), "MMChecker-update");
        Directory.CreateDirectory(tempDir);
        string newPath = Path.Combine(tempDir, "MMChecker.exe");

        using (var response = await Http.GetAsync(info.ExeUrl, HttpCompletionOption.ResponseHeadersRead))
        {
            response.EnsureSuccessStatusCode();
            await using var fs = File.Create(newPath);
            await response.Content.CopyToAsync(fs);
        }

        if (new FileInfo(newPath).Length == 0)
            throw new InvalidOperationException("Скачанный файл пуст");

        // Заменяем текущий exe и перезапускаемся.
        string oldPath = exePath + ".old";
        if (File.Exists(oldPath)) File.Delete(oldPath);
        File.Move(exePath, oldPath);
        try
        {
            File.Copy(newPath, exePath);
        }
        catch
        {
            // не удалось заменить — откатываем старую версию обратно
            if (!File.Exists(exePath)) File.Move(oldPath, exePath);
            throw;
        }

        Process.Start(new ProcessStartInfo(exePath) { UseShellExecute = true });
        System.Windows.Application.Current.Shutdown();
    }
}