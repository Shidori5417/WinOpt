using WinOpt.Core.Apps;

namespace WinOpt.Core.Tests;

public class InstalledAppsTests
{
    private sealed class Fake : IAppxSource, IWingetRunner
    {
        public List<InstalledApp> Desktop = [];
        public List<AppxEntry> Packages = [];
        public IReadOnlyList<string>? Last;
        public Task<AppxEntry[]> ScanAsync() => Task.FromResult(Packages.ToArray());
        public Task RemoveAsync(AppxEntry package) { Packages.Remove(package); return Task.CompletedTask; }
        public WingetRun Run(IReadOnlyList<string> args, Action<string>? onLine = null, CancellationToken ct = default)
        {
            Last = args;
            Desktop.Clear();
            return new(0, []);
        }
        public InstalledApps Apps => new(new WingetClient(this), this, () => Desktop);
    }

    [Theory]
    [InlineData("MSI")]
    [InlineData("Win32")]
    public async Task PassesExactIdAndScopeWithoutUsingUninstallStrings(string kind)
    {
        var f = new Fake();
        f.Desktop.Add(new("Example", "Vendor", "1", kind, "machine", "key with spaces", 42, true));
        var app = Assert.Single(await f.Apps.ReadAsync());
        await f.Apps.RemoveAsync(app);
        Assert.Equal("key with spaces", f.Last![2]);
        Assert.Contains("--exact", f.Last);
        Assert.Contains("machine", f.Last);
    }

    [Fact]
    public async Task ChangedAndProtectedPackagesStayInstalled()
    {
        var f = new Fake();
        f.Packages.Add(new("Microsoft.WindowsStore_8wekyb3d8bbwe", "store", "1", true));
        var store = Assert.Single(await f.Apps.ReadAsync());
        await Assert.ThrowsAsync<InvalidOperationException>(() => f.Apps.RemoveAsync(store));
        f.Packages.Add(new("Example_id", "example", "1", true));
        var item = (await f.Apps.ReadAsync()).Single(x => x.Name == "Example");
        f.Packages[1] = f.Packages[1] with { Version = "2" };
        await Assert.ThrowsAsync<InvalidOperationException>(() => f.Apps.RemoveAsync(item));
        await f.Apps.RemoveAsync((await f.Apps.ReadAsync()).Single(x => x.Name == "Example"));
        Assert.Single(f.Packages);
    }
}
