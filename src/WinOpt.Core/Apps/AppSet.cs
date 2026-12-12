using System.Text.Json;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Apps;

/// <summary>"Uygulama listemi disa/ice aktar". Kendi formatimiz + winget export JSON'unu da okur.</summary>
public static class AppSetStore
{
    /// <summary>Kurulu paketlerden liste olusturur: katalogdakiler kimlikle, (includeOthers ise) digerleri paket olarak.</summary>
    public static AppSetFile FromInstalled(AppCatalog catalog, IReadOnlyDictionary<string, InstalledPackage> installed, bool includeOthers)
    {
        var set = new AppSetFile();
        foreach (var p in installed.Values.OrderBy(p => p.Id, StringComparer.OrdinalIgnoreCase))
        {
            var app = catalog.FindByPackage(p.Id);
            if (app is not null) set.Apps.Add(app.Id);
            else if (includeOthers) set.Packages.Add(new PackageRef(p.Id, p.Source ?? PackageRef.WingetSource));
        }
        return set;
    }

    public static void Save(AppSetFile set, string path)
    {
        var dir = Path.GetDirectoryName(Path.GetFullPath(path));
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        File.WriteAllText(path, JsonSerializer.Serialize(set, CatalogJson.Options));
    }

    public static AppSetFile Load(string path)
    {
        var text = File.ReadAllText(path);
        using (var doc = JsonDocument.Parse(text, new JsonDocumentOptions { CommentHandling = JsonCommentHandling.Skip, AllowTrailingCommas = true }))
        {
            // winget export formati: { "Sources": [ { "SourceDetails": {...}, "Packages": [...] } ] }
            if (doc.RootElement.TryGetProperty("Sources", out _))
            {
                var set = new AppSetFile();
                foreach (var p in WingetClient.ParseExport(text).Values)
                    set.Packages.Add(new PackageRef(p.Id, p.Source ?? PackageRef.WingetSource));
                return set;
            }
        }
        var s = JsonSerializer.Deserialize<AppSetFile>(text, CatalogJson.Options) ?? throw new InvalidDataException("boş dosya");
        if (s.Format != AppSetFile.CurrentFormat) throw new InvalidDataException($"Desteklenmeyen format: {s.Format}");
        return s;
    }

    /// <summary>Listeyi is kuyruguna cevirir. Katalogda karsiligi olan paketler katalog girisine baglanir.</summary>
    public static (List<AppJob> Jobs, List<string> Unknown) ToJobs(AppSetFile set, AppCatalog catalog)
    {
        var jobs = new List<AppJob>(); var unknown = new List<string>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var id in set.Apps)
        {
            if (!catalog.ById.TryGetValue(id, out var a)) { unknown.Add(id); continue; }
            if (seen.Add(a.Package?.Id ?? a.Id)) jobs.Add(AppJob.From(a));
        }
        foreach (var p in set.Packages)
        {
            var a = catalog.FindByPackage(p.Id);
            if (!seen.Add(p.Id)) continue;
            jobs.Add(a is not null ? AppJob.From(a) : AppJob.From(p));
        }
        return (jobs, unknown);
    }
}
