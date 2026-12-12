using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class GameLoadTests
{
    [Fact]
    public void MissingCountersDoNotImplyGpuPressure()
    {
        Assert.Contains("veri yok", GameLoad.Describe([(10, null, 20)]));
        Assert.Contains("Sürekli yüksek toplam yük görülmedi", GameLoad.Describe([(10, 99, 20), (10, null, 20)]));
    }

    [Fact]
    public void ReportsSustainedLoadSeparately()
    {
        Assert.Contains("birlikte", GameLoad.Describe([(96, 99, 10)]));
        Assert.Contains("arka plan", GameLoad.Describe([(96, null, 10)]));
        Assert.Contains("Çözünürlüğü", GameLoad.Describe([(6, 99, 10)]));
        Assert.Contains("Bellek kullanımı yüksek", GameLoad.Describe([(6, 50, 95)]));
        Assert.Contains("Sürekli yüksek toplam yük görülmedi", GameLoad.Describe([(99, 99, 99), (10, 50, 50)]));
    }
}
