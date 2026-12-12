using WinOpt.Core.Engine;
using WinOpt.Core.Catalog;
using WinOpt.Core.Handlers;

namespace WinOpt.Core.Platform;

public sealed record OptimizationScan(TweakDef[] Pending, string Summary)
{
    public static OptimizationScan Filter(IEnumerable<TweakStatus> audit, bool elevated)
    {
        var rows = audit.ToArray();
        var pending = rows.Where(s => s.State is TweakState.NotApplied or TweakState.Partial).ToArray();
        var actionable = pending.Where(s => s.Tweak.Risk is "safe" or "moderate" && (elevated || !s.RequiresAdmin))
            .OrderBy(s => s.Tweak.Risk != "safe").Select(s => s.Tweak).ToArray();
        var skipped = pending.Length - actionable.Length;
        return new(actionable, $"{actionable.Length} öneri • {rows.Count(s => s.State == TweakState.Applied)} zaten etkin" +
            $" • {rows.Count(s => s.State == TweakState.NotApplicable)} uyumsuz • {rows.Count(s => s.State == TweakState.Error)} okunamadı" +
            (skipped > 0 ? $" • {skipped} ayar yetki veya risk nedeniyle atlandı" : ""));
    }

    public static async Task<OptimizationScan> Read(Advice advice, TweakDef[] catalog, TweakEngine engine, bool elevated, CancellationToken token)
    {
        var settings = OptimizationProfiles.Resolve(catalog, advice.Profile.Ids);
        var scan = Filter(engine.Audit(settings), elevated);
        token.ThrowIfCancellationRequested();
        string startup;
        try
        {
            var apps = new StartupManager().Applications().Where(a => a.Mode == "enabled").ToArray();
            startup = $"Başlangıçta {apps.Length} etkin kayıt";
            if (apps.Length > 0) startup += " • " + string.Join(", ", apps.Take(3).Select(a => a.Title)) + (apps.Length > 3 ? "…" : "");
        }
        catch (Exception) { startup = "Başlangıç kayıtları okunamadı."; }
        string sample;
        try { sample = await ResourceReport.QuickSample(token); }
        catch (Exception ex) when (ex is not OperationCanceledException) { sample = "Süreç örneği alınamadı."; }
        return scan with { Summary = $"{startup}\n{sample}\n{scan.Summary}" };
    }
}
