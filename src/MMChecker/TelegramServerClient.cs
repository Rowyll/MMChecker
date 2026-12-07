using System.Net.Http;
using System.Text.Json;

namespace MMChecker;

/// <summary>
/// Клиент центрального сервера (Cloudflare Worker). Сервер хранит связку
/// «номер подключения → chat_id» для всех пользователей и отправляет
/// уведомления через общего бота — поэтому приложению не нужен токен бота.
/// </summary>
public static class TelegramServerClient
{
    // Единый таймаут всех запросов к серверу (задаётся и здесь, и через CancellationToken пользователя).
    private const int RequestTimeoutSeconds = 15;
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(RequestTimeoutSeconds) };

    // Алфавит новых кодов подключения (совпадает с сервером): заглавные латинские
    // без I/L/O и цифры без 0/1. Новый код — 12 символов (~60 бит энтропии),
    // старый формат (6 символов [A-Z0-9]) поддерживается для совместимости.
    private const string CodeAlphabet = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";

    /// <summary>Проверяет формат кода подключения: новый (12 символов) или унаследованный (6 символов).</summary>
    public static bool IsValidConnectionCode(string code)
    {
        if (string.IsNullOrEmpty(code)) return false;
        if (code.Length == 6)
        {
            foreach (var c in code)
                if (!((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9'))) return false;
            return true;
        }
        if (code.Length == 12)
        {
            foreach (var c in code)
                if (CodeAlphabet.IndexOf(c) < 0) return false;
            return true;
        }
        return false;
    }

    /// <summary>
    /// Разрешённый URL сервера из настроек (с HTTPS-защитой). Публичная обёртка —
    /// нужна UpdateChecker'у для фолбэка обновлений через сервер.
    /// </summary>
    public static string ResolveServerUrl(AppSettings? settings) => ServerUrl(settings ?? new AppSettings());

    private static string ServerUrl(AppSettings settings)
    {
        var url = !string.IsNullOrWhiteSpace(settings.ServerUrl) ? settings.ServerUrl : ServerConfig.DefaultUrl;
        url = url.TrimEnd('/');
        // Защита от подмены: учётные данные отправляются только по HTTPS
        // (исключение — локальная разработка на http://localhost).
        bool isLocal = url.StartsWith("http://localhost", StringComparison.OrdinalIgnoreCase)
                    || url.StartsWith("http://127.0.0.1", StringComparison.OrdinalIgnoreCase);
        if (!url.StartsWith("https://", StringComparison.OrdinalIgnoreCase) && !isLocal)
            return string.Empty; // сервер считается ненастроенным — запросы не уходят
        return url;
    }

    /// <summary>Результат проверки кода подключения на сервере.</summary>
    public enum LinkCheck { Linked, NotLinked, Unreachable }

    /// <summary>Проверяет на сервере, привязан ли код подключения к пользователю. Тихо, без уведомлений в Telegram.</summary>
    public static async Task<LinkCheck> CheckLinkAsync(AppSettings settings, string code, CancellationToken ct = default)
    {
        var server = ServerUrl(settings);
        if (server.Length == 0 || string.IsNullOrWhiteSpace(code))
            return LinkCheck.Unreachable;

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, $"{server}/status?code={Uri.EscapeDataString(code)}");
            request.Headers.Add("X-App-Secret", ServerConfig.AppSecret);

            using var response = await Http.SendAsync(request, ct);
            if (!response.IsSuccessStatusCode)
                return LinkCheck.Unreachable;

            using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync(ct));
            bool linked = doc.RootElement.TryGetProperty("linked", out var el) && el.GetBoolean();
            return linked ? LinkCheck.Linked : LinkCheck.NotLinked;
        }
        catch
        {
            // Сеть недоступна, таймаут или отмена — для пользователя это одно и то же: сервер не ответил.
            return LinkCheck.Unreachable;
        }
    }

    /// <summary>Проверяет код подключения с человекочитаемым сообщением для интерфейса.</summary>
    public static async Task<(bool Ok, string Message)> CheckCodeAsync(AppSettings settings, string code, CancellationToken ct = default)
    {
        var server = ServerUrl(settings);
        if (server.Length == 0)
            return (false, "Сервер не настроен: укажите URL центрального сервера в настройках.");

        var check = await CheckLinkAsync(settings, code, ct);
        return check switch
        {
            LinkCheck.Linked => (true, ""),
            LinkCheck.NotLinked => (false, "Код не найден на сервере. Убедитесь, что вы отправили боту сообщение и ввели актуальный код."),
            _ => (false, $"Сервер не ответил за {RequestTimeoutSeconds} секунд. Проверьте подключение к интернету и попробуйте ещё раз.")
        };
    }

    /// <summary>Отправляет текст в Telegram пользователю по его номеру подключения. При сетевой ошибке делает одну повторную попытку.</summary>
    public static async Task<(bool Ok, string Message)> NotifyAsync(AppSettings settings, string text, CancellationToken ct = default)
    {
        var server = ServerUrl(settings);
        if (server.Length == 0)
            return (false, "Сервер не настроен: укажите URL центрального сервера в настройках.");
        if (string.IsNullOrWhiteSpace(settings.LinkedCode))
            return (false, "Telegram не подключён: отправьте боту сообщение и введите полученный номер в настройках.");

        Exception? lastError = null;
        for (int attempt = 1; attempt <= 2; attempt++)
        {
            try
            {
                using var request = new HttpRequestMessage(HttpMethod.Post, $"{server}/notify");
                request.Headers.Add("X-App-Secret", ServerConfig.AppSecret);
                request.Content = new StringContent(
                    JsonSerializer.Serialize(new { code = settings.LinkedCode, text }),
                    System.Text.Encoding.UTF8, "application/json");

                using var response = await Http.SendAsync(request, ct);
                if (response.StatusCode == System.Net.HttpStatusCode.NotFound)
                    return (false, "Номер подключения не найден на сервере. Переведите боту сообщение, чтобы получить номер, и подключитесь заново.");
                if (!response.IsSuccessStatusCode)
                    return (false, $"Сервер ответил ошибкой: {(int)response.StatusCode}.");

                return (true, "");
            }
            catch (OperationCanceledException) when (ct.IsCancellationRequested)
            {
                // Отмена от пользователя — повторять бессмысленно.
                return (false, $"Сервер не ответил за {RequestTimeoutSeconds} секунд. Проверьте подключение к интернету и попробуйте ещё раз.");
            }
            catch (Exception ex)
            {
                lastError = ex;
                // Единственная повторная попытка — только при сетевой ошибке.
                if (attempt == 1) continue;
            }
        }

        return (false, $"Сервер недоступен: {lastError?.Message}");
    }
}