using System.Text.Json;
using WinOpt.Core.Engine;

namespace WinOpt.Core.Catalog;

public sealed class CatalogLoadResult
{
    public List<CatalogFile> Catalogs { get; } = new();
    public List<string> Errors { get; } = new();
    public bool Ok => Errors.Count == 0;
    public IEnumerable<TweakDef> AllTweaks => Catalogs.SelectMany(c => c.Tweaks);
}

/// <summary>catalogs/*.json dosyalarini yukler ve dogrular (yanlis katalog sistemde hicbir sey calistirmadan reddedilir).</summary>
public static class CatalogLoader
{
    private static readonly string[] Risks = { "safe", "moderate", "caution" };
    private static readonly string[] Refreshes = { "none", "broadcast", "explorer", "signout", "reboot", "mouse", "adapter" };
    private static readonly string[] Conditions = { "hasWirelessAdapter", "hasPhysicalAdapter", "hasBattery" };

    public static CatalogLoadResult LoadDirectory(string directory, HandlerRegistry handlers)
    {
        var result = new CatalogLoadResult();
        if (!Directory.Exists(directory))
        {
            result.Errors.Add($"Katalog klasörü yok: {directory}");
            return result;
        }
        foreach (var file in Directory.GetFiles(directory, "*.json").OrderBy(f => f, StringComparer.OrdinalIgnoreCase))
        {
            try
            {
                var cat = JsonSerializer.Deserialize<CatalogFile>(File.ReadAllText(file), CatalogJson.Options)
                          ?? throw new JsonException("boş dosya");
                cat.SourcePath = file;
                if (string.IsNullOrEmpty(cat.Id)) cat.Id = Path.GetFileNameWithoutExtension(file);
                foreach (var t in cat.Tweaks) t.CatalogId = cat.Id;
                result.Catalogs.Add(cat);
            }
            catch (JsonException ex)
            {
                result.Errors.Add($"{Path.GetFileName(file)}: JSON hatası: {ex.Message}");
            }
        }
        Validate(result, handlers);
        return result;
    }

    public static void Validate(CatalogLoadResult result, HandlerRegistry handlers)
    {
        var seen = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var cat in result.Catalogs)
        {
            foreach (var t in cat.Tweaks)
            {
                var where = $"{cat.Id}/{(string.IsNullOrEmpty(t.Id) ? "?" : t.Id)}";
                if (string.IsNullOrWhiteSpace(t.Id)) result.Errors.Add($"{where}: id eksik");
                else if (!seen.TryAdd(t.Id, cat.Id)) result.Errors.Add($"{where}: id tekrar ediyor (ilk: {seen[t.Id]})");
                if (string.IsNullOrWhiteSpace(t.Title)) result.Errors.Add($"{where}: title eksik");
                if (string.IsNullOrWhiteSpace(t.Category)) result.Errors.Add($"{where}: category eksik");
                if (!Risks.Contains(t.Risk)) result.Errors.Add($"{where}: geçersiz risk '{t.Risk}'");
                if (!Refreshes.Contains(t.Refresh)) result.Errors.Add($"{where}: geçersiz refresh '{t.Refresh}'");
                foreach (var c in t.Conditions ?? new()) if (!Conditions.Contains(c)) result.Errors.Add($"{where}: bilinmeyen koşul '{c}'");
                if (t.Actions.Count == 0) result.Errors.Add($"{where}: actions boş");

                for (var i = 0; i < t.Actions.Count; i++)
                {
                    var a = t.Actions[i];
                    var type = J.Str(a, "type");
                    var h = handlers.Find(type);
                    if (h is null) { result.Errors.Add($"{where} eylem {i}: bilinmeyen tur '{type}'"); continue; }
                    var fe = J.Str(a, "forEach");
                    if (fe is not null && fe is not ("physicalAdapter" or "physicalAdapterUp"))
                        result.Errors.Add($"{where} eylem {i}: geçersiz forEach '{fe}'");
                    foreach (var e in h.Validate(a)) result.Errors.Add($"{where} eylem {i} ({type}): {e}");
                }
            }
        }

        // Ayni exclusiveGroup'ta en fazla bir varsayilan
        foreach (var g in result.AllTweaks.Where(t => t.ExclusiveGroup is not null).GroupBy(t => t.ExclusiveGroup!))
            if (g.Count(t => t.Default) > 1)
                result.Errors.Add($"exclusiveGroup '{g.Key}': birden fazla varsayılan ({string.Join(", ", g.Where(t => t.Default).Select(t => t.Id))})");
    }
}
