using WinOpt.Core.Storage;

namespace WinOpt.Core.Tests;

public class LargeFileQueryTests
{
    private static readonly AnalyzedFile[] Files =
    [
        new(@"C:\cache\Film.MKV", 10, DateTime.UnixEpoch),
        new(@"C:\film.mkv\notes.txt", 30, DateTime.UnixEpoch.AddDays(2)),
        new(@"C:\cache\clip.mkv", 20, DateTime.UnixEpoch.AddDays(1)),
        new(@"C:\cache\image", 8, DateTime.UnixEpoch.AddDays(3))
    ];

    [Fact]
    public void MatchesFileNameOnlyAndReportsFilteredTotal()
    {
        var result = LargeFileQuery.Run(Files, " .mkv ", FileCategory.All, FileOrder.Largest);
        Assert.Equal(30, result.Bytes);
        Assert.Equal(new[] { Files[2], Files[0] }, result.Matches);
        Assert.Empty(LargeFileQuery.Run(Files, ".mkv", FileCategory.Document, FileOrder.Newest).Matches);
        Assert.Equal(Files[3], Assert.Single(LargeFileQuery.Run(Files, "", FileCategory.Other, FileOrder.Smallest).Matches));
    }

    [Theory]
    [InlineData(FileOrder.Largest, 1)]
    [InlineData(FileOrder.Smallest, 3)]
    [InlineData(FileOrder.Newest, 3)]
    [InlineData(FileOrder.Oldest, 0)]
    [InlineData(FileOrder.Extension, 3)]
    public void OrdersWithoutMutatingTheScan(FileOrder order, int first)
    {
        var input = Files.ToArray();
        Assert.Equal(Files[first], LargeFileQuery.Run(input, "", FileCategory.All, order).Matches[0]);
        Assert.Equal(Files, input);
    }

    [Fact]
    public void CancelledQueriesStopImmediately() =>
        Assert.Throws<OperationCanceledException>(() =>
            LargeFileQuery.Run(Files, "", FileCategory.All, FileOrder.Newest, new CancellationToken(true)));
}
