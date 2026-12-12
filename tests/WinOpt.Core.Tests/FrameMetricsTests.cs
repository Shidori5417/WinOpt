using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public sealed class FrameMetricsTests
{
    [Theory]
    [InlineData("MsBetweenPresents")]
    [InlineData("FrameTime")]
    public void GroupsFramesAndCalculatesSlowestPercent(string metric)
    {
        var csv = $"Application,ProcessID,SwapChainAddress,{metric}\n" +
            string.Concat(Enumerable.Repeat("\"a,b.exe\",42,1,10\n", 99)) +
            "\"a,b.exe\",42,1,100\nother,2,1,30\na,42,2,140\na,42,1,NaN\n";
        var result = FrameMetrics.Parse(new StringReader(csv));
        Assert.Equal(100, result.Count);
        Assert.Equal(10, result.Low);
        Assert.Equal(10, result.P99);
        Assert.Equal(10.9, result.Mean, 4);
        Assert.Equal(1000 / 10.9, result.Fps, 4);
    }

    [Theory]
    [InlineData("Application,FrameTime\na,1\n")]
    [InlineData("App,Other\na,1\n")]
    public void RejectsUnusableInput(string csv) =>
        Assert.Throws<InvalidDataException>(() => FrameMetrics.Parse(new StringReader(csv)));
}
