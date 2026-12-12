using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class DriverTests
{
    [Theory]
    [InlineData("OEM42.INF", true)]
    [InlineData("oem0.inf", true)]
    [InlineData("ntprint.inf", false)]
    [InlineData(@"..\oem5.inf", false)]
    [InlineData("oem1.inf /delete-driver", false)]
    [InlineData("*", false)]
    public void OnlyExplicitOemPackageNamesCanBeExported(string inf, bool allowed) =>
        Assert.Equal(allowed, new DriverItem("", "", "", "", inf, true).CanExport);
}
