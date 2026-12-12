using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class LinkReportTests
{
    [Fact]
    public void NoRepliesAreNotZeroLatency()
    {
        Assert.Contains("yanıtı yok", LinkReport.Summary([], 12));
        Assert.Contains("2/4", LinkReport.Summary([20, 40], 4));
        Assert.Contains("Jitter —", LinkReport.Summary([20], 4));
    }
}
