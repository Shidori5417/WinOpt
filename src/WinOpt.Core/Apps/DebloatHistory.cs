using System.Text.Json;
using System.Text.Json.Serialization;

namespace WinOpt.Core.Apps;

public sealed record RemovalRecord(Guid Id, DateTimeOffset Time, string Title, string Family, string Version,
    string Profile, string Status, string? Error)
{
    [JsonIgnore] public Uri Store => new($"ms-windows-store://pdp/?PFN={Uri.EscapeDataString(Family)}");
    [JsonIgnore] public string Details => $"{Time.ToLocalTime():dd.MM.yyyy HH:mm} • {Profile} • {Version} • {Status}";
}

public sealed class DebloatHistory
{
    private readonly string _folder;
    public DebloatHistory() : this(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "WinOpt", "DebloatHistory")) { }
    internal DebloatHistory(string folder) => _folder = folder;

    internal void Save(RemovalRecord record)
    {
        Directory.CreateDirectory(_folder);
        var path = Path.Combine(_folder, $"{record.Id:N}.json");
        var temp = path + ".tmp";
        File.WriteAllText(temp, JsonSerializer.Serialize(record));
        File.Move(temp, path, overwrite: true);
    }

    public RemovalRecord[] Read(out int skipped)
    {
        skipped = 0;
        if (!Directory.Exists(_folder)) return [];
        var entries = new List<RemovalRecord>();
        foreach (var path in Directory.EnumerateFiles(_folder, "*.json"))
        {
            try
            {
                var record = JsonSerializer.Deserialize<RemovalRecord>(File.ReadAllText(path));
                if (record == null || record.Id == Guid.Empty || string.IsNullOrWhiteSpace(record.Family) ||
                    string.IsNullOrWhiteSpace(record.Title) || record.Time == default) skipped++;
                else entries.Add(record);
            }
            catch (Exception ex) when (ex is JsonException or IOException or UnauthorizedAccessException) { skipped++; }
        }
        return entries.OrderByDescending(e => e.Time).ToArray();
    }
}
