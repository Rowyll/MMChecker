namespace LocalGameNotifier;

/// <summary>
/// Настройки центрального сервера (Cloudflare Worker), который хранит связку
/// «номер подключения → chat_id» и рассылает уведомления всем пользователям.
/// После развёртывания (server/deploy.sh) подставьте сюда реальный URL Worker.
/// </summary>
public static class ServerConfig
{
    /// <summary>Базовый URL центрального сервера. Пустая строка — сервер не настроен.</summary>
    public const string DefaultUrl = "https://local-game-notifier.artem-ibragimov04.workers.dev";

    /// <summary>Общий секрет для защиты эндпоинтов /status и /notify (совпадает с APP_SECRET в server/wrangler.toml).</summary>
    public const string AppSecret = "c11553048cc4464e3cc881d9a6ab42bec27580ede953d3fd";
}