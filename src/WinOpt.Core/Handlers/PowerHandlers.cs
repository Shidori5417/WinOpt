using System.Text;
using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Handlers;

internal interface IPowerStore
{
    Guid Active { get; }
    string? Name(Guid plan);
    void Activate(Guid plan);
    uint? Read(Guid plan, Guid group, Guid setting, bool battery);
    void Write(Guid plan, Guid group, Guid setting, bool battery, uint value);
}

internal sealed class WindowsPowerStore : IPowerStore
{
    public Guid Active => Native.GetActivePowerScheme();

    public string? Name(Guid plan)
    {
        uint size = 0;
        var rc = Native.PowerReadFriendlyName(0, ref plan, 0, 0, null, ref size);
        if (rc is not (0 or 234) || size == 0) return null;
        var bytes = new byte[size];
        return Native.PowerReadFriendlyName(0, ref plan, 0, 0, bytes, ref size) == 0
            ? Encoding.Unicode.GetString(bytes).TrimEnd('\0') : null;
    }

    public void Activate(Guid plan)
    {
        var rc = Native.PowerSetActiveScheme(0, ref plan);
        if (rc != 0) throw new InvalidOperationException($"Güç planı etkinleştirilemedi (kod {rc}).");
    }

    public uint? Read(Guid plan, Guid group, Guid setting, bool battery)
    {
        uint value;
        var rc = battery
            ? Native.PowerReadDCValueIndex(0, ref plan, ref group, ref setting, out value)
            : Native.PowerReadACValueIndex(0, ref plan, ref group, ref setting, out value);
        return rc == 0 ? value : null;
    }

    public void Write(Guid plan, Guid group, Guid setting, bool battery, uint value)
    {
        var rc = battery
            ? Native.PowerWriteDCValueIndex(0, ref plan, ref group, ref setting, value)
            : Native.PowerWriteACValueIndex(0, ref plan, ref group, ref setting, value);
        if (rc != 0) throw new InvalidOperationException($"Güç ayarı yazılamadı (kod {rc}).");
    }
}

internal sealed class PowerPlanHandler(IPowerStore store) : ActionHandlerBase
{
    public PowerPlanHandler() : this(new WindowsPowerStore()) { }
    public override string Type => "powerPlan";
    public override IEnumerable<string> Validate(JsonObject a)
    {
        if (!Guid.TryParse(J.Str(a, "scheme"), out var id) || id == Guid.Empty)
            yield return "Geçersiz güç planı";
    }
    protected override string Describe(JsonObject a) => $"Güç planı: {store.Name(Target(a)) ?? "yüklü değil"}";
    private static Guid Target(JsonObject a) => Guid.Parse(J.Req(a, "scheme"));

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var target = Target(inst.Action);
        var active = store.Active;
        if (store.Name(target) == null) return DetectResult.NotApplicable("Bu güç planı cihazda bulunmuyor.");
        return new(active == target ? DetectState.Applied : DetectState.NotApplied,
            store.Name(active) ?? active.ToString(), new JsonObject { ["scheme"] = active.ToString() });
    }
    public override void Apply(ActionInstance inst, SystemContext ctx) => store.Activate(Target(inst.Action));
    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx) =>
        store.Activate(Guid.Parse(J.Str(before, "scheme") ?? throw new InvalidOperationException("Önceki plan eksik.")));
}

public sealed class PowerSettingHandler : ActionHandlerBase
{
    private static readonly Guid CpuMaximum = new("bc5038f7-23e0-4960-96da-33abaf5935ec");
    private static readonly Guid CpuMinimum = new("893dee8e-2bef-41e0-89c6-b55d0929964c");
    private readonly IPowerStore _store;
    public PowerSettingHandler() : this(new WindowsPowerStore()) { }
    internal PowerSettingHandler(IPowerStore store) => _store = store;
    public override string Type => "powerSetting";

