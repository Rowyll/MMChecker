using System.IO;
using System.Text.Json;

namespace MMChecker;

public class AppSettings
{
    public bool AutostartEnabled { get; set; } = false;
    public bool MinimizeToTray { get; set; } = true;
    public bool SoundEnabled { get; set; } = true;

    /// <summary>Включено ли отслеживание игр из games.json.</summary>
    public bool TrackingEnabled { get; set; } = true;

    /// <summary>URL центрального сервера (Cloudflare Worker). Пустой — берётся ServerConfig.DefaultUrl.</summary>
    public string ServerUrl { get; set; } = ServerConfig.DefaultUrl;

    /// <summary>Уникальный номер подключения, выданный ботом (для отображения статуса).</summary>
    public string LinkedCode { get; set; } = "";

    /// <summary>Тег версии обновления, который пользователь выбрал скрывать («больше не предлагать»).</summary>
    public string SkippedUpdateTag { get; set; } = "";
}

public static class SettingsStore
{
    private static string FilePath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "LocalGameNotifier", "settings.json");

    public static AppSettings Load()
    {
        try
        {
            if (File.Exists(FilePath))
                return JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(FilePath)) ?? new AppSettings();
        }
        catch
        {
            // повреждённый файл настроек — используем значения по умолчанию
        }

        return new AppSettings();
    }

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