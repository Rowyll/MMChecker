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

    /// <summary>Проверяет на сервере, существует ли номер подключения пользователя.</summary>
    public static async Task<(bool Ok, string Message)> CheckCodeAsync(AppSettings settings, string code)
    {
        var server = ServerUrl(settings);
        if (server.Length == 0)
            return (false, "Сервер не настроен: укажите URL центрального сервера в настройках.");

        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, $"{server}/status?code={code}");
            request.Headers.Add("X-App-Secret", ServerConfig.AppSecret);

            using var response = await Http.SendAsync(request);
            if (response.StatusCode == System.Net.HttpStatusCode.Forbidden)
                return (false, "Сервер отклонил запрос: неверный общий секрет.");
            if (!response.IsSuccessStatusCode)
                return (false, $"Сервер ответил ошибкой: {(int)response.StatusCode}.");

            using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync());
            bool linked = doc.RootElement.TryGetProperty("linked", out var el) && el.GetBoolean();
            return linked
                ? (true, "")
                : (false, "Номер не найден. Убедитесь, что вы отправили боту сообщение и получили номер.");
        }
        catch (Exception ex)
        {
            return (false, $"Сервер недоступен: {ex.Message}");
        }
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