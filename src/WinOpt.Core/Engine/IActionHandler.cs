using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Engine;

/// <summary>
/// Bir eylem turunun (registry, service, scheduledTask, ...) uygulayicisi.
/// Kural: Detect GERCEK durumu okur (onbellek yok); Revert sadece journal'daki eylem + onceki durumla calisir,
/// boylece katalog degisse veya ag karti adi degisse bile geri alma mumkundur.
/// </summary>
public interface IActionHandler
{
    string Type { get; }
    IEnumerable<string> Validate(JsonObject action);
    IEnumerable<ActionInstance> Expand(TweakDef tweak, int index, JsonObject action, SystemContext ctx);
    DetectResult Detect(ActionInstance instance, SystemContext ctx);
    void Apply(ActionInstance instance, SystemContext ctx);
    void Revert(JsonObject action, JsonNode? before, SystemContext ctx);
}

public abstract class ActionHandlerBase : IActionHandler
{
    public abstract string Type { get; }
    public abstract IEnumerable<string> Validate(JsonObject action);
    public abstract DetectResult Detect(ActionInstance instance, SystemContext ctx);
    public abstract void Apply(ActionInstance instance, SystemContext ctx);
    public abstract void Revert(JsonObject action, JsonNode? before, SystemContext ctx);

    protected abstract string Describe(JsonObject action);
    protected virtual bool RequiresAdmin(JsonObject action) => true;

    public virtual IEnumerable<ActionInstance> Expand(TweakDef tweak, int index, JsonObject action, SystemContext ctx)
    {
        var forEach = J.Str(action, "forEach");
        if (string.IsNullOrEmpty(forEach))
        {
            var a = (JsonObject)action.DeepClone();
            yield return Make(tweak, index, a, $"{tweak.Id}#{index}");
            yield break;
        }

        foreach (var adapter in ctx.AdaptersFor(forEach))
        {
            var a = Placeholders.Resolve(action, adapter);
            a.Remove("forEach");
            yield return Make(tweak, index, a, $"{tweak.Id}#{index}@{adapter.Guid}");
        }
    }

    protected ActionInstance Make(TweakDef tweak, int index, JsonObject resolved, string key) => new()
    {
        TweakId = tweak.Id,
        ActionIndex = index,
        Key = key,
        Type = Type,
        Action = resolved,
        Label = Describe(resolved),
        RequiresAdmin = RequiresAdmin(resolved),
    };
}

/// <summary>JsonObject okuma yardimcilari.</summary>
public static class J
{
    public static string? Str(JsonObject o, string key)
    {
        var n = o[key];
        if (n is null) return null;
        if (n is JsonValue v && v.TryGetValue<string>(out var s)) return s;
        return n.ToJsonString();
    }

    public static string Req(JsonObject o, string key) =>
        Str(o, key) ?? throw new InvalidOperationException($"'{key}' alanı eksik");

    public static bool Bool(JsonObject o, string key, bool fallback)
    {
        var n = o[key];
        if (n is JsonValue v && v.TryGetValue<bool>(out var b)) return b;
        return fallback;
    }

    public static bool Bool(JsonNode? o, string key, bool fallback) => o is JsonObject jo ? Bool(jo, key, fallback) : fallback;

    public static string? Str(JsonNode? o, string key) => o is JsonObject jo ? Str(jo, key) : null;

    public static List<string> List(JsonObject o, string key) =>
        o[key] is JsonArray arr ? arr.Select(x => x?.ToString() ?? "").Where(x => x.Length > 0).ToList() : new List<string>();

    public static long? Long(JsonNode? o, string key)
    {
        if (o is not JsonObject jo || jo[key] is not JsonValue v) return null;
        // JsonValue.Create(int/uint/...) ile uretilenler TryGetValue<long> ile okunamaz; ham metinden oku.
        if (v.GetValueKind() == System.Text.Json.JsonValueKind.Number &&
            decimal.TryParse(v.ToJsonString(), System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var d))
            return (long)d;
        if (v.TryGetValue<string>(out var s) && long.TryParse(s, out var l)) return l;
        return null;
    }
}

/// <summary>{adapter.guid}, {adapter.name} yer tutucularini cozer.</summary>
public static class Placeholders
{
    public static JsonObject Resolve(JsonObject action, AdapterInfo adapter)
    {
        var clone = (JsonObject)action.DeepClone();
        Walk(clone, adapter);
        clone["adapterGuid"] = adapter.Guid;
        clone["adapterName"] = adapter.Name;
        return clone;
    }

    private static void Walk(JsonNode? node, AdapterInfo a)
    {
        switch (node)
        {
            case JsonObject o:
                foreach (var key in o.Select(p => p.Key).ToList())
                {
                    if (o[key] is JsonValue v && v.TryGetValue<string>(out var s)) o[key] = Sub(s, a);
                    else Walk(o[key], a);
                }
                break;
            case JsonArray arr:
                for (var i = 0; i < arr.Count; i++)
                {
                    if (arr[i] is JsonValue v && v.TryGetValue<string>(out var s)) arr[i] = Sub(s, a);
                    else Walk(arr[i], a);
                }
                break;
        }
    }

    private static string Sub(string s, AdapterInfo a) =>
        s.Replace("{adapter.guid}", a.Guid, StringComparison.OrdinalIgnoreCase)
         .Replace("{adapter.name}", a.Name, StringComparison.OrdinalIgnoreCase);
}
