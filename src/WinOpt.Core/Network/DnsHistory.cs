using System.Text.Json;

namespace WinOpt.Core.Network;

public sealed record DnsTiming(string? Provider, string Label, double? Median, double? P90, int Failures, int Attempts);

public sealed record DnsRun(DateTimeOffset Time, int Rounds, int Domains, bool Vpn, bool Intercepted, DnsTiming[] Timings)
{
    public override string ToString() => $"{Time.LocalDateTime:G} • {Rounds} tur";

    public static DnsRun From(BenchmarkReport report)
    {
        // Current server names contain literal IP addresses. Never persist them or match them across networks.
        int current = 0;
        var timings = report.Dns.Select(s =>
        {
            var id = s.Server.IsCurrent ? null : s.Server.TweakId;
            return new DnsTiming(id, id is null ? $"Mevcut DNS {++current}" : s.Server.Name,
                s.Median, s.P90, s.Failures, s.Attempts);
        }).OrderBy(s => s.Median ?? double.MaxValue).ToArray();
        return new(report.StartedAt, report.Rounds, report.Domains, report.VpnAdapters.Count > 0,
            report.Interception?.Intercepted == true, timings);
    }

    public double? MedianChange(DnsTiming timing, DnsRun? previous)
    {
        if (previous is null || timing.Provider is null || previous.Rounds != Rounds || previous.Domains != Domains
            || Intercepted || previous.Intercepted || Vpn || previous.Vpn) return null;
        return timing.Median - previous.Timings.FirstOrDefault(t => t.Provider == timing.Provider)?.Median;
    }

    public string Describe(DnsRun? previous)
    {
        var lines = new List<string>();
        if (Vpn) lines.Add("Ölçüm sırasında VPN algılandı.");
        if (Intercepted) lines.Add("DNS sorgularına aracı yanıt verdi. Sağlayıcılar karşılaştırılamaz.");
        if (previous != null)
            lines.Add(Timings.Any(t => MedianChange(t, previous) != null)
                ? $"Medyan farkı {previous.Time.LocalDateTime:G} ölçümüne göre gösterilir. Eksi değer daha hızlıdır."
                : "Önceki ölçümle karşılaştırılabilir sonuç yok.");
        foreach (var t in Timings)
        {
            var result = t.Median is null ? "yanıt yok" : $"medyan {t.Median:N1} ms • P90 {t.P90:N1} ms";
            if (MedianChange(t, previous) is { } delta) result += $" • fark {delta:+0.0;-0.0;0.0} ms";
            lines.Add($"{t.Label} • {result} • hata {t.Failures}/{t.Attempts}");
        }
        return string.Join(Environment.NewLine, lines);
    }
}

public sealed class DnsHistory
{
    public const int Capacity = 20;
    private static readonly object Gate = new();
    private readonly string _path;

    public DnsHistory() : this(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "WinOpt", "dns-history.json")) { }
    internal DnsHistory(string path) => _path = path;

    public DnsRun[] Read()
    {
        lock (Gate)
        {
            if (!File.Exists(_path)) return [];
            using var stream = File.OpenRead(_path);
            if (stream.Length > 512 * 1024) throw new InvalidDataException("DNS geçmişi çok büyük.");
            var runs = JsonSerializer.Deserialize<DnsRun[]>(stream) ?? [];
            return runs.Where(r => r is { Rounds: > 0, Domains: > 0, Timings.Length: > 0 }
                && r.Timings.All(t => t is { Label.Length: > 0, Attempts: > 0, Failures: >= 0 }
                    && t.Failures <= t.Attempts && (t.Median, t.P90) is (null, null) or (>= 0, >= 0)))
                .Take(Capacity).ToArray();
        }
    }

    public DnsRun[] Add(BenchmarkReport report)
    {
        lock (Gate)
        {
            var runs = Read().Prepend(DnsRun.From(report)).Take(Capacity).ToArray();
            Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
            var temp = _path + "." + Guid.NewGuid().ToString("N");
            try
            {
                File.WriteAllText(temp, JsonSerializer.Serialize(runs));
                File.Move(temp, _path, true);
            }
            finally { File.Delete(temp); }
            return runs;
        }
    }

    public void Clear()
    {
        lock (Gate)
            if (File.Exists(_path)) File.Delete(_path);
    }
}
