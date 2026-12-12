using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;

namespace WinOpt.Core.Handlers;

public sealed class GpuPreferenceHandler : ActionHandlerBase
{
    private readonly string _key;
    public GpuPreferenceHandler() : this(@"HKCU\Software\Microsoft\DirectX\UserGpuPreferences") { }
    internal GpuPreferenceHandler(string key) => _key = key;
    private static readonly string[] Modes = ["Windows seçsin", "Güç tasarrufu", "Yüksek performans"];
    private readonly RegistryHandler _registry = new();
    public override string Type => "gpuPreference";
    protected override bool RequiresAdmin(JsonObject action) => false;

    public static IEnumerable<TweakDef> ForGame(string path)
    {
        if (!IsExecutable(path) || !File.Exists(path))
            throw new ArgumentException("Oyunun mevcut .exe dosyasını seçin.");
        for (var mode = 0; mode < Modes.Length; mode++)
        {
            yield return new TweakDef
            {
                Id = $"gaming.gpu.{mode}", Title = $"GPU • {Modes[mode]}",
                Description = path, Category = "Oyun başına GPU tercihi", CatalogId = "gaming",
                ExclusiveGroup = "gaming.gpu",
                Breaks = mode == 2 ? "Pil tüketimi artabilir. Tercih, donanım ve sürücü desteğine bağlıdır." : null,
                Actions = [new JsonObject { ["type"] = "gpuPreference", ["exe"] = path, ["mode"] = mode }]
            };
        }
    }

    private static bool IsExecutable(string? path) => !string.IsNullOrWhiteSpace(path)
        && Path.IsPathFullyQualified(path) && path.EndsWith(".exe", StringComparison.OrdinalIgnoreCase);

    public override IEnumerable<string> Validate(JsonObject a)
    {
        if (!IsExecutable(J.Str(a, "exe"))) yield return "Geçersiz oyun yolu";
        if (!int.TryParse(a["mode"]?.ToJsonString(), out var mode) || mode is < 0 or > 2)
            yield return "Geçersiz GPU tercihi";
    }

    private static int Mode(JsonObject a) => checked((int)J.Long(a, "mode")!.Value);
    protected override string Describe(JsonObject a) => $"{J.Req(a, "exe")} • {Modes[Mode(a)]}";

    private static bool IsGpu(string field) =>
        field.TrimStart().StartsWith("GpuPreference=", StringComparison.OrdinalIgnoreCase);

    internal static string Merge(string current, int mode)
    {
        var fields = current.Split(';', StringSplitOptions.RemoveEmptyEntries).Where(f => !IsGpu(f)).ToList();
        fields.Add($"GpuPreference={mode}");
        return string.Join(';', fields) + ";";
    }

    private JsonObject Entry(JsonObject a, string value) => new()
    {
        ["type"] = "registry", ["path"] = _key, ["name"] = J.Req(a, "exe"),
        ["kind"] = "String", ["value"] = value
    };

    private ActionInstance Instance(JsonObject a, string value, SystemContext ctx) =>
        _registry.Expand(new TweakDef(), 0, Entry(a, value), ctx).Single();

    private DetectResult Read(JsonObject a, SystemContext ctx)
    {
        var result = _registry.Detect(Instance(a, "", ctx), ctx);
        if (J.Bool(result.Before, "exists", false) && J.Str(result.Before, "kind") != "String")
            throw new InvalidOperationException("Beklenmeyen GPU kayıt türü.");
        return result;
    }

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var before = Read(a, ctx).Before;
        var current = J.Str(before, "value") ?? "";
        var fields = current.Split(';').Where(IsGpu).ToArray();
        var mode = fields.Length == 0 ? 0 :
            fields.Length == 1 && int.TryParse(fields[0].Split('=', 2)[1], out var parsed) ? parsed : -1;
        a["observed"] = current;
        return new(mode == Mode(a) ? DetectState.Applied : DetectState.NotApplied,
            mode is >= 0 and <= 2 ? Modes[mode] : "Özel tercih", before);
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        if (!File.Exists(J.Req(a, "exe"))) throw new FileNotFoundException("Oyun dosyası bulunamadı.");
        var current = J.Str(Read(a, ctx).Before, "value") ?? "";
        if (current != J.Str(a, "observed")) throw new InvalidOperationException("Grafik ayarları değişti. Yeniden denetleyin.");
        _registry.Apply(Instance(a, Merge(current, Mode(a)), ctx), ctx);
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        var previous = J.Str(before, "value") ?? "";
        var current = J.Str(Read(a, ctx).Before, "value") ?? "";
        if (current == previous) return;
        if (current != Merge(previous, Mode(a)))
            throw new InvalidOperationException("Grafik ayarları sonradan değişti. Yeni tercihler korunuyor.");
        _registry.Revert(Entry(a, ""), before, ctx);
    }
}
