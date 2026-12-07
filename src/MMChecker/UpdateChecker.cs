using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Reflection;
using System.Security.Cryptography;
using System.Text.Json;

namespace MMChecker;

/// <summary>Информация о новой версии, найденной в релизах GitHub.</summary>
public record UpdateInfo(string Tag, string ExeUrl, string ChecksumUrl);

/// <summary>Исключение: скачанный файл не совпал с контрольной суммой из релиза.</summary>
public class ChecksumMismatchException : InvalidOperationException
{
    public ChecksumMismatchException(string message) : base(message) { }
}

/// <summary>
/// Проверка обновлений через релизы GitHub-репозитория проекта.
/// Приложение сравнивает тег последнего релиза со своей версией и при наличии
/// новой версии скачивает свежий standalone-exe, заменяет текущий файл и перезапускается.
/// </summary>
public static class UpdateChecker
{
    private const string Owner = "Rowyll";
    private const string Repo = "MMChecker";

    // Единый таймаут сетевых запросов к GitHub.
    private const int RequestTimeoutSeconds = 15;
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(RequestTimeoutSeconds) };

    static UpdateChecker()
    {
        Http.DefaultRequestHeaders.UserAgent.ParseAdd("MMChecker-Updater");
    }

    /// <summary>Версия текущего приложения (из атрибута Version в csproj).</summary>
    public static Version CurrentVersion => Assembly.GetEntryAssembly()?.GetName().Version ?? new Version(0, 0, 0);

    /// <summary>Получает последний релиз с GitHub. Бросает исключение при ошибке сети или таймауте.</summary>
    public static async Task<UpdateInfo?> GetLatestAsync(CancellationToken ct = default)
    {
        using var response = await Http.GetAsync($"https://api.github.com/repos/{Owner}/{Repo}/releases/latest", ct);
        if (!response.IsSuccessStatusCode)
            throw new HttpRequestException($"GitHub API вернул {(int)response.StatusCode}");

        using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync());
        var root = doc.RootElement;
        string tag = root.TryGetProperty("tag_name", out var tagEl) ? tagEl.GetString() ?? "" : "";
        if (tag.Length == 0) return null;

        // Ищем ассет с exe — берём первый standalone-файл, подходящий по имени.
        // Если в релизе есть файл контрольных сумм (имя содержит "sha256"),
        // запоминаем его URL и проверяем скачанный exe перед установкой.
        string? exeUrl = null;
        string? checksumUrl = null;
        if (root.TryGetProperty("assets", out var assets) && assets.ValueKind == JsonValueKind.Array)
        {
            foreach (var asset in assets.EnumerateArray())
            {
                var name = asset.TryGetProperty("name", out var nameEl) ? nameEl.GetString() ?? "" : "";
                string? url = asset.TryGetProperty("browser_download_url", out var urlEl) ? urlEl.GetString() : null;
                if (exeUrl == null && name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
                {
                    exeUrl = url;
                }
                else if (checksumUrl == null && name.Contains("sha256", StringComparison.OrdinalIgnoreCase))
                {
                    checksumUrl = url;
                }
            }
        }

        return new UpdateInfo(tag, exeUrl ?? "", checksumUrl ?? "");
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

        // Контрольная сумма обязательна: если в релизе нет файла SHA256SUMS,
        // обновление отклоняается (fail-closed). Воркфлоу .github/workflows/release-checksums.yml
        // автоматически публикует SHA256SUMS.txt в каждом релизе.
        if (string.IsNullOrEmpty(info.ChecksumUrl))
            throw new ChecksumMismatchException("В релизе нет файла контрольных сумм (SHA256SUMS) — обновление отклонено в целях безопасности. Попробуйте позже или установите версию вручную с GitHub.");

        {
            string expectedText = await Http.GetStringAsync(info.ChecksumUrl);
            var match = System.Text.RegularExpressions.Regex.Match(expectedText, "[a-fA-F0-9]{64}");
            if (!match.Success)
                throw new ChecksumMismatchException("Не удалось найти контрольную сумму в файле релиза.");

            string expected = match.Value.ToLowerInvariant();
            string actual;
            using (var fs = File.OpenRead(newPath))
            {
                actual = Convert.ToHexString(SHA256.HashData(fs)).ToLowerInvariant();
            }
            if (!string.Equals(actual, expected, StringComparison.OrdinalIgnoreCase))
                throw new ChecksumMismatchException($"Контрольная сумма не совпадает (ожидалось {expected}). Обновление отменено.");
        }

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