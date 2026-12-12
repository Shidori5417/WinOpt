using System.Text.Json.Nodes;
using WinOpt.Core.Engine;

namespace WinOpt.Core.Handlers;

internal sealed class StartupEntryHandler(IStartupStore store) : ActionHandlerBase
{
    public override string Type => "startupEntry";
    public override IEnumerable<string> Validate(JsonObject a)
    {
        foreach (var key in new[] { "name", "fingerprint", "target", "expected" })
            if (string.IsNullOrWhiteSpace(J.Str(a, key))) yield return $"{key} eksik";
        if (J.Str(a, "source") is not ("user" or "folder" or "service")) yield return "Geçersiz kayıt kaynağı";
    }

    protected override bool RequiresAdmin(JsonObject a) => J.Str(a, "source") == "service";
    protected override string Describe(JsonObject a) =>
        $"{J.Req(a, "name")} • {StartupEntry.Display(J.Req(a, "expected"))} → {StartupEntry.Display(J.Req(a, "target"))}";

    private (StartupEntry Entry, byte[]? Bytes) Check(JsonObject a)
    {
        var current = store.Read(J.Req(a, "source"), J.Req(a, "name"));
        var row = current.Entry;
        if (!row.Editable || row.Fingerprint != J.Req(a, "fingerprint") ||
            !row.Options.Contains(J.Req(a, "target")) || !row.Options.Contains(J.Req(a, "expected")))
            throw new InvalidOperationException("Kayıt değişti veya düzenlenemiyor. Yeniden tarayın.");
        return current;
    }

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var (row, bytes) = Check(a);
        var done = row.Mode == J.Req(a, "target");
        if (!done && !row.IsService)
            a["written"] = Convert.ToBase64String(StartupManager.Encode(J.Req(a, "target")));
        if (!done && row.Mode != J.Req(a, "expected")) throw new InvalidOperationException("Başlangıç türü değişti.");
        return new(done ? DetectState.Applied : DetectState.NotApplied, StartupEntry.Display(row.Mode),
            new JsonObject { ["mode"] = row.Mode, ["bytes"] = bytes == null ? null : Convert.ToBase64String(bytes) });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var (row, prior) = Check(a);
        if (row.Mode != J.Req(a, "expected")) throw new InvalidOperationException("Başlangıç türü değişti.");
        var target = J.Req(a, "target");
        var bytes = row.IsService ? null : J.Str(a, "written") is string data ? Convert.FromBase64String(data) : StartupManager.Encode(target);
        if (bytes != null) a["written"] = Convert.ToBase64String(bytes);
        try
        {
            store.Write(row.Source, row.Name, target, bytes);
            if (Check(a).Entry.Mode != target) throw new InvalidOperationException("Değişiklik doğrulanamadı.");
        }
        catch
        {
            if (row.IsService && Check(a).Entry.Mode != row.Mode)
                store.Write(row.Source, row.Name, row.Mode, prior);
            throw;
        }
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        var (row, current) = Check(a);
        var original = J.Req(a, "expected");
        var previous = J.Str(before, "bytes") is string value ? Convert.FromBase64String(value) : null;
        if (J.Str(before, "mode") != original || (!row.IsService && StartupManager.Decode(previous) != original))
            throw new InvalidOperationException("Önceki durum kaydı geçersiz.");
        if (row.Mode == original) return;
        if (row.Mode != J.Req(a, "target") || (!row.IsService &&
            (current == null || Convert.ToBase64String(current) != J.Req(a, "written"))))
            throw new InvalidOperationException("Sonradan değiştirilen ayar korunuyor.");
        store.Write(row.Source, row.Name, original, previous);
        if (Check(a).Entry.Mode != original) throw new InvalidOperationException("Geri alma doğrulanamadı.");
    }
}
