using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Network;

/// <summary>Test edilecek DNS sunucusu. TweakId: secilirse uygulanacak katalog ayari (dns.cloudflare vb.).</summary>
public sealed record DnsCandidate(string Name, IPAddress Address, string? TweakId, bool IsCurrent);

public sealed class DnsServerStats
{
    public required DnsCandidate Server { get; init; }
    public List<double> Samples { get; } = new();
    public int Failures { get; set; }
    public int Attempts { get; set; }
    public double? Median => Stats.Percentile(Samples, 50);
    public double? P90 => Stats.Percentile(Samples, 90);
    public double? Average => Samples.Count == 0 ? null : Samples.Average();
    public double? Worst => Samples.Count == 0 ? null : Samples.Max();
    /// <summary>Ilk turdaki (soguk onbellek) medyan: sunucunun onbelleginde olmayan adlari ne hizla cozdugu.</summary>
    public double? ColdMedian { get; set; }
    public double FailureRate => Attempts == 0 ? 0 : (double)Failures / Attempts;
    /// <summary>Hic yanit vermeden art arda <see cref="BenchmarkOptions.DeadAfter"/> kez zaman asimina ugradi; testin geri kalaninda sorgulanmadi.</summary>
    public bool Unreachable { get; set; }
    internal int ConsecutiveFailures { get; set; }
}

public sealed class PingStats
{
    public required string Name { get; init; }
    public required IPAddress Address { get; init; }
    public List<double> Rtts { get; } = new();
    public int Sent { get; set; }
    public double? Average => Rtts.Count == 0 ? null : Rtts.Average();
    public double? Min => Rtts.Count == 0 ? null : Rtts.Min();
    public double? Max => Rtts.Count == 0 ? null : Rtts.Max();
    public double Jitter => Stats.Jitter(Rtts);
    public double LossPercent => Sent == 0 ? 0 : 100.0 * (Sent - Rtts.Count) / Sent;
    /// <summary>Ilk <see cref="BenchmarkOptions.DeadAfter"/> paketin hicbirine yanit gelmedi; kalan paketler gonderilmedi.</summary>
    public bool Unreachable { get; set; }
}

public sealed class InterceptionCheck
{
    /// <summary>Hicbir zaman yanit vermemesi gereken adrese (TEST-NET) gonderilen sorguya yanit geldi mi?</summary>
    public bool Intercepted { get; init; }
    public string Detail { get; init; } = "";
}

public sealed class BenchmarkReport
{
    public DateTimeOffset StartedAt { get; init; } = DateTimeOffset.Now;
    public int Rounds { get; init; }
    public int Domains { get; init; }
    public List<DnsServerStats> Dns { get; } = new();
    public List<PingStats> Pings { get; } = new();
    public List<string> VpnAdapters { get; } = new();
    public InterceptionCheck? Interception { get; set; }
    public Recommendation? Recommendation { get; set; }
}

public sealed record Recommendation(string? TweakId, string? ServerName, string Message, bool SpeedMatters);

public sealed class BenchmarkOptions
{
    public int Rounds { get; init; } = 3;
    public TimeSpan Timeout { get; init; } = TimeSpan.FromSeconds(2);
    /// <summary>Ele gecirme testi icin bekleme. Araya giren katman yerelde yanitladigi icin kisa yeterli.</summary>
    public TimeSpan InterceptionTimeout { get; init; } = TimeSpan.FromSeconds(1);
    /// <summary>Hic yanit vermemis bir hedef bu kadar ardisik zaman asimindan sonra birakilir (0 = hic birakma).
    /// En az bir kez yanit vermis sunucu birakilmaz: ara sira zaman asimi guvenilirlik olcumunun parcasidir.</summary>
    public int DeadAfter { get; init; } = 3;
    /// <summary>Test icin degistirilebilir DNS sorgu fonksiyonu (varsayilan: <see cref="DnsProbe.Query(IPAddress, string, TimeSpan, ushort)"/>).</summary>
    public Func<IPAddress, string, TimeSpan, DnsProbeResult>? Query { get; init; }
    public bool Ping { get; init; } = true;
    public int PingCount { get; init; } = 20;
    /// <summary>Medyanlar arasindaki fark bundan kucukse hiz farki "gurultu" sayilir.</summary>
    public double NoiseMs { get; init; } = 5;
    public Action<string>? Progress { get; init; }
    public CancellationToken Cancellation { get; init; }
}

