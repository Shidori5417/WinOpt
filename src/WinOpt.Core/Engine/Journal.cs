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
    // Only Entries are pending. Keep completed snapshots for the archive, never replay them.
    public List<JournalEntry> RevertedEntries { get; set; } = new();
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
        return Path.Combine(Directory, $"{safe}-{DateTime.Now:yyyyMMdd-HHmmss}-{Guid.NewGuid():N}.json");
    }

    public void Save(string path, JournalFile journal)
    {
        var tmp = path + $".{Guid.NewGuid():N}.tmp";
        try
        {
            using (var stream = new FileStream(tmp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
            {
                JsonSerializer.Serialize(stream, journal, CatalogJson.Options);
                stream.Flush(flushToDisk: true);
            }
            File.Move(tmp, path, true);
        }
        finally { File.Delete(tmp); }
    }

    public JournalFile Load(string path)
    {
        var journal = JsonSerializer.Deserialize<JournalFile>(File.ReadAllText(path), CatalogJson.Options);
        if (journal is not { Format: 1, Entries: not null, RevertedEntries: not null } ||
            journal.Entries.Any(e => e?.Action == null))
            throw new InvalidDataException("Geri alma kaydı geçersiz veya sürümü desteklenmiyor.");
        return journal;
    }

    /// <summary>Geri alinmamis journal'lar, en yeniden eskiye.</summary>
    public IEnumerable<FileInfo> ListActive(string? labelPrefix = null)
    {
        if (!System.IO.Directory.Exists(Directory)) return Enumerable.Empty<FileInfo>();
        return new DirectoryInfo(Directory).GetFiles("*.json")
            .Where(f => labelPrefix is null || f.Name.StartsWith(labelPrefix + "-", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(f => f.LastWriteTimeUtc);
    }

    public void MarkReverted(string path)
    {
        var archive = path + ".reverted";
        if (File.Exists(archive)) archive = $"{path}.{Guid.NewGuid():N}.reverted";
        File.Move(path, archive);
    }
}
