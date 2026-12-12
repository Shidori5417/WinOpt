using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class DriverUpdatesTests
{
    [Fact]
    public void RequiresExactReviewedDriverAndSuccess()
    {
        var offer = new DriverOffer("test", 1, "Test", false, true);
        object driver = new();
        Assert.Same(driver, DriverUpdates.Match(offer, [(offer, driver)]));
        Assert.Throws<InvalidOperationException>(() => DriverUpdates.Match(offer, [(offer with { Revision = 2 }, driver)]));
        Assert.False((offer with { Interactive = true }).Eligible);
        Assert.False((offer with { Accepted = false }).Eligible);
        Assert.Throws<InvalidOperationException>(() => DriverUpdates.Check(3, 0));
        Assert.Throws<InvalidOperationException>(() => DriverUpdates.Check(2, -1));
    }
}
