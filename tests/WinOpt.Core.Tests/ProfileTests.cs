using WinOpt.Core.Engine;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Tests;

public class ProfileTests
{
    private static TweakDef[] Catalog => CatalogLoader.LoadDirectory(Path.Combine(AppContext.BaseDirectory, "catalogs"),
        HandlerRegistry.CreateDefault()).AllTweaks.ToArray();

    [Fact]
    public void AllBuiltinsResolveWithoutConflicts()
    {
        foreach (var p in OptimizationProfiles.All.Where(x => x.Ids.Length > 0))
            Assert.Equal(p.Ids.Length, OptimizationProfiles.Resolve(Catalog, p.Ids).Length);
    }

    [Fact]
    public void ImportedProfilesOnlyAcceptKnownCompatibleIds()
    {
        Assert.Throws<InvalidDataException>(() => OptimizationProfiles.Import(Catalog, "[\"unknown\"]"));
        Assert.Throws<InvalidDataException>(() => OptimizationProfiles.Resolve(Catalog, ["theme.dark", "theme.light"]));
        Assert.Throws<InvalidDataException>(() => OptimizationProfiles.Resolve(Catalog, ["power.plan.high", "power.display.ac.5"]));
        Assert.Single(OptimizationProfiles.Import(Catalog, "[\"theme.dark\",\"theme.dark\"]"));
    }

    [Theory]
    [InlineData(true, 16, "Dizüstü")]
    [InlineData(false, 8, "Düşük donanım")]
    [InlineData(false, 32, "Dengeli")]
    public void SuggestionMatchesEnvironment(bool battery, double ram, string title) =>
        Assert.Equal(title, OptimizationProfiles.Recommend(battery, ram).Title);
}