public static class Stats
{
    public static double? Percentile(IReadOnlyCollection<double> values, double p)
    {
        if (values.Count == 0) return null;
        var s = values.OrderBy(v => v).ToArray();
        var rank = p / 100 * (s.Length - 1);
        var lo = (int)Math.Floor(rank); var hi = (int)Math.Ceiling(rank);
        return s[lo] + (s[hi] - s[lo]) * (rank - lo);
    }

    /// <summary>Ardisik olcumler arasindaki ortalama mutlak fark (RFC 3550 tarzi basit jitter).</summary>
    public static double Jitter(IReadOnlyList<double> rtts) =>
        rtts.Count < 2 ? 0 : Enumerable.Range(1, rtts.Count - 1).Average(i => Math.Abs(rtts[i] - rtts[i - 1]));
}

/// <summary>DNS hiz testi + ping/jitter/kayip. SALT OKUNUR: sistemde hicbir sey degistirmez.</summary>
public static partial class NetworkBenchmark
{
    public static readonly string[] DefaultDomains =
    {
        "google.com", "youtube.com", "wikipedia.org", "github.com", "discord.com",
        "steamcommunity.com", "microsoft.com", "cloudflare.com", "trendyol.com", "eksisozluk.com",
    };

    /// <summary>RFC 5737 TEST-NET-1: internette yonlendirilmez, hicbir DNS sunucusu burada yanit vermez.</summary>
    public static readonly IPAddress BlackholeAddress = IPAddress.Parse("192.0.2.53");

    /// <summary>Katalogdaki "dns" grubundan adaylar (ilk IPv4 adresi) + sistemin su anki DNS sunuculari.</summary>
    public static List<DnsCandidate> Candidates(IEnumerable<TweakDef> tweaks) =>
        Candidates(tweaks, CurrentDnsServers());

    internal static List<DnsCandidate> Candidates(IEnumerable<TweakDef> tweaks, IEnumerable<IPAddress> currentServers)
    {
        var list = new List<DnsCandidate>();
        foreach (var ip in currentServers)
            list.Add(new DnsCandidate($"Mevcut ({ip})", ip, null, true));
        foreach (var t in tweaks.Where(t => t.ExclusiveGroup == "dns"))
        {
            var act = t.Actions.FirstOrDefault(a => (string?)a["type"] == "dnsServers");
            var first = (act?["ipv4"] as JsonArray)?.FirstOrDefault()?.GetValue<string>();
            if (first is null || !IPAddress.TryParse(first, out var addr)) continue;
            if (list.Any(c => c.Address.Equals(addr))) continue; // zaten mevcut sunucu
            list.Add(new DnsCandidate(ProviderName(t), addr, t.Id, false));
        }
        return list;
    }

    private static string ProviderName(TweakDef t)
    {
        // "DNS: Cloudflare (1.1.1.1) + DoH" -> "Cloudflare"
        var title = t.Title;
        var colon = title.IndexOf(':');
        if (colon >= 0) title = title[(colon + 1)..];
        var paren = title.IndexOfAny(new[] { '(', '+' });
        if (paren > 0) title = title[..paren];
        return title.Trim();
    }

    private static IEnumerable<NetworkInterface> UpInterfaces() =>
        NetworkInterface.GetAllNetworkInterfaces().Where(n =>
            n.OperationalStatus == OperationalStatus.Up &&
            n.NetworkInterfaceType is not (NetworkInterfaceType.Loopback or NetworkInterfaceType.Tunnel));

    public static List<IPAddress> CurrentDnsServers() =>
        UpInterfaces().SelectMany(n => n.GetIPProperties().DnsAddresses)
            .Where(a => a.AddressFamily == AddressFamily.InterNetwork)
            .Distinct().ToList();

    public static IPAddress? DefaultGateway() =>
        UpInterfaces().SelectMany(n => n.GetIPProperties().GatewayAddresses)
            .Select(g => g.Address)
            .FirstOrDefault(a => a.AddressFamily == AddressFamily.InterNetwork && !a.Equals(IPAddress.Any));

