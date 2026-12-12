using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class DriveReportTests
{
    [Fact]
    public void MissingDataIsNotHealthy()
    {
        Assert.Equal("Sağlıklı", DriveReport.Health("0"));
        Assert.Equal("Bilinmiyor", DriveReport.Health(null));
        Assert.Equal("Bilinmiyor", DriveReport.Health("5"));
    }
}
