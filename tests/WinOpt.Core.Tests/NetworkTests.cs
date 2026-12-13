using System.Net;
using System.Net.Sockets;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Network;

namespace WinOpt.Core.Tests;

public sealed class NetworkTests
{
    // ------------------------------------------------ yanit vermeyen sunucunun birakilmasi (sahte sorgu, ag yok)

    private static readonly IPAddress Alive = IPAddress.Parse("10.0.0.1");
    private static readonly IPAddress Dead = IPAddress.Parse("10.0.0.2");
    private static readonly IPAddress Flaky = IPAddress.Parse("10.0.0.3");
    private static readonly string[] Domains = { "a.com", "b.com", "c.com", "d.com", "e.com" };

    private static (BenchmarkReport Report, Dictionary<IPAddress, int> Calls) RunFake(int deadAfter, Func<IPAddress, int, bool> answers)
    {
        var calls = new Dictionary<IPAddress, int>();
        var lockObj = new object();
        DnsProbeResult Fake(IPAddress ip, string name, TimeSpan timeout)
        {
            int n;
            lock (lockObj) { calls[ip] = n = calls.GetValueOrDefault(ip) + 1; }
            return answers(ip, n) ? new DnsProbeResult(DnsProbeStatus.Ok, 10) : new DnsProbeResult(DnsProbeStatus.Timeout, timeout.TotalMilliseconds);
        }
        var candidates = new[] { Alive, Dead, Flaky }.Select(ip => new DnsCandidate(ip.ToString(), ip, null, false)).ToList();
        var report = NetworkBenchmark.Run(candidates, new BenchmarkOptions { Rounds = 2, Ping = false, DeadAfter = deadAfter, Query = Fake }, Domains);
        return (report, calls);
    }

    private static bool Answers(IPAddress ip, int n) =>
        ip.Equals(Alive) || (ip.Equals(Flaky) && n == 1); // Flaky yalnizca ilk sorguya yanit verir

    [Fact]
    public void Run_DropsServerThatNeverAnswered_AfterDeadAfterTimeouts()
    {
        var (r, calls) = RunFake(3, Answers);
        var dead = r.Dns.Single(s => s.Server.Address.Equals(Dead));
        Assert.True(dead.Unreachable);
        Assert.Equal(3, calls[Dead]);                 // 10 yerine 3 sorgu: 7 zaman asimi beklenmedi
        Assert.Equal(3, dead.Attempts);
        Assert.Equal(3, dead.Failures);
        Assert.Equal(1.0, dead.FailureRate);

        var alive = r.Dns.Single(s => s.Server.Address.Equals(Alive));
        Assert.False(alive.Unreachable);
        Assert.Equal(10, alive.Attempts);
        Assert.Equal(10, alive.Samples.Count);
    }

    [Fact]
    public void Run_KeepsServerThatAnsweredOnce_EvenIfItLaterTimesOut()
    {
        var (r, calls) = RunFake(3, Answers);
        var flaky = r.Dns.Single(s => s.Server.Address.Equals(Flaky));
        Assert.False(flaky.Unreachable);              // guvenilmezlik olculmeye devam eder
        Assert.Equal(10, calls[Flaky]);
        Assert.Equal(9, flaky.Failures);
        Assert.Single(flaky.Samples);
    }

    [Fact]
    public void Run_DeadAfterZero_NeverDrops()
    {
        var (r, calls) = RunFake(0, Answers);
        Assert.Equal(10, calls[Dead]);
        Assert.False(r.Dns.Single(s => s.Server.Address.Equals(Dead)).Unreachable);
    }

    [Fact]
    public void Run_InterceptionCheck_UsesShortTimeout()
    {
        TimeSpan? seen = null;
        DnsProbeResult Fake(IPAddress ip, string name, TimeSpan timeout)
        {
            if (ip.Equals(NetworkBenchmark.BlackholeAddress)) seen = timeout;
            return new DnsProbeResult(DnsProbeStatus.Timeout, 0);
        }
        NetworkBenchmark.Run(Array.Empty<DnsCandidate>(), new BenchmarkOptions { Rounds = 1, Ping = false, Query = Fake }, Domains);
        Assert.Equal(TimeSpan.FromSeconds(1), seen);
    }