    [GeneratedRegex("WireGuard|Wintun|TAP-|OpenVPN|VPN|Tailscale|ZeroTier", RegexOptions.IgnoreCase)]
    private static partial Regex VpnRx();

    public static List<string> ActiveVpnAdapters() =>
        NetworkInterface.GetAllNetworkInterfaces()
            .Where(n => n.OperationalStatus == OperationalStatus.Up &&
                        (n.NetworkInterfaceType == NetworkInterfaceType.Ppp || VpnRx().IsMatch(n.Description) || VpnRx().IsMatch(n.Name)))
            .Select(n => $"{n.Name} ({n.Description})").ToList();

    /// <summary>DNS ele gecirme testi: TEST-NET adresine sorgu. Yanit gelirse aradaki bir katman (VPN, antivirus, modem)
    /// 53. porttaki trafigi yakalayip kendisi yanitliyor demektir; bu durumda sunucu karsilastirmasi anlamsizdir.</summary>
    public static InterceptionCheck CheckInterception(TimeSpan timeout, Func<IPAddress, string, TimeSpan, DnsProbeResult>? query = null)
    {
        var r = (query ?? DefaultQuery)(BlackholeAddress, "example.com", timeout);
        return r.Ok
            ? new InterceptionCheck { Intercepted = true, Detail = $"{BlackholeAddress} (var olmayan sunucu) {r.Milliseconds:0} ms'de yanıt verdi: DNS trafiği araya giren bir katman tarafından yanıtlanıyor." }
            : new InterceptionCheck { Intercepted = false, Detail = $"{BlackholeAddress} yanıt vermedi ({r.Status}): DNS sorguları seçilen sunucuya gidiyor." };
    }

    private static DnsProbeResult DefaultQuery(IPAddress server, string name, TimeSpan timeout) => DnsProbe.Query(server, name, timeout);

    public static BenchmarkReport Run(IReadOnlyList<DnsCandidate> candidates, BenchmarkOptions o, IReadOnlyList<string>? domains = null)
    {
        domains ??= DefaultDomains;
        var report = new BenchmarkReport { Rounds = o.Rounds, Domains = domains.Count };
        report.VpnAdapters.AddRange(ActiveVpnAdapters());

        var query = o.Query ?? DefaultQuery;
        o.Progress?.Invoke("DNS ele geçirme testi...");
        report.Interception = CheckInterception(o.InterceptionTimeout, query);

        var stats = candidates.Select(c => new DnsServerStats { Server = c }).ToList();
        report.Dns.AddRange(stats);
        var rng = new Random();
        for (var round = 1; round <= o.Rounds; round++)
        {
            o.Progress?.Invoke($"DNS turu {round}/{o.Rounds} ({candidates.Count} sunucu x {domains.Count} alan adı)...");
            var roundSamples = stats.ToDictionary(s => s, _ => new List<double>());
            foreach (var d in domains)
            {
                // sunucu sirasini her alan adinda karistir: ag dalgalanmasi tek bir sunucuyu cezalandirmasin
                foreach (var s in stats.Where(s => !s.Unreachable).OrderBy(_ => rng.Next()))
                {
                    o.Cancellation.ThrowIfCancellationRequested();
                    s.Attempts++;
                    var r = query(s.Server.Address, d, o.Timeout);
                    if (r.Ok) { s.Samples.Add(r.Milliseconds); roundSamples[s].Add(r.Milliseconds); s.ConsecutiveFailures = 0; }
                    else
                    {
                        s.Failures++;
                        s.ConsecutiveFailures++;
                        // hic yanit vermemis sunucuyu her sorguda zaman asimi kadar beklemek yerine birak
                        if (o.DeadAfter > 0 && s.Samples.Count == 0 && s.ConsecutiveFailures >= o.DeadAfter) s.Unreachable = true;
                    }
                }
            }
            if (round == 1)
                foreach (var s in stats) s.ColdMedian = Stats.Percentile(roundSamples[s], 50);
        }

        if (o.Ping)
        {
            var targets = new List<(string, IPAddress)>();
            if (DefaultGateway() is { } gw) targets.Add(($"Modem/Router ({gw})", gw));
            targets.Add(("Cloudflare 1.1.1.1", IPAddress.Parse("1.1.1.1")));
            targets.Add(("Google 8.8.8.8", IPAddress.Parse("8.8.8.8")));
            using var ping = new Ping();
            foreach (var (name, addr) in targets)
            {
                o.Progress?.Invoke($"Ping: {name} ({o.PingCount} paket)...");
                var ps = new PingStats { Name = name, Address = addr };
                for (var i = 0; i < o.PingCount; i++)
                {
                    o.Cancellation.ThrowIfCancellationRequested();
                    ps.Sent++;
                    try
                    {
                        var reply = ping.Send(addr, (int)o.Timeout.TotalMilliseconds);
                        if (reply.Status == IPStatus.Success) ps.Rtts.Add(reply.RoundtripTime);
                    }
                    catch (PingException) { /* kayip sayilir */ }
                    if (o.DeadAfter > 0 && ps.Rtts.Count == 0 && ps.Sent >= o.DeadAfter) { ps.Unreachable = true; break; }
                    Thread.Sleep(50);
                }
                report.Pings.Add(ps);
            }
        }

        report.Recommendation = Recommend(report, o.NoiseMs);
        return report;
    }

