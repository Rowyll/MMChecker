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
    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(20) };

    private static string ServerUrl(AppSettings settings)
    {
        var url = !string.IsNullOrWhiteSpace(settings.ServerUrl) ? settings.ServerUrl : ServerConfig.DefaultUrl;
        return url.TrimEnd('/');
    }

    /// <summary>Результат проверки кода подключения на сервере.</summary>
    public enum LinkCheck { Linked, NotLinked, Unreachable }

    /// <summary>Проверяет на сервере, привязан ли код подключения к пользователю. Тихо, без уведомлений в Telegram.</summary>
    public static async Task<LinkCheck> CheckLinkAsync(AppSettings settings, string code)
    {
        var server = ServerUrl(settings);
        if (server.Length == 0 || string.IsNullOrWhiteSpace(code))
            return LinkCheck.Unreachable;

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, $"{server}/status?code={Uri.EscapeDataString(code)}");
            request.Headers.Add("X-App-Secret", ServerConfig.AppSecret);

            using var response = await Http.SendAsync(request);
            if (!response.IsSuccessStatusCode)
                return LinkCheck.Unreachable;

            using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync());
            bool linked = doc.RootElement.TryGetProperty("linked", out var el) && el.GetBoolean();
            return linked ? LinkCheck.Linked : LinkCheck.NotLinked;
        }
        catch
        {
            return LinkCheck.Unreachable;
        }
    }

    /// <summary>Проверяет код подключения с человекочитаемым сообщением для интерфейса.</summary>
    public static async Task<(bool Ok, string Message)> CheckCodeAsync(AppSettings settings, string code)
    {
        var server = ServerUrl(settings);
        if (server.Length == 0)
            return (false, "Сервер не настроен: укажите URL центрального сервера в настройках.");

        var check = await CheckLinkAsync(settings, code);
        return check switch
        {
            LinkCheck.Linked => (true, ""),
            LinkCheck.NotLinked => (false, "Код не найден на сервере. Убедитесь, что вы отправили боту сообщение и ввели актуальный код."),
            _ => (false, "Сервер недоступен: проверьте подключение к интернету.")
        };
    }

    /// <summary>Отправляет текст в Telegram пользователю по его номеру подключения.</summary>
    public static async Task<(bool Ok, string Message)> NotifyAsync(AppSettings settings, string text)
    {
        var server = ServerUrl(settings);
        if (server.Length == 0)
            return (false, "Сервер не настроен: укажите URL центрального сервера в настройках.");
        if (string.IsNullOrWhiteSpace(settings.LinkedCode))
            return (false, "Telegram не подключён: отправьте боту сообщение и введите полученный номер в настройках.");

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Post, $"{server}/notify");
            request.Headers.Add("X-App-Secret", ServerConfig.AppSecret);
            request.Content = new StringContent(
                JsonSerializer.Serialize(new { code = settings.LinkedCode, text }),
                System.Text.Encoding.UTF8, "application/json");

            using var response = await Http.SendAsync(request);
            if (response.StatusCode == System.Net.HttpStatusCode.NotFound)
                return (false, "Номер подключения не найден на сервере. Переведите боту сообщение, чтобы получить номер, и подключитесь заново.");
            if (!response.IsSuccessStatusCode)
                return (false, $"Сервер ответил ошибкой: {(int)response.StatusCode}.");

            return (true, "");
        }
        catch (Exception ex)
        {
            return (false, $"Сервер недоступен: {ex.Message}");
        }
    }
}