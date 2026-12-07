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

    // Таймаут прямой попытки достучаться до GitHub перед фолбэком на сервер обновлений.
    // Короче общего NetworkTimeout пользователя, чтобы фолбэк успел отработать.
    private const int DirectAttemptTimeoutSeconds = 8;

    // Отдельный клиент для скачивания большого exe (72 МБ) через прокси: без жёсткого
    // таймаута HttpClient — длительность загрузки ограничена внешним CTS в DownloadAndApplyAsync.
    private static readonly HttpClient DownloadHttp = new() { Timeout = System.Threading.Timeout.InfiniteTimeSpan };

    static UpdateChecker()
    {
        Http.DefaultRequestHeaders.UserAgent.ParseAdd("MMChecker-Updater");
        DownloadHttp.DefaultRequestHeaders.UserAgent.ParseAdd("MMChecker-Updater");
    }

    /// <summary>Версия текущего приложения (из атрибута Version в csproj).</summary>
    public static Version CurrentVersion => Assembly.GetEntryAssembly()?.GetName().Version ?? new Version(0, 0, 0);

    /// <summary>
    /// Получает последний релиз. Сначала — напрямую с GitHub; при сетевой ошибке или таймауте
    /// (провайдеры РФ без VPN блокируют api.github.com) — через центральный сервер ({ServerUrl}/update/latest),
    /// который проксирует метаданные релиза и скачивание ассетов. Бросает исключение, если недоступны оба источника.
    /// </summary>
    public static async Task<UpdateInfo?> GetLatestAsync(AppSettings? settings = null, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();

        try
        {
            // Прямой запрос к GitHub — со своим коротким таймаутом, независимым от пользовательского,
            // чтобы фолбэк на сервер успел отработать даже при «висящем» соединении.
            using var directCts = new CancellationTokenSource(TimeSpan.FromSeconds(DirectAttemptTimeoutSeconds));
            using var linked = CancellationTokenSource.CreateLinkedTokenSource(ct, directCts.Token);
            return await GetLatestFromGitHubAsync(linked.Token);
        }
        catch (Exception ex) when (!ct.IsCancellationRequested)
        {
            DebugLog.Write($"Update: прямой запрос к GitHub не удался ({ex.GetType().Name}: {ex.Message}) — иду через сервер обновлений");
        }

        var serverUrl = TelegramServerClient.ResolveServerUrl(settings ?? new AppSettings());
        if (serverUrl.Length == 0)
            throw new HttpRequestException("GitHub недоступен, а сервер обновлений не настроен");

        return await GetLatestViaServerAsync(serverUrl, ct);
    }

    /// <summary>Получает последний релиз напрямую с GitHub API.</summary>
    private static async Task<UpdateInfo?> GetLatestFromGitHubAsync(CancellationToken ct)
    {
        using var response = await Http.GetAsync($"https://api.github.com/repos/{Owner}/{Repo}/releases/latest", ct);
        if (!response.IsSuccessStatusCode)
            throw new HttpRequestException($"GitHub API вернул {(int)response.StatusCode}");

        using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync());
        return ParseRelease(doc.RootElement, "browser_download_url");
    }

    /// <summary>
    /// Получает последний релиз через центральный сервер (GET {serverUrl}/update/latest).
    /// Сервер отдаёт { ok, tag, assets: [{ name, url }] }, где url уже указывает на прокси воркера.
    /// </summary>
    private static async Task<UpdateInfo?> GetLatestViaServerAsync(string serverUrl, CancellationToken ct)
    {
        using var response = await Http.GetAsync($"{serverUrl}/update/latest", ct);
        if (!response.IsSuccessStatusCode)
            throw new HttpRequestException($"Сервер обновлений вернул {(int)response.StatusCode}");

        using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync());
        var root = doc.RootElement;
        bool ok = root.TryGetProperty("ok", out var okEl) && okEl.ValueKind == JsonValueKind.True;
        if (!ok) throw new HttpRequestException("Сервер обновлений вернул ошибку");

        // Формат сервера: { tag, assets: [{ name, url }] } — URLs уже указывают на прокси воркера.
        string tag = root.TryGetProperty("tag", out var tagEl) ? tagEl.GetString() ?? "" : "";
        if (tag.Length == 0) return null;

        var (exeUrl, checksumUrl) = PickAssets(root, "url");
        return new UpdateInfo(tag, exeUrl ?? "", checksumUrl ?? "");
    }

    /// <summary>Разбирает ответ GitHub API в UpdateInfo.</summary>
    private static UpdateInfo? ParseRelease(JsonElement root, string urlPropertyName)
    {
        string tag = root.TryGetProperty("tag_name", out var tagEl) ? tagEl.GetString() ?? "" : "";
        if (tag.Length == 0) return null;

        var (exeUrl, checksumUrl) = PickAssets(root, urlPropertyName);
        return new UpdateInfo(tag, exeUrl ?? "", checksumUrl ?? "");
    }

    /// <summary>
    /// Ищем ассет с exe — берём первый standalone-файл, подходящий по имени.
    /// Если в релизе есть файл контрольных сумм (имя содержит "sha256"),
    /// запоминаем его URL и проверяем скачанный exe перед установкой (fail-closed).
    /// </summary>
    private static (string? ExeUrl, string? ChecksumUrl) PickAssets(JsonElement root, string urlPropertyName)
    {
        string? exeUrl = null;
        string? checksumUrl = null;
        if (root.TryGetProperty("assets", out var assets) && assets.ValueKind == JsonValueKind.Array)
        {
            foreach (var asset in assets.EnumerateArray())
            {
                var name = asset.TryGetProperty("name", out var nameEl) ? nameEl.GetString() ?? "" : "";
                string? url = asset.TryGetProperty(urlPropertyName, out var urlEl) ? urlEl.GetString() : null;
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
        return (exeUrl, checksumUrl);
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

        // Скачивание большого файла: без таймаута HttpClient, вместо него внешний CTS (5 минут).
        // URL может указывать как на GitHub, так и на прокси воркера — логика не зависит от источника.
        using var downloadCts = new CancellationTokenSource(TimeSpan.FromMinutes(5));
        using (var response = await DownloadHttp.GetAsync(info.ExeUrl, HttpCompletionOption.ResponseHeadersRead, downloadCts.Token))
        {
            response.EnsureSuccessStatusCode();
            await using var fs = File.Create(newPath);
            await response.Content.CopyToAsync(fs, downloadCts.Token);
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