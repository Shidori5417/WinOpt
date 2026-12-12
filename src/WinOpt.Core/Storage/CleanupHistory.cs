using System.Text.Json;

namespace WinOpt.Core.Storage;

public sealed record CleanupRecord(DateTimeOffset Time, int Days, string[] Groups, int Deleted, long Bytes, int Skipped)
{
    public override string ToString() =>
        $"{Time.ToLocalTime():dd.MM.yyyy HH:mm} • {Days} gün • {string.Join(", ", Groups)}\n{Deleted} silindi • {DiskCleanup.Size(Bytes)} • {Skipped} atlandı";
}

public sealed class CleanupHistory
{
    private readonly string _path;
    public CleanupHistory() : this(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)) { }
    internal CleanupHistory(string local) => _path = Path.Combine(local, "WinOpt", "CleanupHistory");

    internal void Save(CleanupRecord record)
    {
        Directory.CreateDirectory(_path);
        using var stream = File.Open(Path.Combine(_path, $"{Guid.NewGuid():N}.json"), FileMode.CreateNew, FileAccess.Write);
        JsonSerializer.Serialize(stream, record);
    }

    public CleanupRecord[] Read()
    {
        if (!Directory.Exists(_path)) return [];
        var records = new List<CleanupRecord>();
        foreach (var file in Directory.EnumerateFiles(_path, "*.json"))
        {
            try
            {
                var r = JsonSerializer.Deserialize<CleanupRecord>(File.ReadAllText(file));
                if (r is { Groups.Length: > 0, Deleted: >= 0, Bytes: >= 0, Skipped: >= 0 } && r.Time != default)
                    records.Add(r);
            }
            catch (Exception ex) when (ex is JsonException or IOException or UnauthorizedAccessException) { }
        }
        return records.OrderByDescending(r => r.Time).ToArray();
    }
}
