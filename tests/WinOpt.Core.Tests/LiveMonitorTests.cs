using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class LiveMonitorTests
{
    [Fact]
    public void DriverTemperatureIsInTenthsAndRejectsUnsupportedReadings()
    {
        Assert.Equal(48.3, DisplayTemperature.Celsius(483));
        Assert.Null(DisplayTemperature.Celsius(0));
        Assert.Null(DisplayTemperature.Celsius(uint.MaxValue));
        Assert.Null(DisplayTemperature.Celsius(1501));
    }

    [Fact]
    public void MissingGpuSensorUsesDriverWithoutInventingCpuTemperature()
    {
        var sample = LiveMonitor.Combine(6, [("/tz00", 28), ("/gpu/0", double.NaN)], () => 48);
        Assert.Equal(new SensorSample(6, null, 48), sample);
        Assert.Equal(new SensorSample(null, null, null), LiveMonitor.Combine(null, [], () => null));
    }

    [Fact]
    public void HighestValidReadingsAreSelectedPerDevice()
    {
        var sample = LiveMonitor.Combine(null, [("/intelcpu/0", 47), ("/intelcpu/1", 56),
            ("/gpu-intel/0", 50), ("/gpu-intel/1", 155)], () => throw new InvalidOperationException());
        Assert.Equal(new SensorSample(null, 56, 50), sample);
    }

    [Fact]
    public void CombinesProcessesPerEngineAndKeepsAdaptersSeparate()
    {
        Assert.Equal(70d, LiveMonitor.BusiestEngine([("pid_3_luid_a_eng_0", 40),
            ("pid_5_luid_a_eng_0", 30), ("pid_3_luid_b_eng_0", 55), ("pid_1_luid_a_eng_1", 60)]));
        Assert.Null(LiveMonitor.BusiestEngine([]));
        Assert.Equal(100d, LiveMonitor.BusiestEngine([("pid_1_luid_a_eng_0", 101)]));
    }

    [Fact]
    public async Task SamplesStopAfterCancellation()
    {
        using var source = new CancellationTokenSource();
        await using var enumerator = LiveMonitor.Samples(source.Token).GetAsyncEnumerator();
        Assert.True(await enumerator.MoveNextAsync());
        Assert.InRange(enumerator.Current.Cpu, 0d, 100d);
        Assert.InRange(enumerator.Current.UsedGiB, 0d, enumerator.Current.TotalGiB);
        source.Cancel();
        Assert.False(await enumerator.MoveNextAsync());
    }
}
