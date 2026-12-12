using System.Text.Json;
using System.Text.RegularExpressions;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Apps;

public sealed class AppCatalog
{
    public List<AppDef> Apps { get; } = new();
    public List<AppPreset> Presets { get; } = new();
    public List<string> Errors { get; } = new();
    public bool Ok => Errors.Count == 0;

    private Dictionary<string, AppDef>? _byId;
    public IReadOnlyDictionary<string, AppDef> ById => _byId ??= Apps.ToDictionary(a => a.Id, StringComparer.OrdinalIgnoreCase);

    /// <summary>Paket kimliginden (winget veya msstore) katalog girisini bulur.</summary>
    public AppDef? FindByPackage(string packageId) =>
        Apps.FirstOrDefault(a => string.Equals(a.Winget, packageId, StringComparison.OrdinalIgnoreCase)
                              || string.Equals(a.Msstore, packageId, StringComparison.OrdinalIgnoreCase));
}

/// <summary>catalogs/apps/*.json dosyalarini yukler ve dogrular.</summary>
public static partial class AppCatalogLoader
{
    private static readonly HashSet<string> Scopes = new(StringComparer.Ordinal) { "any", "machine", "user" };

    [GeneratedRegex(@"^[A-Za-z0-9][A-Za-z0-9._+\-]*$")] private static partial Regex WingetIdRx();
    [GeneratedRegex(@"^[A-Z0-9]{12}$")] private static partial Regex StoreIdRx();

    public static AppCatalog LoadDirectory(string directory)
    {
        var cat = new AppCatalog();
        if (!Directory.Exists(directory)) { cat.Errors.Add($"Uygulama katalog klasörü yok: {directory}"); return cat; }
        foreach (var file in Directory.GetFiles(directory, "*.json").OrderBy(f => f, StringComparer.OrdinalIgnoreCase))
        {
            try
            {
                var f = JsonSerializer.Deserialize<AppCatalogFile>(File.ReadAllText(file), CatalogJson.Options)
                        ?? throw new InvalidDataException("boş dosya");
                cat.Apps.AddRange(f.Apps);
                cat.Presets.AddRange(f.Presets);
            }
            catch (Exception ex) { cat.Errors.Add($"{Path.GetFileName(file)}: {ex.Message}"); }
        }
        Validate(cat);
        return cat;
    }

    public static void Validate(AppCatalog cat)
    {
        var e = cat.Errors;
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var seenPkg = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var a in cat.Apps)
        {
            var p = $"uygulama '{a.Id}'";
            if (string.IsNullOrWhiteSpace(a.Id)) { e.Add("kimliği olmayan uygulama"); continue; }
            if (!seen.Add(a.Id)) e.Add($"{p}: kimlik tekrar ediyor");
            if (string.IsNullOrWhiteSpace(a.Name)) e.Add($"{p}: name yok");
            if (string.IsNullOrWhiteSpace(a.Category)) e.Add($"{p}: category yok");
            if (a.Winget is not null && !WingetIdRx().IsMatch(a.Winget)) e.Add($"{p}: geçersiz winget kimliği '{a.Winget}'");
            if (a.Msstore is not null && !StoreIdRx().IsMatch(a.Msstore)) e.Add($"{p}: geçersiz msstore kimliği '{a.Msstore}'");
            if (a.Package is null && string.IsNullOrWhiteSpace(a.Homepage)) e.Add($"{p}: winget, msstore veya homepage'den biri gerekli");
            if (a.Scope is not null && !Scopes.Contains(a.Scope)) e.Add($"{p}: scope '{a.Scope}' geçersiz (any|machine|user)");
            if (a.Package is { } pkg)
            {
                if (seenPkg.TryGetValue(pkg.Id, out var other)) e.Add($"{p}: paket {pkg.Id} '{other}' ile aynı");
                else seenPkg[pkg.Id] = a.Id;
            }
        }
        var presetIds = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var pr in cat.Presets)
        {
            if (!presetIds.Add(pr.Id)) e.Add($"hazır paket '{pr.Id}': kimlik tekrar ediyor");
            foreach (var id in pr.Apps.Where(id => !seen.Contains(id)))
                e.Add($"hazır paket '{pr.Id}': bilinmeyen uygulama '{id}'");
            var byId = cat.Apps.GroupBy(a => a.Id, StringComparer.OrdinalIgnoreCase).ToDictionary(g => g.Key, g => g.First(), StringComparer.OrdinalIgnoreCase);
            foreach (var g in pr.Apps.Where(byId.ContainsKey).Select(id => byId[id]).Where(a => a.ExclusiveGroup is not null).GroupBy(a => a.ExclusiveGroup))
                if (g.Count() > 1) e.Add($"hazır paket '{pr.Id}': çelişen uygulamalar ({string.Join(", ", g.Select(a => a.Id))})");
        }
    }
}
