using WinOpt.Core.Platform;
using WinOpt.Core.Engine;
using WinOpt.Core.Catalog;
namespace WinOpt.Core.Tests;

public class OptimizationScanTests
{
    static TweakStatus Row(TweakState state, string risk = "safe", bool admin = false) => new()
    {
        Tweak = new TweakDef { Risk = risk }, State = state,
        Actions = [new ActionStatus { Instance = new ActionInstance
        {
            TweakId = "test", ActionIndex = 0, Key = "key", Type = "test", Action = new(), Label = "Test", RequiresAdmin = admin
        }}]
    };

    [Fact]
    public void OnlyActionableSettingsAreSuggested()
    {
        var scan = OptimizationScan.Filter(Enum.GetValues<TweakState>().Select(s => Row(s)), false);
        Assert.Equal(2, scan.Pending.Length);
        Assert.Contains("1 okunamadı", scan.Summary);
    }

    [Fact]
    public void ElevationDoesNotOverrideRisk()
    {
        var admin = Row(TweakState.NotApplied, "moderate", true);
        var caution = Row(TweakState.Partial, "caution");
        Assert.Empty(OptimizationScan.Filter([admin, caution], false).Pending);
        Assert.Same(admin.Tweak, Assert.Single(OptimizationScan.Filter([admin, caution], true).Pending));
    }
}
