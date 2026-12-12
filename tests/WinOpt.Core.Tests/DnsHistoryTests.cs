using System.Net;
using WinOpt.Core.Network;

namespace WinOpt.Core.Tests;

public class DnsHistoryTests
{
    private static BenchmarkReport Report(int index)
    {
        var report = new BenchmarkReport { Rounds = 3, Domains = 10, StartedAt = DateTimeOffset.UnixEpoch.AddMinutes(index) };
        report.Dns.Add(new DnsServerStats
        {
            Server = new("Mevcut (192.0.2.1)", IPAddress.Parse("192.0.2.1"), null, true),
            Attempts = 1, Samples = { 20 }
        });
        report.Dns.Add(new DnsServerStats
        {
            Server = new("Sağlayıcı", IPAddress.Parse("192.0.2.2"), "dns.provider", false),
            Attempts = 1, Samples = { 5 + index }
        });
        return report;
    }

    [Fact]
    public void ComparesOnlyMatchingProvidersUnderComparableConditions()
    {
        var previous = DnsRun.From(Report(6));
        var current = DnsRun.From(Report(2));
        var provider = current.Timings[0];
        Assert.Equal(-4d, current.MedianChange(provider, previous));
        Assert.Null(current.MedianChange(current.Timings[1], previous));
        Assert.Null(current.MedianChange(provider, previous with { Rounds = 1 }));
        Assert.Null(current.MedianChange(provider, previous with { Vpn = true }));
        Assert.Null(current.MedianChange(provider, previous with { Intercepted = true }));
        Assert.Null(current.MedianChange(provider, previous with { Timings = [provider with { Provider = "another" }] }));
        Assert.Null(current.MedianChange(provider with { Median = null }, previous));
    }

    [Fact]
    public void PersistsOnlyBoundedRedactedSummariesAndCanClearDamagedFiles()
    {
        var root = Directory.CreateTempSubdirectory("WinOptDnsHistory-");
        try
        {
            var path = Path.Combine(root.FullName, "dns.json");
            var history = new DnsHistory(path);
            Assert.Empty(history.Read());
            for (int i = 0; i <= DnsHistory.Capacity; i++)
            {
                var report = Report(i);
                report.VpnAdapters.Add("PrivateAdapter");
                report.Recommendation = new(null, null, "PrivateDetail", false);
                history.Add(report);
            }
            var runs = new DnsHistory(path).Read();
            Assert.Equal(20, runs.Length);
            Assert.Equal(Report(20).StartedAt, runs[0].Time);
            Assert.Equal(Report(1).StartedAt, runs[^1].Time);
            var json = File.ReadAllText(path);
            Assert.DoesNotContain("192.0.2.", json);
            Assert.DoesNotContain("Private", json);
            File.WriteAllText(path, "[null,{}, {\"Rounds\":3,\"Domains\":10,\"Timings\":[null]}]");
            Assert.Empty(history.Read());
            File.WriteAllText(path, "{");
            history.Clear();
            Assert.False(File.Exists(path));
            Assert.Empty(history.Read());
        }
        finally { root.Delete(true); }
    }
}
