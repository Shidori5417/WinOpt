using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class LiveMonitorTests
{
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
