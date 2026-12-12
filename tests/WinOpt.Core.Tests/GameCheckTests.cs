using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class GameCheckTests
{
    [Fact]
    public void SchedulingUsesDifferentValues()
    {
        Assert.StartsWith("Kapalı", GameCheck.Preference(1, 2));
        Assert.StartsWith("Açık", GameCheck.Preference(1));
        Assert.StartsWith("Varsayılan", GameCheck.Preference(null));
        Assert.StartsWith("Varsayılan", GameCheck.Preference(0, 2));
    }
}
