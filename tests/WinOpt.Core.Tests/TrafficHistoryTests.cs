using System.Diagnostics;
using WinOpt.Core.Network;

namespace WinOpt.Core.Tests;

public class TrafficHistoryTests
{
    [Fact]
    public void RollingScaleExcludesOldSpikesWhileSessionPeaksAndTotalsRemain()
    {
        var history = new TrafficHistory(new(0, 0, 0));
        history.Add(new(125_000_000, 0, Stopwatch.Frequency));
        Assert.Equal(1000d, history.Scale);
        for (int i = 1; i <= TrafficHistory.Capacity; i++)
            history.Add(new(125_000_000 + i * 125_000, i * 250_000, (i + 1) * Stopwatch.Frequency));
        Assert.Equal(TrafficHistory.Capacity, history.Rates.Count);
        Assert.Equal((1000d, 2d), history.Peak);
        Assert.Equal(2d, history.Scale);
        Assert.Equal(132_500_000L, history.Received);
        Assert.Equal(15_000_000L, history.Sent);
    }

    [Fact]
    public void CounterRollbackClearsBothDirectionsAndStartsFresh()
    {
        var history = new TrafficHistory(new(0, 0, 0));
        history.Add(new(125_000, 250_000, Stopwatch.Frequency));
        Assert.Null(history.Add(new(200_000, 1, 2 * Stopwatch.Frequency)));
        Assert.Empty(history.Rates);
        Assert.Equal((0d, 0d), history.Peak);
        Assert.Equal(0L, history.Received);
        Assert.Equal(0L, history.Sent);
        Assert.Equal((0d, 1d), history.Add(new(200_000, 125_001, 3 * Stopwatch.Frequency))!.Value);
        Assert.Equal(125_000L, history.Sent);
    }
}
