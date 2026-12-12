using WinOpt.Core.Engine;
using WinOpt.Core.Handlers;

namespace WinOpt.Core.Tests;

public sealed class StartupTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), Guid.NewGuid().ToString());
    private sealed class Store : IStartupStore
    {
        public StartupEntry Row = new("Example", "Example", "user", "enabled", "", "", "hash", true);
        public byte[]? Bytes;
        public (StartupEntry Entry, byte[]? Bytes) Read(string source, string name) => (Row, Bytes);
        public void Write(string source, string name, string mode, byte[]? bytes)
        {
            Row = Row with { Mode = mode };
            Bytes = bytes;
        }
    }

    private readonly Store _store = new();
    private TweakEngine Engine => new(HandlerRegistry.CreateDefault().Register(new StartupEntryHandler(_store)),
        new SystemContext(), new JournalStore(_dir)) { SideEffects = false };

    [Theory]
    [InlineData(null)]
    [InlineData("disabled")]
    [InlineData("enabled")]
    public void PreviewApplyAndRestoreExactValue(string? mode)
    {
        var before = mode == null ? null : StartupManager.Encode(mode);
        _store.Bytes = before;
        _store.Row = _store.Row with { Mode = mode ?? "enabled" };
        var target = mode == "disabled" ? "enabled" : "disabled";
        var change = _store.Row.Change(target);
        var preview = Engine.Apply([change], new() { DryRun = true });
        Assert.Equal(ApplyOutcome.Planned, preview.Items.Single().Outcome);
        Assert.Null(preview.JournalPath);
        Assert.Equal(before, _store.Bytes);
        var result = Engine.Apply([change], new());
        Assert.Equal(ApplyOutcome.Applied, result.Items.Single().Outcome);
        Assert.Equal(target, StartupManager.Decode(_store.Bytes));
        Assert.False(Engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal(before, _store.Bytes);
    }

    [Fact]
    public void ChangedCommandIsProtected()
    {
        var change = _store.Row.Change("disabled");
        _store.Row = _store.Row with { Fingerprint = "changed" };
        Assert.True(Engine.Apply([change], new()).HasFailures);
        Assert.Null(_store.Bytes);
    }

    [Fact]
    public void LaterChangeIsPreserved()
    {
        var result = Engine.Apply([_store.Row.Change("disabled")], new());
        _store.Bytes![11] ^= 1;
        Assert.True(Engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal("disabled", _store.Row.Mode);
    }

    [Fact]
    public void OnlyKnownModesCanBeSelected()
    {
        Assert.Equal("unknown", StartupManager.Decode([2]));
        Assert.Equal("unknown", StartupManager.Decode(new byte[12]));
        Assert.Throws<ArgumentException>(() => _store.Row.Change("manual"));
        var service = _store.Row with { Source = "service", Mode = "manual" };
        Assert.Throws<ArgumentException>(() => (service with { Editable = false }).Change("disabled"));
        foreach (var target in new[] { "automatic", "automaticDelayed", "disabled" })
        {
            var handler = new StartupEntryHandler(_store);
            _store.Row = service;
            var change = service.Change(target);
            var ctx = new SystemContext();
            var instance = handler.Expand(change, 0, change.Actions.Single(), ctx).Single();
            Assert.True(instance.RequiresAdmin);
            var before = handler.Detect(instance, ctx).Before;
            handler.Apply(instance, ctx);
            Assert.Equal(target, _store.Row.Mode);
            handler.Revert(instance.Action, before, ctx);
            Assert.Equal("manual", _store.Row.Mode);
        }
    }

    [Fact]
    public void FilterCombinesSourceStateNameAndAccess()
    {
        var row = _store.Row;
        var other = row with { Source = "folder" };
        StartupEntry[] rows = [row, other, row with { Editable = false }, row with { Mode = "disabled" }];
        Assert.Equal(row, Assert.Single(StartupSelection.Filter(rows, "  EXAMPLE ", "Run kayıtları", "Etkin", true)));
        Assert.Equal(other, Assert.Single(StartupSelection.Filter(rows, "", "Başlangıç klasörleri", null, false)));
        Assert.Empty(StartupSelection.Filter(rows, "unknown", null, null, false));
        var service = row with { Source = "service", Name = "XblGameSave", Status = "Çalışıyor", Mode = "manual" };
        Assert.Single(StartupSelection.Filter([service], "xbl", "Xbox", "Çalışıyor", true));
        Assert.Single(StartupSelection.Filter([service], "", "Xbox", "Elle", true));
    }

    [Fact]
    public void BatchSkipsDuplicatesAndUnchangedButKeepsDifferentSources()
    {
        var row = _store.Row;
        var plan = StartupSelection.Plan([row, row, row with { Source = "folder" },
            row with { Name = "Other", Mode = "disabled" }], "disabled");
        Assert.Equal(2, plan.Length);
        Assert.NotEqual(plan[0].Change.Id, plan[1].Change.Id);
        Assert.Empty(StartupSelection.Plan([row], "enabled"));
    }

    [Fact]
    public void BatchRejectsReadOnlyMixedOrInvalidTargets()
    {
        var row = _store.Row;
        Assert.Throws<InvalidOperationException>(() => StartupSelection.Plan([row, row with { Name = "Locked", Editable = false }], "disabled"));
        Assert.Throws<InvalidOperationException>(() => StartupSelection.Plan([row, row with { Source = "service", Mode = "manual" }], "disabled"));
        Assert.Throws<InvalidOperationException>(() => StartupSelection.Plan([row], "manual"));
    }

    private sealed class BatchStore : IStartupStore
    {
        public Dictionary<string, Store> Items = new();
        public (StartupEntry Entry, byte[]? Bytes) Read(string source, string name) => Items[name].Read(source, name);
        public void Write(string source, string name, string mode, byte[]? bytes) => Items[name].Write(source, name, mode, bytes);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void BatchRestoresSuccessfulChangesTogether(bool changedAfterPreview)
    {
        var batch = new BatchStore();
        foreach (var name in new[] { "First", "Second", "Third" })
            batch.Items.Add(name, new Store { Row = _store.Row with { Name = name } });
        var journal = new JournalStore(_dir);
        var engine = new TweakEngine(HandlerRegistry.CreateDefault().Register(new StartupEntryHandler(batch)),
            new SystemContext(), journal) { SideEffects = false };
        var changes = StartupSelection.Plan(batch.Items.Values.Select(x => x.Row), "disabled").Select(x => x.Change).ToArray();
        Assert.All(engine.Apply(changes, new() { DryRun = true }).Items, x => Assert.Equal(ApplyOutcome.Planned, x.Outcome));
        if (changedAfterPreview) batch.Items["Second"].Row = batch.Items["Second"].Row with { Fingerprint = "new" };
        var applied = engine.Apply(changes, new());
        Assert.Equal(changedAfterPreview, applied.HasFailures);
        Assert.Equal(changedAfterPreview ? 2 : 3, journal.Load(applied.JournalPath!).Entries.Count);
        Assert.Equal(changedAfterPreview ? "enabled" : "disabled", batch.Items["Second"].Row.Mode);
        Assert.False(engine.Revert(applied.JournalPath!).HasFailures);
        Assert.All(batch.Items.Values, x => Assert.Null(x.Bytes));
    }

    public void Dispose()
    {
        if (Directory.Exists(_dir)) Directory.Delete(_dir, true);
    }
}
