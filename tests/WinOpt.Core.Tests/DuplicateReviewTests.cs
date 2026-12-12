using WinOpt.Core.Storage;

namespace WinOpt.Core.Tests;

public class DuplicateReviewTests
{
    private static AnalyzedFile Copy(string name, long size) => new(name, size, DateTime.UnixEpoch);
    private readonly DuplicateSet _large = new([Copy("z.dat", 100), Copy("other.bin", 100)]);
    private readonly DuplicateSet _many = new([Copy("a.txt", 10), Copy("b.txt", 10), Copy("c.txt", 10)]);

    [Fact]
    public void SearchesEveryPathAndRetainsWholeGroup()
    {
        DuplicateSet[] sets = [_many, _large];
        Assert.Same(_large, Assert.Single(DuplicateReview.Filter(sets, " OTHER ", DuplicateOrder.Name)));
        Assert.Empty(DuplicateReview.Filter(sets, "missing", DuplicateOrder.Count));
        Assert.Same(_large, DuplicateReview.Filter(sets, "", DuplicateOrder.Excess)[0]);
        Assert.Same(_many, DuplicateReview.Filter(sets, "", DuplicateOrder.Count)[0]);
        Assert.Same(_many, DuplicateReview.Filter(sets, "", DuplicateOrder.Name)[0]);
    }

    [Fact]
    public void ReportSeparatesExplicitChoiceFromRemainingPaths()
    {
        var sections = DuplicateReview.Report(_many, _many.Copies[1]).Split("İncelenecek diğer kopyalar");
        Assert.Contains("b.txt", sections[0]);
        Assert.DoesNotContain("b.txt", sections[1]);
        Assert.Contains("a.txt", sections[1]);
        Assert.Contains("c.txt", sections[1]);
        Assert.Throws<ArgumentException>(() => DuplicateReview.Report(_many, _large.Copies[0]));
    }
}
