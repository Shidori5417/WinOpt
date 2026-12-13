using System.Text.Json.Nodes;
using WinOpt.Core.Engine;

namespace WinOpt.Core.Tests;

public sealed class RevertSafetyTests : IDisposable
{
    private sealed class MemoryHandler(string type) : ActionHandlerBase
    {
        public override string Type => type;
        public readonly Dictionary<string, string> Values = new() { ["A"] = "new", ["B"] = "new" };
        public readonly List<string> Writes = [];
        private JsonNode? _restoredDns;
        public bool IgnoreWrites;
        public override IEnumerable<string> Validate(JsonObject action) => [];
        protected override string Describe(JsonObject action) => J.Req(action, "name");
        public override void Apply(ActionInstance instance, SystemContext ctx) => throw new NotSupportedException();
        public override DetectResult Detect(ActionInstance instance, SystemContext ctx)
        {
            var value = Values[Describe(instance.Action)];
            return new(value == "new" ? DetectState.Applied : DetectState.NotApplied, value,
                Type == "dnsServers"
                    ? _restoredDns ?? new JsonObject { ["staticV4"] = value, ["staticV6"] = "changed" }
                    : new JsonObject { ["value"] = value });
        }
        public override void Revert(JsonObject action, JsonNode? before, SystemContext ctx)
        {
            var key = Describe(action);
            Writes.Add(key);
            if (Type == "dnsServers") _restoredDns = before;
            if (!IgnoreWrites) Values[key] = J.Str(before, "value") ?? "missing";
        }
    }

    private readonly JournalStore _store = new(Directory.CreateTempSubdirectory("WinOpt-Revert-").FullName);
    public void Dispose() => Directory.Delete(_store.Directory, true);
    private TweakEngine Engine(MemoryHandler handler) =>
        new(new HandlerRegistry().Register(handler), new SystemContext(), _store) { SideEffects = false };

    private string Save(MemoryHandler handler, params string[] names)
    {
        var path = _store.NewPath("test");
        var journal = new JournalFile();
        foreach (var name in names)
            journal.Entries.Add(new JournalEntry
            {
                Key = name, Action = new JsonObject { ["type"] = handler.Type, ["name"] = name },
                Before = new JsonObject { ["value"] = "old" }
            });
        _store.Save(path, journal);
        return path;
    }

    [Fact]
    public void RetrySkipsCompletedChangesEvenIfUserReappliedTheSameValue()
    {
        var handler = new MemoryHandler("memory");
        var path = Save(handler, "A", "B");
        handler.Values["A"] = "external";
        Assert.True(Engine(handler).Revert(path).HasFailures);
        Assert.Equal("old", handler.Values["B"]);
        Assert.Equal("A", Assert.Single(_store.Load(path).Entries).Key);
        handler.Values["A"] = handler.Values["B"] = "new";
        Assert.False(Engine(handler).Revert(path).HasFailures);
        Assert.Equal("new", handler.Values["B"]);
        Assert.Equal(new[] { "B", "A" }, handler.Writes);
        Assert.Equal(2, _store.Load(path + ".reverted").RevertedEntries.Count);
    }

    [Fact]
    public void SilentFailureRemainsActiveForRetry()
    {
        var handler = new MemoryHandler("memory") { IgnoreWrites = true };
        var path = Save(handler, "A");
        Assert.True(Engine(handler).Revert(path).HasFailures);
        Assert.Single(_store.Load(path).Entries);
        handler.IgnoreWrites = false;
        Assert.False(Engine(handler).Revert(path).HasFailures);
    }

    [Fact]
    public void IncompleteRegistrySnapshotCannotBeTreatedAsAnAbsentValue()
    {
        var handler = new MemoryHandler("registry");
        var path = Save(handler, "A");
        Assert.True(Engine(handler).Revert(path).HasFailures);
        Assert.Empty(handler.Writes);
    }

    [Fact]
    public void IPv4OnlyChangeDoesNotOverwriteLaterIPv6Preferences()
    {
        var handler = new MemoryHandler("dnsServers");
        var path = Save(handler, "A");
        var journal = _store.Load(path);
        journal.Entries[0].Before = new JsonObject { ["staticV4"] = "192.0.2.1", ["staticV6"] = "" };
        _store.Save(path, journal);
        Assert.True(Engine(handler).Revert(path).HasFailures);
        Assert.Empty(handler.Writes);
    }

    [Theory]
    [InlineData("""{"staticV4":"192.0.2.1"}""")]
    [InlineData("""{"staticV6":"2001:db8::1"}""")]
    [InlineData("""{"staticV4":"","staticV6":null}""")]
    [InlineData("""{"staticV4":false,"staticV6":""}""")]
    [InlineData("""{"staticV4":"192.0.2.1,invalid","staticV6":""}""")]
    [InlineData("""{"staticV4":"","staticV6":"192.0.2.1"}""")]
    [InlineData("""{"staticV4":";","staticV6":""}""")]
    public void InvalidDnsSnapshotNeverTriggersPartialWritesOrDhcpFallback(string snapshot)
    {
        var handler = new MemoryHandler("dnsServers");
        var path = Save(handler, "A");
        var journal = _store.Load(path);
        journal.Entries[0].Action["ipv6"] = new JsonArray("2001:db8::2");
        journal.Entries[0].Before = JsonNode.Parse(snapshot);
        _store.Save(path, journal);
        Assert.True(Engine(handler).Revert(path).HasFailures);
        Assert.Empty(handler.Writes);
        Assert.Single(_store.Load(path).Entries);
    }

    [Fact]
    public void DnsSnapshotAllowsExplicitDhcpAndMultipleAddresses()
    {
        var handler = new MemoryHandler("dnsServers");
        var path = Save(handler, "A");
        var journal = _store.Load(path);
        journal.Entries[0].Action["ipv6"] = new JsonArray("2001:db8::2");
        journal.Entries[0].Before = new JsonObject { ["staticV4"] = "", ["staticV6"] = "2001:db8::1, 2001:db8::3" };
        _store.Save(path, journal);
        Assert.False(Engine(handler).Revert(path).HasFailures);
        Assert.Single(handler.Writes);
    }

    [Fact]
    public void NewJournalsAreUniqueBeforeSavingAndUnknownFormatsAreRejected()
    {
        var path = _store.NewPath("test");
        Assert.NotEqual(path, _store.NewPath("test"));
        _store.Save(path, new JournalFile { Format = 42 });
        Assert.Throws<InvalidDataException>(() => _store.Load(path));
    }
}
