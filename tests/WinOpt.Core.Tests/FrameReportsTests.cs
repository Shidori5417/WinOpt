using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class FrameReportsTests
{
    private static FrameMetrics Sample(string name, int ms = 10)
    {
        var rows = Enumerable.Range(0, 120).Select(i => $"{name},{(i == 9 ? 90 : i == 66 ? 50 : ms)}");
        return FrameMetrics.Parse(new StringReader("Application,FrameTime\n" + string.Join("\n", rows)));
    }

    [Fact]
    public void ChronologicalEnvelopeKeepsIsolatedSpikesAndIgnoresThresholdEquality()
    {
        var result = Sample(@"C:\Games\demo.exe");
        Assert.Equal("demo.exe", result.Source);
        Assert.Equal(60, result.Peaks.Length);
        Assert.Equal(90, result.Peaks[4]);
        Assert.Equal(50, result.Peaks[33]);
        Assert.Equal(10, result.Peaks[^1]);
        Assert.Equal(1, result.Spikes);
        Assert.Equal(50, result.Threshold);
        var slow = Sample("slow.exe", 45);
        Assert.Equal(90, slow.Threshold);
        Assert.Equal(0, slow.Spikes);
    }

    [Fact]
    public void ReportsOnlyCompareKnownMatchingExecutables()
    {
        var frame = Sample("demo.exe");
        var current = new FrameReport(DateTimeOffset.Now, true, frame);
        Assert.Contains("Referans", current.Describe(current with { Metrics = Sample("DEMO.EXE") }));
        Assert.DoesNotContain("Referans", current.Describe(current with { Metrics = Sample("other.exe") }));
        Assert.False(Sample("").Matches(Sample("")));
    }

    [Fact]
    public void HistoryIsBoundedAndPersistsOnlyLocalSummaries()
    {
        var root = Directory.CreateTempSubdirectory("WinOptFrameReports-");
        try
        {
            var path = Path.Combine(root.FullName, "reports.json");
            var store = new FrameReports(path);
            var first = new FrameReport(DateTimeOffset.Now, false, Sample(@"D:\PrivateFolder\demo.exe"));
            Assert.Empty(store.Read());
            for (int i = 0; i <= FrameReports.Capacity; i++)
                store.Add(first with { Time = first.Time.AddMinutes(i) });
            var reports = new FrameReports(path).Read();
            Assert.Equal(FrameReports.Capacity, reports.Length);
            Assert.Equal(first.Time.AddMinutes(1), reports[^1].Time);
            Assert.Equal(first.Time.AddMinutes(FrameReports.Capacity), reports[0].Time);
            Assert.Equal(first.Metrics.Peaks, reports[0].Metrics.Peaks);
            Assert.DoesNotContain("PrivateFolder", File.ReadAllText(path));
            File.WriteAllText(path, "[null,{}, {\"Metrics\": {\"Count\":100}}]");
            Assert.Empty(store.Read());
        }
        finally { root.Delete(true); }
    }
}
