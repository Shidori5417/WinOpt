using WinOpt.Core.Catalog;
using System.Text.Json;

namespace WinOpt.Core.Engine;

public sealed record OptimizationProfile(string Title, string Description, string[] Ids)
{
    public override string ToString() => Title;
}

public static class OptimizationProfiles
{
    public static readonly OptimizationProfile[] All =
    [
        new("Dengeli", "Dengeli güç planı ve daha az öneri.", ["power.plan.balanced", "tips.off", "suggestions.settings.off"]),
        new("Oyun", "Oyun Modu ve arka plan kaydı tercihleri.", ["gaming.mode.on", "gaming.backgroundrecording.off", "gaming.gamedvr.off"]),
        new("Rekabetçi oyun", "Arka plan kaydını ve fare ivmesini kapatır. FPS artışı garanti edilmez.", ["gaming.mode.on", "gaming.backgroundrecording.off", "gaming.gamedvr.off", "mouse.acceleration.off", "perf.minimize.off"]),
        new("Düşük donanım", "Animasyonları ve şeffaflığı azaltır.", ["perf.minimize.off", "perf.taskbar.off", "perf.drag.outline", "appearance.transparency.off", "widgets.off"]),
        new("Dizüstü", "Etkin güç planında pilde ekran ve uyku sürelerini kısaltır.", ["power.display.dc.5", "power.sleep.dc.10", "appearance.transparency.off"]),
        new("Gizlilik", "Çevrimiçi konuşma, yazma verileri ve kişiselleştirilmiş önerileri sınırlar.", ["speech.online.off", "typing.data.off", "tailored.off", "feedback.never", "recall.user.off"]),
        new("Geliştirici", "Dosya uzantılarını, gizli öğeleri ve uzun yolları etkinleştirir.", ["explorer.extensions.show", "explorer.hidden.show", "system.longpaths", "taskbar.endtask"]),
        new("Minimal Windows", "Araç takımları, ipuçları ve tanıtımları gizler. Uygulama kaldırmaz.", ["widgets.off", "tips.off", "welcome.off", "start.promos.off", "explorer.syncads.off", "suggestions.settings.off"]),
        new("Özel", "Katalogdan birlikte uygulanacak ayarları seçin.", [])
    ];

    public static OptimizationProfile Recommend(bool battery, double memoryGiB) =>
        battery ? All[4] : memoryGiB is > 0 and <= 8 ? All[3] : All[0];

    public static TweakDef[] Resolve(IEnumerable<TweakDef> catalog, IEnumerable<string> ids)
    {
        var lookup = catalog.ToDictionary(t => t.Id);
        var items = ids.Distinct().Select(id => lookup.TryGetValue(id, out var t) ? t :
            throw new InvalidDataException("Profilde bilinmeyen bir ayar var.")).ToArray();
        if (items.Length == 0) throw new InvalidDataException("En az bir ayar seçin.");
        if (items.Where(x => x.ExclusiveGroup != null).GroupBy(x => x.ExclusiveGroup).Any(g => g.Count() > 1))
            throw new InvalidDataException("Aynı gruptan yalnızca bir seçenek seçin.");
        var types = items.SelectMany(t => t.Actions).Select(a => J.Str(a, "type")).ToHashSet();
        if (types.Contains("powerPlan") && types.Contains("powerSetting"))
            throw new InvalidDataException("Güç planını ve süre ayarlarını ayrı uygulayın.");
        return items;
    }

    public static TweakDef[] Import(IEnumerable<TweakDef> catalog, string json)
    {
        var ids = JsonSerializer.Deserialize<string[]>(json);
        if (ids == null || ids.Any(string.IsNullOrWhiteSpace)) throw new InvalidDataException("Geçersiz profil.");
        return Resolve(catalog, ids);
    }
}
