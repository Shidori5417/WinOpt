using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class AdviceTests
{
    [Theory]
    [InlineData(true, 4, "Genel kullanım", "Dizüstü")]
    [InlineData(false, 15, "Genel kullanım", "Düşük donanım")]
    [InlineData(true, 15, "Oyun", "Oyun")]
    public void AdviceKeepsUserIntent(bool battery, double used, string intent, string expected)
    {
        var result = Advice.Evaluate(battery, 16, used, 4, "Intel Arc A750", intent);
        Assert.Equal(expected, result.Profile.Title);
        Assert.Contains("Resizable BAR", result.Summary);
        Assert.Contains("Boş alan düşük", result.Summary);
    }
}