    [Fact]
    public void Query_IsEncodedPerRfc1035()
    {
        var q = DnsProbe.BuildQuery(0xBEEF, "a.bc");
        Assert.Equal(new byte[]
        {
            0xBE, 0xEF, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0,  // baslik: ID, RD, QDCOUNT=1
            1, (byte)'a', 2, (byte)'b', (byte)'c', 0,         // QNAME
            0, 1, 0, 1,                                       // QTYPE=A, QCLASS=IN
        }, q);
        Assert.Throws<ArgumentException>(() => DnsProbe.BuildQuery(1, "a..b"));
    }

    [Fact]
    public void ResponseHeader_RequiresSameIdAndQrBit()
    {
        var resp = new byte[] { 0x12, 0x34, 0x81, 0x83, 0, 1, 0, 0, 0, 0, 0, 0 }; // QR=1, RCODE=3 (NXDOMAIN)
        Assert.Equal((true, 3, 0), DnsProbe.ParseHeader(resp, 0x1234));
        Assert.False(DnsProbe.ParseHeader(resp, 0x9999).Valid);           // baska sorgunun yaniti
        resp[2] = 0x01;                                                     // QR=0: sorgu, yanit degil
        Assert.False(DnsProbe.ParseHeader(resp, 0x1234).Valid);
        Assert.False(DnsProbe.ParseHeader(new byte[5], 0).Valid);          // kisa paket
    }

    [Fact]
    public void Stats_MedianPercentileJitter()
    {
        Assert.Equal(3, Stats.Percentile(new double[] { 5, 1, 3 }, 50));
        Assert.Equal(2.5, Stats.Percentile(new double[] { 1, 2, 3, 4 }, 50));
        Assert.Null(Stats.Percentile(Array.Empty<double>(), 50));
        Assert.Equal(2.0, Stats.Jitter(new double[] { 10, 12, 10, 12 }));
        Assert.Equal(0, Stats.Jitter(new double[] { 10 }));
    }

    private static DnsServerStats S(string name, string? tweak, bool current, params double[] samples)
    {
        var s = new DnsServerStats { Server = new DnsCandidate(name, IPAddress.Loopback, tweak, current) };
        s.Samples.AddRange(samples); s.Attempts = samples.Length;
        return s;
    }

    [Fact]
    public void Recommend_Interception_GivesNoAdvice()
    {
        var r = new BenchmarkReport { Interception = new InterceptionCheck { Intercepted = true } };
        r.Dns.Add(S("Cloudflare", "dns.cloudflare", false, 5, 5, 5));
        r.Dns.Add(S("Mevcut", null, true, 90, 90, 90));
        var rec = NetworkBenchmark.Recommend(r, 5);
        Assert.Null(rec.TweakId);
        Assert.Contains("VPN", rec.Message);
    }

    [Fact]
    public void Recommend_VpnActive_GivesNoAdvice_EvenIfFaster()
    {
        var r = new BenchmarkReport { Interception = new InterceptionCheck() };
        r.VpnAdapters.Add("ProtonVPN (WireGuard Tunnel)");
        r.Dns.Add(S("Mevcut", null, true, 60, 60, 60));
        r.Dns.Add(S("Quad9", "dns.quad9", false, 10, 10, 10));
        var rec = NetworkBenchmark.Recommend(r, 5);
        Assert.Null(rec.TweakId);
        Assert.False(rec.SpeedMatters);
        Assert.Contains("VPN bağlı", rec.Message);
    }

    [Fact]
    public void Recommend_WithinNoise_GivesNoAdvice()
    {
        var r = new BenchmarkReport { Interception = new InterceptionCheck() };
        r.Dns.Add(S("Cloudflare", "dns.cloudflare", false, 20, 21, 22));
        r.Dns.Add(S("Google", "dns.google", false, 22, 23, 24));
        Assert.Null(NetworkBenchmark.Recommend(r, 5).TweakId);
    }

    [Fact]
    public void Recommend_FastestReliableProvider_WhenClearlyFaster()
    {
        var r = new BenchmarkReport { Interception = new InterceptionCheck() };
        r.Dns.Add(S("Mevcut", null, true, 60, 61, 62));
        r.Dns.Add(S("Quad9", "dns.quad9", false, 30, 31, 32));
        var flaky = S("Cloudflare", "dns.cloudflare", false, 10, 10); flaky.Attempts = 10; flaky.Failures = 8; // %80 hata
        r.Dns.Add(flaky);
        var rec = NetworkBenchmark.Recommend(r, 5);
        Assert.Equal("dns.quad9", rec.TweakId);
        Assert.True(rec.SpeedMatters);
    }

