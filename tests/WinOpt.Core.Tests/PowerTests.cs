using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Handlers;

namespace WinOpt.Core.Tests;

public sealed class PowerTests : IDisposable
{
    private sealed class FakePower : IPowerStore
    {
        public Guid Active { get; set; } = Guid.NewGuid();
        public Guid? Missing { get; set; }
        public bool FailActivation { get; set; }
        public uint? Minimum { get; set; } = 5;
        public Dictionary<(Guid, bool), uint> Values { get; } = new();
        public string? Name(Guid plan) => plan == Missing ? null : "Test";
        public void Activate(Guid plan)
        {
            if (FailActivation) throw new InvalidOperationException("Test");
            Active = plan;
        }
        public uint? Read(Guid plan, Guid group, Guid setting, bool battery) =>
            setting == new Guid("893dee8e-2bef-41e0-89c6-b55d0929964c") ? Minimum : Values.GetValueOrDefault((plan, battery), 90u);
        public void Write(Guid plan, Guid group, Guid setting, bool battery, uint value) =>
            Values[(plan, battery)] = value;
    }

    private readonly FakePower _power = new();
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "winopt-power-" + Guid.NewGuid().ToString("N"));
    private readonly TweakEngine _engine;
    private readonly List<TweakDef> _tweaks;

    public PowerTests()
    {
        var handlers = HandlerRegistry.CreateDefault().Register(new PowerPlanHandler(_power))
            .Register(new PowerSettingHandler(_power));
        _engine = new(handlers, new SystemContext(), new JournalStore(_dir)) { SideEffects = false };
        _tweaks = CatalogLoader.LoadDirectory(Path.Combine(AppContext.BaseDirectory, "catalogs"), handlers)
            .AllTweaks.ToList();
    }
    public void Dispose()
    {
        if (Directory.Exists(_dir)) Directory.Delete(_dir, true);
    }
    private TweakDef Get(string id) => _tweaks.Single(t => t.Id == id);

    [Fact]
    public void CpuLimitRevertsAndHonorsMinimum()
    {
        var limit = Get("power.cpu.ac.85");
        var result = _engine.Apply([limit], new());
        Assert.Equal(85u, _power.Values[(_power.Active, false)]);
        Assert.False(_engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal(90u, _power.Values[(_power.Active, false)]);
        _power.Minimum = 95;
        Assert.Equal(TweakState.NotApplicable, _engine.AuditOne(limit).State);
        _power.Minimum = null;
        Assert.Equal(TweakState.NotApplicable, _engine.AuditOne(limit).State);
        limit.Actions.Single()["ac"] = 101;
        Assert.NotEmpty(new PowerSettingHandler(_power).Validate(limit.Actions.Single()));
    }

    [Fact]
    public void PlanSwitchRestoresCustomPlan()
    {
        var original = _power.Active;
        var high = Get("power.plan.high");
        var result = _engine.Apply([high], new());
        Assert.Equal(Guid.Parse(J.Req(high.Actions.Single(), "scheme")), _power.Active);
        Assert.False(_engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal(original, _power.Active);
    }

    [Fact]
    public void UnknownPlanIsSkipped()
    {
        var high = Get("power.plan.high");
        _power.Missing = Guid.Parse(J.Req(high.Actions.Single(), "scheme"));
        Assert.Equal(TweakState.NotApplicable, _engine.AuditOne(high).State);
        Assert.Null(_engine.Apply([high], new()).JournalPath);
    }

    [Theory]
    [InlineData(false, "power.display.ac.15", 900)]
    [InlineData(true, "power.display.dc.2", 120)]
    public void TimerRevertsOriginalPlanWithoutSwitching(bool battery, string id, int seconds)
    {
        var timer = Get(id);
        timer.Conditions = null; // Exercise DC even on CI machines without a battery.
        var original = _power.Active;
        var preview = _engine.Apply([timer], new() { DryRun = true });
        Assert.Empty(_power.Values);
        Assert.Null(preview.JournalPath);
        Assert.Equal(original, preview.PowerScheme);
        var result = _engine.Apply([timer], new() { ExpectedPowerScheme = preview.PowerScheme });
        Assert.Equal((uint)seconds, _power.Values[(original, battery)]);
        Assert.Single(_power.Values);
        var other = _power.Active = Guid.NewGuid();
        Assert.False(_engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal(other, _power.Active);
        Assert.Equal(90u, _power.Values[(original, battery)]);
        Assert.Single(_power.Values);
    }

    [Fact]
    public void PlanChangeAfterPreviewCancelsWrite()
    {
        var timer = Get("power.sleep.ac.30");
        var preview = _engine.Apply([timer], new() { DryRun = true });
        _power.Active = Guid.NewGuid();
        Assert.Throws<InvalidOperationException>(() =>
            _engine.Apply([timer], new() { ExpectedPowerScheme = preview.PowerScheme }));
        Assert.Empty(_power.Values);
    }

    [Fact]
    public void FailedActivationRestoresTimer()
    {
        _power.FailActivation = true;
        Assert.True(_engine.Apply([Get("power.sleep.ac.30")], new()).HasFailures);
        Assert.Equal(90u, _power.Values[(_power.Active, false)]);
    }

    [Theory]
    [InlineData("power.usb.ac.1", "power.usb.ac.0")]
    [InlineData("power.boost.ac.1", "power.boost.ac.0")]
    [InlineData("power.aspm.dc.1", "power.aspm.dc.2")]
    [InlineData("power.plan.high", "power.plan.saver")]
    [InlineData("power.plan.high", "power.sleep.ac.30")]
    [InlineData("power.cpu.ac.85", "power.cpu.ac.100")]
    [InlineData("power.sleep.ac.30", "power.sleep.ac.60")]
    [InlineData("gaming.mode.on", "gaming.mode.off")]
    public void ConflictsRejectedBeforeWrite(string left, string right)
    {
        Assert.Throws<ArgumentException>(() => _engine.Apply([Get(left), Get(right)], new() { DryRun = true }));
    }

    [Theory]
    [InlineData("{\"ac\":1,\"dc\":2}")]
    [InlineData("{\"dc\":-1}")]
    [InlineData("{\"ac\":1.5}")]
    [InlineData("{}")]
    public void InvalidSourcesAreRejected(string json)
    {
        var action = JsonNode.Parse(json)!.AsObject();
        action["subgroup"] = Guid.NewGuid().ToString();
        action["setting"] = Guid.NewGuid().ToString();
        Assert.NotEmpty(new PowerSettingHandler(_power).Validate(action));
    }
}
