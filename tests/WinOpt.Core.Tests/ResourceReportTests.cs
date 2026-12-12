using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class ResourceReportTests
{
    [Fact]
    public void NormalizesCpuAndClampsReadings()
    {
        Assert.Equal(25, ResourceReport.Usage(20, 10, 8));
        Assert.Equal(0, ResourceReport.Usage(-1, 10, 8));
        Assert.Equal(100, ResourceReport.Usage(100, 10, 8));
    }
}
