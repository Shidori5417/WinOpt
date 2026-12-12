using WinOpt.Core.Catalog;
using WinOpt.Core.Network;

namespace WinOpt.Cli;

/// <summary>winopt bench: DNS hiz testi + ping/jitter/kayip. Hicbir sey degistirmez.</summary>
internal static class BenchCli
{
    public static int Run(CatalogLoadResult load, Options o)
    {
        var candidates = NetworkBenchmark.Candidates(load.AllTweaks);
        using var cts = new CancellationTokenSource();
        Console.CancelKeyPress += (_, e) => { e.Cancel = true; cts.Cancel(); };

        Out.Info($"DNS hız testi: {candidates.Count} sunucu x {NetworkBenchmark.DefaultDomains.Length} alan adı x {o.Rounds} tur (ham UDP, Windows önbelleği ve hosts dosyası devre dışı)");
        BenchmarkReport r;
        try
        {
            r = NetworkBenchmark.Run(candidates, new BenchmarkOptions
            {
                Rounds = o.Rounds,
                Ping = !o.NoPing,
                Progress = m => Out.Dim("  " + m),
                Cancellation = cts.Token,
            });
        }
        catch (OperationCanceledException) { Out.Warn("İptal edildi."); return 130; }

        Console.WriteLine();
        if (r.Interception is { } ic)
        {
            if (ic.Intercepted) Out.Warn("DNS ELE GEÇİRME: " + ic.Detail);
            else Out.Dim("Ele geçirme testi: " + ic.Detail);
        }
        foreach (var v in r.VpnAdapters) Out.Warn($"Aktif VPN/tünel: {v}");

        Out.Header($"{"Sunucu",-26} {"IP",-16} {"Medyan",8} {"Soğuk",8} {"P90",8} {"En kötü",8} {"Hata",6}");
        foreach (var s in r.Dns.OrderBy(s => s.Median ?? double.MaxValue))
        {
            var line = $"{Out.Trunc(s.Server.Name, 26),-26} {s.Server.Address,-16} {Ms(s.Median),8} {Ms(s.ColdMedian),8} {Ms(s.P90),8} {Ms(s.Worst),8} {s.Failures,3}/{s.Attempts,-3}";
            if (s.FailureRate >= 0.10) Out.Error(line); else Console.WriteLine(line);
        }
        Out.Dim("Medyan: tüm turlar. Soğuk: ilk tur (sunucunun önbelleğinde olmayan adlar).");
        foreach (var dead in r.Dns.Where(s => s.Samples.Count == 0))
            Out.Warn($"{dead.Server.Address} hiç yanıt vermedi" +
                (dead.Unreachable ? $" ({dead.Attempts} denemeden sonra testten çıkarıldı)" : "") +
                (!dead.Server.IsCurrent ? "; bu sağlayıcıya erişim engelleniyor olabilir."
                 : r.VpnAdapters.Count > 0 ? "; VPN yerel ağdaki DNS'e erişimi engelliyor olabilir, bu sunucu şu an kullanılmıyor."
                 : "; bu sunucu çalışmıyor olabilir."));

        if (r.Recommendation is { } rec)
        {
            Console.WriteLine();
            if (rec.SpeedMatters && rec.TweakId is not null)
            {
                Out.Ok("Öneri: " + rec.Message);
                Out.Ok($"Uygulamak için (yönetici): winopt apply --only {rec.TweakId}");
            }
            else Out.Warn(rec.Message);
        }

        if (r.Pings.Count > 0)
        {
            Out.Header($"{"Ping hedefi",-32} {"Ort",7} {"Min",7} {"Max",7} {"Jitter",7} {"Kayıp",7}");
            foreach (var p in r.Pings)
            {
                if (p.Unreachable) Out.Error($"{p.Name,-32} yanıt yok ({p.Sent} paketten sonra bırakıldı; ping engellenmiş olabilir)");
                else Console.WriteLine($"{p.Name,-32} {Ms(p.Average),7} {Ms(p.Min),7} {Ms(p.Max),7} {p.Jitter,7:0.0} {p.LossPercent,6:0}%");
            }
            Out.Dim("Oyunda ani gecikme sıçramaları (bufferbloat) için asıl çözüm modemde SQM/Smart Queue ayarıdır; PC tarafında çözülemez.");
        }
        return 0;
    }

    private static string Ms(double? v) => v is null ? "-" : v.Value.ToString("0.0");
}
