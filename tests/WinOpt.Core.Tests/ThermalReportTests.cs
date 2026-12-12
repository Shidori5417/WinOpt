using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class ThermalReportTests
{
    [Fact]
    public void PowerAndTemperatureAreDistinct()
    {
        Assert.DoesNotContain("ısıl", IntelPci.Causes(3));
        Assert.Contains("ısıl", IntelPci.Causes(9));
        Assert.Contains("sürekli güç", IntelPci.Causes(9));
        Assert.Contains("bilinmiyor", ThermalReport.Passive(null));
        Assert.Contains("etkin", ThermalReport.Passive(75));
    }
}
