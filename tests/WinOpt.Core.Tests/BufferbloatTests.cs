using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class BufferbloatTests
{
    [Fact]
    public void RejectsDifferentRoutesAndInsufficientTraffic()
    {
        var idle = new Bufferbloat.Sample("wifi", DateTimeOffset.UtcNow, .1, .2, Enumerable.Repeat(9d, 20).ToArray());
        var busy = idle with { Down = 100, Times = Enumerable.Repeat(40d, 20).ToArray() };
        Assert.Contains("+31", Bufferbloat.Compare(idle, busy, false));
        Assert.Contains("trafik", Bufferbloat.Compare(idle, busy, true));
        Assert.Contains("değişti", Bufferbloat.Compare(idle, busy with { Interface = "vpn" }, false));
        Assert.Contains("yenileyin", Bufferbloat.Compare(idle, busy with { Time = idle.Time.AddMinutes(11) }, false));
    }
}
