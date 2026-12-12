using WinOpt.Core.Apps;

namespace WinOpt.Core.Tests;

public sealed class DebloatTests
{
    private static readonly AppxEntry Clock = new("Microsoft.WindowsAlarms_8wekyb3d8bbwe", "Clock_1", "1", true);

    private sealed class FakePackages(params AppxEntry[] entries) : IAppxSource
    {
        public AppxEntry[] Packages = entries;
        public bool KeepInstalled;
        public List<AppxEntry> Calls = [];
        public Task<AppxEntry[]> ScanAsync() => Task.FromResult(Packages);
        public Task RemoveAsync(AppxEntry package)
        {
            Calls.Add(package);
            if (!KeepInstalled) Packages = Packages.Where(p => p != package).ToArray();
            return Task.CompletedTask;
        }
    }

    [Fact]
    public async Task ScanIsReadOnlyAndOnlyMatchesExactFamilies()
    {
        var fake = new FakePackages(Clock, Clock with { Family = "Microsoft.WindowsStore_8wekyb3d8bbwe" },
            Clock with { Family = "Microsoft.GamingApp_wrongpublisher" },
            Clock with { Family = "Microsoft.YourPhoneExtra_8wekyb3d8bbwe" });
        var rows = await new Debloat(fake).ScanAsync();
        Assert.Equal(Clock, Assert.Single(rows, x => x.CanRemove).Package);
        Assert.Equal(rows.Length, rows.Select(r => r.App.Family).Distinct().Count());
        Assert.DoesNotContain(rows, x => x.App.Name == "Microsoft.WindowsStore");
        Assert.All(rows, row => Assert.False(string.IsNullOrWhiteSpace(row.App.Effect)));
        Assert.Empty(fake.Calls);
    }

    [Fact]
    public async Task ProtectedAndAmbiguousPackagesCannotBeRemoved()
    {
        foreach (var fake in new[] { new FakePackages(Clock with { Removable = false }),
            new FakePackages(Clock, Clock with { FullName = "Clock_2" }), new FakePackages() })
        {
            var service = new Debloat(fake);
            var row = (await service.ScanAsync()).Single(x => x.App.Family == Clock.Family);
            Assert.False(row.CanRemove);
            await Assert.ThrowsAsync<InvalidOperationException>(() => service.RemoveAsync(row));
            Assert.Empty(fake.Calls);
        }
    }

    [Fact]
    public async Task RejectsChangedOrForgedSelection()
    {
        var fake = new FakePackages(Clock);
        var service = new Debloat(fake);
        var choice = (await service.ScanAsync()).Single(x => x.CanRemove);
        await Assert.ThrowsAsync<InvalidOperationException>(() => service.RemoveAsync(
            choice with { App = choice.App with { Name = "Microsoft.WindowsStore" } }));
        fake.Packages = [Clock with { FullName = "Clock_2" }];
        await Assert.ThrowsAsync<InvalidOperationException>(() => service.RemoveAsync(choice));
        fake.Packages = [Clock with { Removable = false }];
        await Assert.ThrowsAsync<InvalidOperationException>(() => service.RemoveAsync(choice));
        Assert.Empty(fake.Calls);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task RemovalVerifiesActualResult(bool remains)
    {
        var fake = new FakePackages(Clock) { KeepInstalled = remains };
        var service = new Debloat(fake);
        var choice = (await service.ScanAsync()).Single(x => x.CanRemove);
        if (remains) await Assert.ThrowsAsync<InvalidOperationException>(() => service.RemoveAsync(choice));
        else await service.RemoveAsync(choice);
        Assert.Equal(Clock, Assert.Single(fake.Calls));
    }
}
