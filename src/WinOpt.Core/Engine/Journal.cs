using System.Text.Json;
using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Engine;

/// <summary>
/// Uygulanan her eylemin onceki durumu. Geri alma YALNIZCA bu dosyayla yapilir (katalogdan bagimsiz).
/// Her adimda diske yazilir: islem yarida kesilse bile o ana kadar yapilanlar geri alinabilir.
/// </summary>
public sealed class JournalFile
{
    public int Format { get; set; } = 1;
    public DateTimeOffset CreatedAt { get; set; } = DateTimeOffset.Now;
    public string Label { get; set; } = "";
    public string WindowsBuild { get; set; } = "";
    public string User { get; set; } = Environment.UserName;
    public List<JournalEntry> Entries { get; set; } = new();
}

public sealed class JournalEntry
{
    public string TweakId { get; set; } = "";
    public string Key { get; set; } = "";
    public string Label { get; set; } = "";
    public string Refresh { get; set; } = "none";
    public JsonObject Action { get; set; } = new();
    public JsonNode? Before { get; set; }
    public bool Verified { get; set; }
    public DateTimeOffset AppliedAt { get; set; } = DateTimeOffset.Now;
}

public sealed class JournalStore
{
    public string Directory { get; }

    public JournalStore(string? directory = null)
    {
        Directory = directory ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "WinOpt", "journals");
    }

    public string NewPath(string label)
    {
        System.IO.Directory.CreateDirectory(Directory);
        var safe = string.Concat(label.Select(c => char.IsLetterOrDigit(c) || c is '-' or '_' ? c : '_'));
        var path = Path.Combine(Directory, $"{safe}-{DateTime.Now:yyyyMMdd-HHmmss}.json");
        for (var i = 2; File.Exists(path); i++) path = Path.Combine(Directory, $"{safe}-{DateTime.Now:yyyyMMdd-HHmmss}-{i}.json");
        return path;
    }

    public void Save(string path, JournalFile journal)
    {
        var tmp = path + ".tmp";
        File.WriteAllText(tmp, JsonSerializer.Serialize(journal, CatalogJson.Options));
        File.Move(tmp, path, true);
    }

    public JournalFile Load(string path) =>
        JsonSerializer.Deserialize<JournalFile>(File.ReadAllText(path), CatalogJson.Options) ?? throw new InvalidDataException("Boş journal");

    /// <summary>Geri alinmamis journal'lar, en yeniden eskiye.</summary>
    public IEnumerable<FileInfo> ListActive(string? labelPrefix = null)
    {
        if (!System.IO.Directory.Exists(Directory)) return Enumerable.Empty<FileInfo>();
        return new DirectoryInfo(Directory).GetFiles("*.json")
            .Where(f => labelPrefix is null || f.Name.StartsWith(labelPrefix + "-", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(f => f.LastWriteTimeUtc);
    }

    public void MarkReverted(string path) => File.Move(path, path + ".reverted", true);
}
