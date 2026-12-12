using WinOpt.Core.Storage;

namespace WinOpt.Core.Tests;

public class CleanupAdviceTests
{
    private static readonly DateTime Now = new(2026, 1, 1, 0, 0, 0, DateTimeKind.Utc);
    private const long MiB = 1L << 20;

    private static CleanupFile Candidate(string name, long bytes = MiB, int days = 31, string group = "Geçici dosyalar") =>
        new(name, group, bytes, Now.AddDays(-days), 1, 1);

    [Fact]
    public void SuggestsOnlyOldLargeTemporaryFilesInTheCurrentView()
    {
        var match = Candidate("old.TMP");
        var batch = CleanupAdvice.Suggest([
            match, Candidate("tiny.tmp", MiB - 1), Candidate("recent.tmp", days: 30),
            Candidate("note.tmp.txt"), Candidate("report.tmp", group: "Çökme dökümleri"),
            Candidate("shader.tmp", group: "DirectX önbelleği"), Candidate("web.tmp", group: "Edge önbelleği")
        ], Now);
        Assert.Same(match, Assert.Single(batch));
        Assert.Empty(CleanupAdvice.Suggest([], Now));
    }

    [Fact]
    public void PrioritizesLargestFilesAndKeepsEverySuggestedPathInThePreview()
    {
        var items = Enumerable.Range(0, 120).Select(i => Candidate($"{i}.tmp", MiB + i)).ToArray();
        var batch = CleanupAdvice.Suggest(items, Now);
        Assert.Equal(100, batch.Length);
        Assert.Equal(items.Reverse().Take(100), batch);
    }
}
