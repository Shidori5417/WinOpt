using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class BootReportTests
{
    [Fact]
    public void TurkishOemTextIsPreserved()
    {
        Assert.Equal("Güç", ProcessRunner.ConsoleEncoding(857).GetString(new byte[] { 71, 129, 135 }));
    }

    [Fact]
    public void UsesNamedFieldsInNamespacedEvents()
    {
        var output = BootReport.Parse("<Events><Event xmlns='urn:test'><Data Name='BootTime'>20000</Data></Event><Event><Data Name='Name'>test.exe</Data><Data Name='DegradationTime'>500</Data></Event></Events>");
        Assert.Contains("20", output);
        Assert.Contains("test.exe", output);
        Assert.Contains("500", output);
    }
}
