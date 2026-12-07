using System.IO;
using System.Text.Json;

namespace MMChecker;

public class AppSettings
{
    public bool AutostartEnabled { get; set; } = false;
    public bool MinimizeToTray { get; set; } = true;

    /// <summary>Включено ли отслеживание игр из games.json.</summary>
    public bool TrackingEnabled { get; set; } = true;

    /// <summary>URL центрального сервера (Cloudflare Worker). Пустой — берётся ServerConfig.DefaultUrl.</summary>
    public string ServerUrl { get; set; } = ServerConfig.DefaultUrl;

    /// <summary>Уникальный номер подключения, выданный ботом (для отображения статуса).</summary>
    public string LinkedCode { get; set; } = "";

    /// <summary>Тег версии обновления, который пользователь выбрал скрывать («больше не предлагать»).</summary>
    public string SkippedUpdateTag { get; set; } = "";

    /// <summary>Не отправлять уведомление о матче, если окно игры сейчас в фокусе (по умолчанию выключено).</summary>
    public bool AutoPauseDuringGame { get; set; } = false;
}

public static class SettingsStore
{
    private const string DataFolder = "MMChecker";
    private const string LegacyDataFolder = "LocalGameNotifier";

    private static string AppData => Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);

    private static string FilePath => Path.Combine(AppData, DataFolder, "settings.json");

    /// <summary>Одноразовый перенос настроек из старой папки %APPDATA%\LocalGameNotifier в %APPDATA%\MMChecker.</summary>
    private static void MigrateFromLegacy()
    {
        try
        {
            var legacy = Path.Combine(AppData, LegacyDataFolder, "settings.json");
            if (!File.Exists(FilePath) && File.Exists(legacy))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
                File.Copy(legacy, FilePath);
            }
        }
        catch
        {
            // перенос не критичен — используем значения по умолчанию
        }
    }

    public static AppSettings Load()
    {
        try
        {
            MigrateFromLegacy();
            if (File.Exists(FilePath))
            {
                var settings = JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(FilePath)) ?? new AppSettings();
                // Старый адрес сервера (Worker удалён) — мигрируем на актуальный.
                if (IsLegacyServerUrl(settings.ServerUrl))
                {
                    settings.ServerUrl = ServerConfig.DefaultUrl;
                    Save(settings);
                }
                return settings;
            }
        }
        catch
        {
            // повреждённый файл настроек — используем значения по умолчанию
        }

        return new AppSettings();
    }

    private static bool IsLegacyServerUrl(string? url) =>
        !string.IsNullOrWhiteSpace(url) &&
        (url.Trim().TrimEnd('/').Equals(ServerConfig.LegacyUrl, StringComparison.OrdinalIgnoreCase)
        || url.Trim().TrimEnd('/').Equals(ServerConfig.WorkersDevUrl, StringComparison.OrdinalIgnoreCase));

    public static void Save(AppSettings settings)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            File.WriteAllText(FilePath,
                JsonSerializer.Serialize(settings, new JsonSerializerOptions { WriteIndented = true }));
        }
        catch
        {
            // не критично для работы приложения
        }
    }
}