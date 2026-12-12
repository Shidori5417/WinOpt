using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class StabilityTests
{
    private static readonly HealthLog Empty = new([], false, null);
    private static readonly HealthEvent Error = new(DateTimeOffset.UnixEpoch, "System", 42, false, null);
    private static readonly HealthEvent Crash = new(DateTimeOffset.UnixEpoch, "Application Error", 1000, false, "demo.exe");

    [Fact]
    public void UsesDailyWeightedCountsAndRoundsTheDeductionOnce()
    {
        var system = new HealthLog([Error with { Critical = true }, Error], false, null);
        var apps = new HealthLog([Crash], false, null);
        Assert.Equal(73, Stability.Score(system, apps, 1));
        Assert.Equal(86, Stability.Score(system, apps, 2));
        Assert.Equal(96, Stability.Score(system, apps, 7));
        Assert.Contains("7 günlük", Stability.Explain(system, apps, 7));
    }

    [Fact]
    public void BoundsTheScoreAndRejectsInvalidPeriods()
    {
        Assert.Equal(100, Stability.Score(Empty, Empty, 7));
        Assert.Equal(0, Stability.Score(new(Enumerable.Repeat(Error, 51).ToArray(), false, null), Empty, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Stability.Score(Empty, Empty, 0));
    }

    [Theory]
    [InlineData(true, null)]
    [InlineData(false, "Erişim reddedildi")]
    public void EitherIncompleteLogSuppressesTheScore(bool truncated, string? error)
    {
        var partial = new HealthLog([Error], truncated, error);
        Assert.Null(Stability.Score(partial, Empty, 7));
        Assert.Null(Stability.Score(Empty, partial, 7));
        Assert.Contains("hesaplanamadı", Stability.Explain(Empty, partial, 7));
    }
}
