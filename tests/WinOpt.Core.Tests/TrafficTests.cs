using System.Diagnostics;
using WinOpt.Core.Network;
namespace WinOpt.Core.Tests;

public class TrafficTests
{
    [Fact]
    public void RatesUseRealElapsedTimeAndRejectCounterReset()
    {
        var a = new Traffic(10, 20, 1);
        var b = new Traffic(250010, 500020, 1 + Stopwatch.Frequency * 2);
        Assert.Equal((1d, 2d), b.Rate(a)!.Value);
        Assert.Null(a.Rate(b));
        Assert.Null(a.Rate(a));
        Assert.Null((b with { Sent = 1 }).Rate(a));
    }
}
