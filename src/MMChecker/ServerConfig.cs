namespace MMChecker;

/// <summary>
/// Настройки центрального сервера (Cloudflare Worker), который хранит связку
/// «номер подключения → chat_id» и рассылает уведомления всем пользователям.
/// После развёртывания (server/deploy.sh) подставьте сюда реальный URL Worker.
/// APP_SECRET должен совпадать со значением в server/secrets.env (файл не в git).
/// </summary>
public static class ServerConfig
{
    /// <summary>Базовый URL центрального сервера. Пустая строка — сервер не настроен.</summary>
    public const string DefaultUrl = "https://mmchecker.cm93ewxs.beer";

    /// <summary>Старые адреса сервера. Сохранённое в настройках значение мигрирует на DefaultUrl.</summary>
    public const string LegacyUrl = "https://local-game-notifier.artem-ibragimov04.workers.dev";

    /// <summary>Адрес в зоне workers.dev — заблокирован провайдерами в РФ; мигрирует на DefaultUrl.</summary>
    public const string WorkersDevUrl = "https://mmchecker.rowyll.workers.dev";

    /// <summary>Общий секрет для защиты эндпоинтов /status и /notify (совпадает с APP_SECRET в server/secrets.env).</summary>
    public const string AppSecret = "f2aa4989cf8f99bb80b49b09069313cde9fc442560e818a2aa9132ff4816ec35";
}