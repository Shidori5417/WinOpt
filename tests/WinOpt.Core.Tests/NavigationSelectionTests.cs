using WinOpt.App;

namespace WinOpt.Core.Tests;

public class NavigationSelectionTests
{
    [Fact]
    public void OlderAuditCannotConsumeTheNextSearchSelection()
    {
        var selection = new NavigationSelection();
        selection.Set("tweaks:ag", "dns");
        var first = selection.Take("tweaks:ag");
        selection.Set("tweaks:gaming", "gpu");
        var second = selection.Take("tweaks:gaming");
        Assert.Equal("dns", first.Selection);
        Assert.Equal("gpu", second.Selection);
        Assert.Null(selection.Take("tweaks:gaming").Selection);
    }

    [Fact]
    public void DirectNavigationDiscardsASelectionForAnotherPage()
    {
        var selection = new NavigationSelection();
        selection.Set("lab", "game-load");
        Assert.Null(selection.Take("tweaks:ag").Selection);
        Assert.Null(selection.Take("lab").Selection);
    }
}
