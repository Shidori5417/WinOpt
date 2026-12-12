using WinOpt.App;

namespace WinOpt.Core.Tests;

public class NavigationHistoryTests
{
    [Fact]
    public void KeepsFourDistinctDestinationsWithoutPersistingTheOverview()
    {
        NavigationHistory.Clear();
        foreach (var tag in new[] { "apps", "profiles", "smart", "storage", "lab", "smart", "overview" })
            NavigationHistory.Record(tag, tag);
        var snapshot = NavigationHistory.Recent();
        NavigationHistory.Clear();
        Assert.Empty(NavigationHistory.Recent());
        Assert.Equal(new[] { "smart", "lab", "storage", "profiles" }, snapshot.Select(page => page.Tag));
    }
}
