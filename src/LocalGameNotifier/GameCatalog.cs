using System.IO;
using System.Text.Json;

namespace LocalGameNotifier;

/// <summary>Запись списка игр: отображаемое имя и имя процесса.</summary>
public class GameEntry
{
    public string Name { get; set; } = "";
    public string Process { get; set; } = "";
}

/// <summary>
/// Список отслеживаемых игр хранится в games.json (%APPDATA%\LocalGameNotifier).
/// Пользователь не выбирает игры вручную — приложение само определяет их по этому списку.
/// </summary>
public static class GameCatalog
{
    private static string FilePath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "LocalGameNotifier", "games.json");

    public static List<GameEntry> Load()
    {
        try
        {
            if (!File.Exists(FilePath))
            {
                var defaults = DefaultGames();
                Save(defaults);
                return defaults;
            }

            var games = JsonSerializer.Deserialize<List<GameEntry>>(File.ReadAllText(FilePath));
            if (games != null && games.Count > 0 && games.All(g => !string.IsNullOrWhiteSpace(g.Process)))
                return games;
        }
        catch
        {
            // повреждённый файл — используем список по умолчанию
        }

        return DefaultGames();
    }

    public static void Save(List<GameEntry> games)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            File.WriteAllText(FilePath,
                JsonSerializer.Serialize(games, new JsonSerializerOptions { WriteIndented = true }));
        }
        catch
        {
            // не критично для работы приложения
        }
    }

    private static List<GameEntry> DefaultGames() => new()
    {
        new GameEntry { Name = "Deadlock", Process = "deadlock" }
    };
}