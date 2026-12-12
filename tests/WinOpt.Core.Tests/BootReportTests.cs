using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class BootReportTests
{
    [Fact]
    public void UsesNamedFieldsInNamespacedEvents()
    {
        var output = BootReport.Parse("<Events><Event xmlns='urn:test'><Data Name='BootTime'>20000</Data></Event><Event><Data Name='Name'>test.exe</Data><Data Name='DegradationTime'>500</Data></Event></Events>");
        Assert.Contains("20", output);
        Assert.Contains("test.exe", output);
        Assert.Contains("500", output);
    }
}
