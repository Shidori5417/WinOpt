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

    public void Dispose()
    {
        if (Directory.Exists(_dir)) Directory.Delete(_dir, true);
    }
}
