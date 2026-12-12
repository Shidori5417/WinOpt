using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class BaselineTests
{
    [Fact]
    public void DistinguishNoiseAndCapacityChanges()
    {
        PerformanceSample Sample(int cpu) => new(cpu, 8, 16, DateTime.Now);
        var b = Baseline.From([Sample(10), Sample(20), Sample(30)], 100);
        Assert.Equal(20, b.Cpu);
        Assert.Equal(20, b.Range);
        Assert.Contains("küçük", b.Compare(b with { Cpu = 18 }));
        Assert.Contains("kapasitesi", b.Compare(b with { Total = 8 }));
        Assert.Throws<ArgumentException>(() => Baseline.From([], 100));
    }
}
