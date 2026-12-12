using WinOpt.Core.Apps;

namespace WinOpt.Core.Tests;

public sealed class DebloatTests
{
    private static readonly AppxEntry Clock = new("Microsoft.WindowsAlarms_8wekyb3d8bbwe", "Clock_1", "1", true);

    [Fact]
    public async Task ProfilesOnlySelectAvailableExplicitMembers()
    {
        var fake = new FakePackages();
        var service = new Debloat(fake);
        var catalog = await service.ScanAsync();
        Assert.Equal(40, catalog.Length);
        Assert.Equal(5, DebloatProfile.All.Select(p => p.Id).Distinct().Count());
        fake.Packages = catalog.Select(x => new AppxEntry(x.App.Family, x.App.Name, "1", true)).ToArray();
        var installed = await service.ScanAsync();
        foreach (var profile in DebloatProfile.All)
        {
            Assert.Empty(profile.Select(catalog));
            var matches = profile.Select(installed);
            Assert.Equal(profile.Names.Length, matches.Length);
            Assert.DoesNotContain(matches, x => x.App.Name is "Microsoft.WindowsCalculator" or "Microsoft.WindowsNotepad"
                or "Microsoft.Windows.Photos" or "Microsoft.MicrosoftStickyNotes" or "Microsoft.Office.OneNote");
            Assert.Empty(profile.Select(installed.Select(x => x with { Package = x.Package! with { Removable = false } })));
        }
        var gaming = DebloatProfile.All.Single(p => p.Id == "gaming").Select(installed);
        Assert.DoesNotContain(gaming, x => x.App.Name is "Microsoft.GamingApp" or "Microsoft.XboxGamingOverlay");
        Assert.Empty(fake.Calls);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task PersistentHistoryShowsOutcomeAndToleratesCorruption(bool remains)
    {
        var dir = Path.Combine(Path.GetTempPath(), "winopt-history-" + Guid.NewGuid().ToString("N"));
        try
        {
            var fake = new FakePackages(Clock) { KeepInstalled = remains };
            var history = new DebloatHistory(dir);
            var service = new Debloat(fake, history);
            var choice = (await service.ScanAsync()).Single(x => x.CanRemove);
            Assert.False(Directory.Exists(dir));
            if (remains) await Assert.ThrowsAsync<InvalidOperationException>(() => service.RemoveAsync(choice));
            else await service.RemoveAsync(choice, "Test profili");
            File.WriteAllText(Path.Combine(dir, "bad.json"), "{");
            var entries = new DebloatHistory(dir).Read(out var skipped);
            Assert.Equal(1, skipped);
            var saved = Assert.Single(entries);
            Assert.Equal(remains ? "Doğrulanmadı" : "Kaldırıldı", saved.Status);
            Assert.Equal(remains ? "Elle seçim" : "Test profili", saved.Profile);
            Assert.Equal(Clock.Family, saved.Family);
            Assert.Equal(Clock.Version, saved.Version);
            Assert.Equal(remains, saved.Error != null);
            Assert.Equal("ms-windows-store", saved.Store.Scheme);
            history.Save(saved with { Id = Guid.NewGuid(), Time = saved.Time.AddMinutes(1), Status = "Doğrulanmadı" });
            Assert.Equal(saved, history.Read(out _)[1]);
        }
        finally { if (Directory.Exists(dir)) Directory.Delete(dir, true); }
    }

    [Fact]
    public async Task CannotRemoveWhenHistoryCannotBeStarted()
    {
        var file = Path.GetTempFileName();
        try
        {
            var fake = new FakePackages(Clock);
            var service = new Debloat(fake, new DebloatHistory(file));
            var choice = (await service.ScanAsync()).Single(x => x.CanRemove);
            await Assert.ThrowsAsync<IOException>(() => service.RemoveAsync(choice));
            Assert.Empty(fake.Calls);
        }
        finally { File.Delete(file); }
    }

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