    [Fact]
    public void Recommend_CurrentAlreadyAsFast_GivesNoAdvice()
    {
        var r = new BenchmarkReport { Interception = new InterceptionCheck() };
        r.Dns.Add(S("Mevcut", null, true, 12, 12, 12));
        r.Dns.Add(S("Quad9", "dns.quad9", false, 10, 10, 10));
        r.Dns.Add(S("Google", "dns.google", false, 40, 40, 40));
        var rec = NetworkBenchmark.Recommend(r, 5);
        Assert.Null(rec.TweakId);
        Assert.Contains("aynı seviyede", rec.Message);
    }

    [Fact]
    public void Candidates_ComeFromDnsGroupInCatalog()
    {
        var load = CatalogLoader.LoadDirectory(Path.Combine(AppContext.BaseDirectory, "catalogs"), HandlerRegistry.CreateDefault());
        var c = NetworkBenchmark.Candidates(load.AllTweaks, []);
        Assert.Contains(c, x => x.TweakId == "dns.cloudflare" && x.Name == "Cloudflare" && x.Address.ToString() == "1.1.1.1");
        Assert.Contains(c, x => x.TweakId == "dns.adguard" && x.Address.ToString() == "94.140.14.14");

        var active = IPAddress.Parse("1.1.1.1");
        var withCurrent = NetworkBenchmark.Candidates(load.AllTweaks, [active]);
        Assert.True(Assert.Single(withCurrent, x => x.Address.Equals(active)).IsCurrent);
    }

    /// <summary>Yerel sahte DNS sunucusu: once yanlis ID'li bir paket, sonra dogru yanit gonderir.</summary>
    [Fact]
    public async Task Probe_AgainstLocalServer_IgnoresStrayPackets_AndTimesOut()
    {
        using var server = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
        var port = ((IPEndPoint)server.Client.LocalEndPoint!).Port;
        // Avoid queuing the server behind blocking tests on a small CI thread pool.
        server.Client.ReceiveTimeout = 10000;
        var task = Task.Factory.StartNew(() =>
        {
            IPEndPoint? from = null;
            var q = server.Receive(ref from);
            var stray = (byte[])q.Clone(); stray[0] ^= 0xFF; stray[2] = 0x81; stray[3] = 0x80;
            server.Send(stray, stray.Length, from);
            var ok = (byte[])q.Clone(); ok[2] = 0x81; ok[3] = 0x80; ok[7] = 1; // QR=1, NOERROR, ANCOUNT=1
            server.Send(ok, ok.Length, from);
        }, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
        var r = DnsProbeTestHook.Query(IPAddress.Loopback, port, "example.com", TimeSpan.FromSeconds(5));
        await task;
        Assert.True(r.Ok, r.ToString());
        Assert.Equal(1, r.Answers);

        // kimse dinlemiyor: zaman asimi (veya ICMP port unreachable -> NetworkError); her iki durumda Ok degil
        var dead = DnsProbeTestHook.Query(IPAddress.Loopback, port + 1 == 65536 ? port - 1 : port + 1, "example.com", TimeSpan.FromMilliseconds(300));
        Assert.False(dead.Ok);
    }
}

/// <summary>Testte 53 disinda port kullanabilmek icin.</summary>
internal static class DnsProbeTestHook
{
    public static DnsProbeResult Query(IPAddress server, int port, string name, TimeSpan timeout) =>
        DnsProbe.Query(new IPEndPoint(server, port), name, timeout);
}

/// <summary>Gercek internete karsi SALT OKUNUR test (ag yoksa sessizce gecer).</summary>
public sealed class NetworkLiveTests
{
    [Fact]
    public void RealResolver_Answers_And_InterceptionCheckRuns()
    {
        var r = DnsProbe.Query(IPAddress.Parse("1.1.1.1"), "example.com", TimeSpan.FromSeconds(3));
        if (r.Status == DnsProbeStatus.NetworkError) return; // ag yok
        Assert.True(r.Ok, r.ToString());
        Assert.InRange(r.Milliseconds, 0.01, 3000);
        var ic = NetworkBenchmark.CheckInterception(TimeSpan.FromSeconds(1));
        Assert.NotEmpty(ic.Detail);
    }
}
