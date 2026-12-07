using System.IO;
using System.Text.Json;

namespace MMChecker;

/// <summary>Одна запись истории событий: время, игра, результат отправки уведомления.</summary>
public class EventRecord
{
    public DateTime Time { get; set; }
    public string Game { get; set; } = "";
    /// <summary>"отправлено" или текст ошибки отправки.</summary>
    public string Result { get; set; } = "";
}

/// <summary>
/// История последних событий о матчах (B3): хранится в памяти и в
/// %APPDATA%\MMChecker\events.json, не более 100 записей (старшие отбрасываются).
/// </summary>
public static class EventStore
{
    private const int MaxEntries = 100;

    private static string FilePath => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "MMChecker", "events.json");

    private static readonly List<EventRecord> _entries = Load();

    /// <summary>Записи истории, свежие сверху.</summary>
    public static IReadOnlyList<EventRecord> Entries => _entries;

    public static void Add(string game, bool sent, string? error)
    {
        _entries.Insert(0, new EventRecord
        {
            Time = DateTime.Now,
            Game = game,
            Result = sent ? "отправлено" : (string.IsNullOrWhiteSpace(error) ? "ошибка отправки" : error),
        });
        if (_entries.Count > MaxEntries) _entries.RemoveRange(MaxEntries, _entries.Count - MaxEntries);
        Save();
    }

    private static List<EventRecord> Load()
    {
        try
        {
            if (File.Exists(FilePath))
            {
                var entries = JsonSerializer.Deserialize<List<EventRecord>>(File.ReadAllText(FilePath));
                if (entries != null) return entries.Take(MaxEntries).ToList();
            }
        }
        catch
        {
            // повреждённый файл — начинаем историю заново
        }
        return new List<EventRecord>();
    }

    private static void Save()
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(FilePath)!);
            File.WriteAllText(FilePath,
                JsonSerializer.Serialize(_entries, new JsonSerializerOptions { WriteIndented = false }));
        }
        catch
        {
            // история не критична для работы приложения
        }
    }
}