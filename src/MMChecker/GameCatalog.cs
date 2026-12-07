using System.IO;
using System.Text.Json;

namespace MMChecker;

/// <summary>Запись списка игр: отображаемое имя и имя процесса (без расширения .exe).</summary>
public class GameEntry
{
    public string Name { get; set; } = "";
    public string Process { get; set; } = "";
}

/// <summary>
/// Список отслеживаемых игр. Источник по умолчанию — встроенный в приложение каталог
/// games.json (корень репозитория, схема { name, processes[] }): каждая игра разворачивается
/// в записи на каждый процесс. Если в %APPDATA%\MMChecker\games.json лежит непустой
/// пользовательский список старого формата ([{Name, Process}]) — он имеет приоритет.
/// Пользователь не выбирает игры вручную — приложение само определяет их по списку.
/// </summary>
public static class GameCatalog
{
    private const string EmbeddedResourceName = "mmchecker.games.json";

    private static string FilePath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "MMChecker", "games.json");

    public static List<GameEntry> Load()
    {
        // Пользовательский список в %APPDATA% (старый формат) — если есть и непустой, он приоритетнее.
        try
        {
            if (File.Exists(FilePath))
            {
                var games = JsonSerializer.Deserialize<List<GameEntry>>(File.ReadAllText(FilePath));
                if (games != null && games.Count > 0 && games.All(g => !string.IsNullOrWhiteSpace(g.Process)))
                {
                    DebugLog.Write($"GameCatalog: загружен пользовательский список ({games.Count} записей)");
                    return games;
                }
            }
        }
        catch
        {
            // повреждённый файл — используем встроенный каталог
        }

        var embedded = FromEmbeddedCatalog();
        if (embedded.Count > 0)
        {
            DebugLog.Write($"GameCatalog: загружен встроенный каталог ({embedded.Count} процессов)");
            return embedded;
        }

        // Встроенный ресурс недоступен (не должно случиться) — минимальный фолбэк.
        DebugLog.Write("GameCatalog: используется дефолтный список (Deadlock)");
        return DefaultGames();
    }

    /// <summary>
    /// Разворачивает встроенный каталог { games: [{ name, processes[] }] } в плоский список:
    /// по одной записи GameEntry на каждый процесс игры (имя процесса — без .exe,
    /// как требует Process.GetProcessesByName).
    /// </summary>
    private static List<GameEntry> FromEmbeddedCatalog()
    {
        try
        {
            using var stream = typeof(GameCatalog).Assembly.GetManifestResourceStream(EmbeddedResourceName);
            if (stream == null) return new List<GameEntry>();

            using var doc = JsonDocument.Parse(stream);
            var result = new List<GameEntry>();
            if (!doc.RootElement.TryGetProperty("games", out var games) || games.ValueKind != JsonValueKind.Array)
                return result;

            foreach (var game in games.EnumerateArray())
            {
                string name = game.TryGetProperty("name", out var n) ? n.GetString()?.Trim() ?? "" : "";
                if (!game.TryGetProperty("processes", out var procs) || procs.ValueKind != JsonValueKind.Array)
                    continue;

                foreach (var proc in procs.EnumerateArray())
                {
                    var process = StripExe(proc.GetString());
                    if (string.IsNullOrWhiteSpace(process)) continue;
                    result.Add(new GameEntry { Name = name, Process = process });
                }
            }
            return result;
        }
        catch
        {
            return new List<GameEntry>();
        }
    }

    /// <summary>Убирает расширение .exe (регистронезависимо) и пробелы по краям.</summary>
    private static string StripExe(string? process)
    {
        if (string.IsNullOrWhiteSpace(process)) return "";
        var trimmed = process.Trim();
        return trimmed.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? trimmed[..^4] : trimmed;
    }

    private static List<GameEntry> DefaultGames() => new()
    {
        new GameEntry { Name = "Deadlock", Process = "deadlock" }
    };
}