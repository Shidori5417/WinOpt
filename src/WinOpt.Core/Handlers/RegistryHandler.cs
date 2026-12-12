using System.Globalization;
using System.Text.Json.Nodes;
using Microsoft.Win32;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Handlers;

/// <summary>
/// { "type":"registry", "path":"HKCU\\...", "name":"Deger" ("" = varsayilan deger), "kind":"DWord|QWord|String|ExpandString|MultiString|Binary",
///   "value": ..., "removeKeyOnRevert":"HKCU\\..." (ops.), "forEach":"physicalAdapter|physicalAdapterUp" (ops.) }
/// </summary>
public sealed class RegistryHandler : ActionHandlerBase
{
    private static readonly string[] Kinds = { "DWord", "QWord", "String", "ExpandString", "MultiString", "Binary" };
    public override string Type => "registry";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        var path = J.Str(a, "path");
        if (string.IsNullOrEmpty(path)) yield return "path eksik";
        else if (!path.Contains("{adapter.") && !RegistryPath.TryParse(path, out _, out _)) yield return $"geçersiz path: {path}";
        if (!a.ContainsKey("name")) yield return "name eksik (varsayılan değer için \"\")";
        var kind = J.Str(a, "kind");
        if (kind is null || !Kinds.Contains(kind)) yield return $"geçersiz kind: {kind}";
        if (!a.ContainsKey("value")) yield return "value eksik";
        else
        {
            string? err = null;
            try { ToRegistryValue(a["value"], kind ?? "String"); } catch (Exception ex) { err = ex.Message; }
            if (err is not null) yield return $"value '{kind}' türüne çevrilemiyor: {err}";
        }
    }

    protected override string Describe(JsonObject a)
    {
        var name = J.Str(a, "name");
        return $"{J.Str(a, "path")}\\{(string.IsNullOrEmpty(name) ? "(Varsayılan)" : name)}";
    }

    protected override bool RequiresAdmin(JsonObject a) => !RegistryPath.IsCurrentUser(J.Str(a, "path") ?? "");

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var (hive, sub) = RegistryPath.Parse(J.Req(a, "path"));
        var name = J.Str(a, "name") ?? "";
        var kind = Enum.Parse<RegistryValueKind>(J.Req(a, "kind"));
        var desired = Normalize(ToRegistryValue(a["value"], kind.ToString()), kind);

        using var root = RegistryPath.OpenBase(hive);
        using var key = root.OpenSubKey(sub, false);
        var before = new JsonObject { ["keyExisted"] = key is not null, ["exists"] = false };
        if (key is null || !key.GetValueNames().Contains(name, StringComparer.OrdinalIgnoreCase))
            return new DetectResult(DetectState.NotApplied, "Tanımlı değil (Windows varsayılanı)", before);

        var curKind = key.GetValueKind(name);
        var cur = key.GetValue(name, null, RegistryValueOptions.DoNotExpandEnvironmentNames);
        before["exists"] = true;
        before["kind"] = curKind.ToString();
        before["value"] = ToJson(cur, curKind);

        var curNorm = Normalize(cur, curKind);
        var applied = curKind == kind && curNorm == desired;
        return new DetectResult(applied ? DetectState.Applied : DetectState.NotApplied,
            curKind == kind ? curNorm : $"{curNorm} ({curKind})", before);
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var (hive, sub) = RegistryPath.Parse(J.Req(a, "path"));
        var kind = Enum.Parse<RegistryValueKind>(J.Req(a, "kind"));
        using var root = RegistryPath.OpenBase(hive);
        using var key = root.CreateSubKey(sub, true) ?? throw new InvalidOperationException($"Anahtar oluşturulamadı: {sub}");
        key.SetValue(J.Str(a, "name") ?? "", ToRegistryValue(a["value"], kind.ToString()), kind);
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        var (hive, sub) = RegistryPath.Parse(J.Req(a, "path"));
        var name = J.Str(a, "name") ?? "";
        using var root = RegistryPath.OpenBase(hive);

        if (J.Bool(before, "exists", false))
        {
            var kind = Enum.Parse<RegistryValueKind>(J.Str(before, "kind") ?? "String");
            using var key = root.CreateSubKey(sub, true)!;
            key.SetValue(name, ToRegistryValue(before!["value"], kind.ToString()), kind);
            return;
        }

        using (var key = root.OpenSubKey(sub, true))
        {
            if (key?.GetValueNames().Contains(name, StringComparer.OrdinalIgnoreCase) == true) key.DeleteValue(name, false);
        }
        if (J.Bool(before, "keyExisted", true)) return;

        // Anahtari biz olusturduk: temizle
        var removeKey = J.Str(a, "removeKeyOnRevert");
        using (var key = root.OpenSubKey(sub, false))
        {
            if (key is null || key.ValueCount > 0 || key.SubKeyCount > 0) return;
        }
        root.DeleteSubKey(sub, false);
        if (!string.IsNullOrEmpty(removeKey))
        {
            var (rh, rs) = RegistryPath.Parse(removeKey);
            if (rh != hive || !string.Equals(Path.GetDirectoryName(sub), rs, StringComparison.OrdinalIgnoreCase)) return;
            using var parent = root.OpenSubKey(rs, false);
            if (parent is { ValueCount: 0, SubKeyCount: 0 }) root.DeleteSubKey(rs, false);
        }
    }

    // ---------------------------------------------------------------- donusumler
    internal static object ToRegistryValue(JsonNode? node, string kind)
    {
        switch (kind)
        {
            case "DWord":
            {
                var l = ToLong(node);
                if (l < int.MinValue || l > uint.MaxValue) throw new ArgumentOutOfRangeException(nameof(node), "DWord aralığı dışında");
                return unchecked((int)(uint)(l & 0xFFFFFFFF));
            }
            case "QWord": return ToLong(node);
            case "MultiString":
                return node is JsonArray arr ? arr.Select(x => x?.ToString() ?? "").ToArray() : new[] { node?.ToString() ?? "" };
            case "Binary":
            {
                if (node is JsonArray barr) return barr.Select(x => (byte)ToLong(x)).ToArray();
                var hex = (node?.ToString() ?? "").Replace(" ", "").Replace(",", "");
                return Convert.FromHexString(hex);
            }
            default:
                return node is JsonValue v && v.TryGetValue<string>(out var s) ? s : node?.ToJsonString() ?? "";
        }
    }

    private static long ToLong(JsonNode? node)
    {
        if (node is JsonValue v)
        {
            // Not: kodda JsonValue.Create(int) ile uretilen degerler TryGetValue<long> ile okunamaz; ham JSON metninden oku.
            if (v.GetValueKind() == System.Text.Json.JsonValueKind.Number)
                return (long)decimal.Parse(v.ToJsonString(), NumberStyles.Float, CultureInfo.InvariantCulture);
            if (v.TryGetValue<string>(out var s))
            {
                s = s.Trim();
                if (s.StartsWith("0x", StringComparison.OrdinalIgnoreCase))
                    return long.Parse(s[2..], NumberStyles.HexNumber, CultureInfo.InvariantCulture);
                return long.Parse(s, CultureInfo.InvariantCulture);
            }
        }
        throw new FormatException($"Sayıya çevrilemiyor: {node?.ToJsonString()}");
    }

    internal static JsonNode? ToJson(object? value, RegistryValueKind kind) => value switch
    {
        null => null,
        int i when kind == RegistryValueKind.DWord => JsonValue.Create((long)unchecked((uint)i)),
        long l => JsonValue.Create(l),
        string[] arr => new JsonArray(arr.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray()),
        byte[] b => JsonValue.Create(Convert.ToHexString(b)),
        _ => JsonValue.Create(value.ToString()),
    };

    internal static string Normalize(object? value, RegistryValueKind kind) => value switch
    {
        null => "",
        int i => unchecked((uint)i).ToString(CultureInfo.InvariantCulture),
        long l => l.ToString(CultureInfo.InvariantCulture),
        string[] arr => string.Join("\n", arr),
        byte[] b => Convert.ToHexString(b),
        _ => value.ToString() ?? "",
    };
}