    private static string Source(JsonObject a) => a.ContainsKey("dc") ? "dc" : "ac";
    private static uint Value(JsonNode? node, string key) =>
        uint.TryParse(node?[key]?.ToJsonString(), out var value) ? value :
            throw new InvalidOperationException($"Geçersiz güç değeri: {key}");

    public override IEnumerable<string> Validate(JsonObject a)
    {
        foreach (var key in new[] { "subgroup", "setting" })
            if (!Guid.TryParse(J.Str(a, key), out _)) yield return $"{key} GUID değil";
        if (a.ContainsKey("ac") == a.ContainsKey("dc") || !uint.TryParse(a[Source(a)]?.ToJsonString(), out var value))
            yield return "Tek bir geçerli ac veya dc değeri gerekli";
        else if (Guid.TryParse(J.Str(a, "setting"), out var setting) && setting == CpuMaximum && value > 100)
            yield return "İşlemci sınırı %100 değerini aşamaz.";
    }

    private static string Format(JsonObject a, uint value) => J.Str(a, "unit") switch
    {
        "seconds" => value == 0 ? "Hiçbir zaman" : value % 60 == 0 ? $"{value / 60} dk" : $"{value} sn",
        "percent" => $"%{value}",
        _ => value.ToString()
    };

    private bool LimitAllowed(Guid plan, Guid group, Guid setting, bool battery, uint value) =>
        setting != CpuMaximum || (value <= 100 && _store.Read(plan, group, CpuMinimum, battery) is uint minimum && minimum <= value);

    protected override string Describe(JsonObject a) =>
        $"{(Source(a) == "dc" ? "Pilde" : "Prizde")} • {Format(a, Value(a, Source(a)))}";

    public override IEnumerable<ActionInstance> Expand(TweakDef tweak, int index, JsonObject action, SystemContext ctx)
    {
        foreach (var inst in base.Expand(tweak, index, action, ctx))
        {
            inst.Action["resolvedPlan"] = _store.Active.ToString();
            yield return inst;
        }
    }

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var source = Source(a);
        var plan = Guid.Parse(J.Req(a, "resolvedPlan"));
        var group = Guid.Parse(J.Req(a, "subgroup"));
        var setting = Guid.Parse(J.Req(a, "setting"));
        if (!LimitAllowed(plan, group, setting, source == "dc", Value(a, source)))
            return DetectResult.NotApplicable("İşlemci alt sınırı okunamadı veya bu tercihten yüksek.");
        var current = _store.Read(plan, group, setting, source == "dc");
        if (current is not uint value) return DetectResult.NotApplicable("Güç ayarı okunamadı.");
        return new(value == Value(a, source) ? DetectState.Applied : DetectState.NotApplied,
            $"{_store.Name(plan) ?? plan.ToString()} • {Format(a, value)}",
            new JsonObject { [source] = value, ["scheme"] = plan.ToString() });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var plan = Guid.Parse(J.Req(a, "resolvedPlan"));
        if (_store.Active != plan) throw new InvalidOperationException("Etkin güç planı değişti. Yeniden denetleyin.");
        Write(a, plan, Value(a, Source(a)));
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx) =>
        Write(a, Guid.Parse(J.Str(before, "scheme") ?? throw new InvalidOperationException("Önceki plan eksik.")),
            Value(before, Source(a)));

    private void Write(JsonObject a, Guid plan, uint value)
    {
        var group = Guid.Parse(J.Req(a, "subgroup"));
        var setting = Guid.Parse(J.Req(a, "setting"));
        var battery = Source(a) == "dc";
        if (!LimitAllowed(plan, group, setting, battery, value))
            throw new InvalidOperationException("İşlemci sınırı etkin planla uyumlu değil.");
        var previous = _store.Read(plan, group, setting, battery) ?? throw new InvalidOperationException("Plan okunamadı.");
        _store.Write(plan, group, setting, battery, value);
        try
        {
            if (_store.Active == plan) _store.Activate(plan);
        }
        catch
        {
            _store.Write(plan, group, setting, battery, previous);
            throw;
        }
    }
}
