using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class PercentageHistoryTests
{
    [Fact]
    public void NewestSixtyRemainInOrderAndPeakExpires()
    {
        var history = new PercentageHistory();
        Assert.Null(history.Peak);
        history.Add(100);
        for (int i = 0; i < 60; i++) history.Add(i);
        Assert.Equal(60, history.Count);
        Assert.Equal(59d, history.Peak);
        var points = history.Points(118, 100).ToArray();
        for (int i = 0; i < 60; i++)
        {
            Assert.Equal(i * 2d, points[i].X, 8);
            Assert.Equal(100d - i, points[i].Y, 8);
        }
    }

    [Fact]
    public void InvalidSamplesAreSkippedAndOutliersClamped()
    {
        var history = new PercentageHistory();
        foreach (double sample in new[] { double.NaN, -3, double.PositiveInfinity, 107, double.NegativeInfinity })
            history.Add(sample);
        Assert.Equal(2, history.Count);
        Assert.Equal((0d, 60d), history.Points(80, 60).First());
        Assert.Equal((80d, 0d), history.Points(80, 60).Last());
    }

    [Fact]
    public void SizeChangesReprojectWithoutAddingSamples()
    {
        var history = new PercentageHistory();
        Assert.Empty(history.Points(60, 20));
        history.Add(25);
        Assert.Empty(history.Points(0, 20));
        Assert.Empty(history.Points(60, double.NaN));
        Assert.Equal((60d, 15d), Assert.Single(history.Points(60, 20)));
        Assert.Equal((120d, 30d), Assert.Single(history.Points(120, 40)));
    }
}