    /// <summary>Oneri kurali: ele gecirme varsa oneri yok; medyan farki gurultu esiginin altindaysa "hiz farki yok";
    /// aksi halde hata orani %10'un altinda olan en hizli katalog saglayicisi.</summary>
    public static Recommendation Recommend(BenchmarkReport r, double noiseMs)
    {
        if (r.Interception?.Intercepted == true)
            return new Recommendation(null, null,
                "DNS trafiği araya giren bir katman (muhtemelen VPN) tarafından yanıtlanıyor; tüm sunucular aynı yere gidiyor ve ölçümler karşılaştırılamaz. " +
                "VPN'i kapatıp testi tekrarlayın. VPN yapılandırması DNS seçimini etkileyebilir.", false);

        var ok = r.Dns.Where(s => s.Median is not null && s.FailureRate < 0.10).OrderBy(s => s.Median).ToList();
        if (ok.Count == 0) return new Recommendation(null, null, "Hiçbir DNS sunucusu güvenilir yanıt vermedi; internet bağlantısını kontrol edin.", false);

        if (r.VpnAdapters.Count > 0)
        {
            var fastest = ok[0];
            return new Recommendation(null, null,
                $"VPN bağlı: tüm hedeflerin tünelden geçtiği doğrulanamadı (en hızlı: {fastest.Server.Name}, {fastest.Median:0.0} ms). " +
                "VPN yapılandırması DNS seçimini etkileyebilir. " +
                "DNS seçimi için VPN'i kapatıp testi tekrarlayın.", false);
        }

        var providers = ok.Where(s => s.Server.TweakId is not null).ToList();
        var best = providers.FirstOrDefault();
        var current = ok.FirstOrDefault(s => s.Server.IsCurrent);
        var spread = ok[^1].Median!.Value - ok[0].Median!.Value;
        if (best is null) return new Recommendation(null, null, "Karşılaştırılacak sağlayıcı ölçülemedi.", false);

        if (spread < noiseMs)
            return new Recommendation(null, null,
                $"Sunucular arasındaki fark {spread:0.0} ms: ölçüm gürültüsü seviyesinde. Hız açısından fark yok; gizlilik/filtreleme tercihine göre seçin.", false);

        if (current is not null && current.Median!.Value - best.Median!.Value < noiseMs)
            return new Recommendation(null, null,
                $"Mevcut DNS ({current.Server.Address}, {current.Median:0.0} ms) en hızlı sağlayıcıyla ({best.Server.Name}, {best.Median:0.0} ms) aynı seviyede; değiştirmek hız kazandırmaz.", false);

        return new Recommendation(best.Server.TweakId, best.Server.Name,
            $"En hızlı: {best.Server.Name} (medyan {best.Median:0.0} ms" +
            (current is not null ? $", mevcut DNS {current.Median:0.0} ms" : "") + ").", true);
    }
}
