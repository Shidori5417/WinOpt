using System.Runtime.InteropServices;
using System.ServiceProcess;
using System.Text.Json.Nodes;
using Microsoft.Win32;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Handlers;

/// <summary>
/// { "type":"scheduledTask", "path":"\\Microsoft\\Windows\\Maps\\", "name":"MapsToastTask" }  -> gorevi devre disi birakir.
/// "name" verilmezse "path" klasorundeki tum gorevler (alt klasorler dahil) hedeflenir (ornek: \SoftLanding\).
/// </summary>
public sealed class ScheduledTaskHandler : ActionHandlerBase
{
    public override string Type => "scheduledTask";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        var p = J.Str(a, "path");
        if (string.IsNullOrEmpty(p) || !p.StartsWith('\\')) yield return "path '\\' ile başlamalı";
    }

    protected override string Describe(JsonObject a) => $"Görev {J.Str(a, "path")}{J.Str(a, "name")}";

    public override IEnumerable<ActionInstance> Expand(TweakDef tweak, int index, JsonObject action, SystemContext ctx)
    {
        if (!string.IsNullOrEmpty(J.Str(action, "name")))
        {
            foreach (var i in base.Expand(tweak, index, action, ctx)) yield return i;
            yield break;
        }

        foreach (var (folder, name) in EnumerateFolder(J.Req(action, "path")))
        {
            var a = (JsonObject)action.DeepClone();
            a["path"] = folder;
            a["name"] = name;
            yield return Make(tweak, index, a, $"{tweak.Id}#{index}:{folder}{name}");
        }
    }

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var task = GetTask(J.Req(inst.Action, "path"), J.Req(inst.Action, "name"));
        if (task is null) return DetectResult.NotApplicable("Görev bu sistemde yok");
        bool enabled = task.Enabled;
        return new DetectResult(enabled ? DetectState.NotApplied : DetectState.Applied,
            enabled ? "Etkin" : "Devre dışı", new JsonObject { ["enabled"] = enabled });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var task = GetTask(J.Req(inst.Action, "path"), J.Req(inst.Action, "name")) ?? throw new InvalidOperationException("Görev bulunamadı");
        task.Enabled = false;
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        var task = GetTask(J.Req(a, "path"), J.Req(a, "name")) ?? throw new InvalidOperationException("Görev artık yok");
        task.Enabled = J.Bool(before, "enabled", true);
    }

    // ---------------------------------------------------------------- Task Scheduler COM
    private static dynamic Connect()
    {
        var t = System.Type.GetTypeFromProgID("Schedule.Service") ?? throw new InvalidOperationException("Task Scheduler COM yok");
        dynamic svc = Activator.CreateInstance(t)!;
        svc.Connect();
        return svc;
    }

    private static string FolderPath(string p)
    {
        var trimmed = p.TrimEnd('\\');
        return trimmed.Length == 0 ? "\\" : trimmed;
    }

    private static dynamic? GetTask(string folder, string name)
    {
        try { return Connect().GetFolder(FolderPath(folder)).GetTask(name); }
        catch (COMException) { return null; }
        catch (FileNotFoundException) { return null; }
        catch (DirectoryNotFoundException) { return null; }
    }

    internal static List<(string Folder, string Name)> EnumerateFolder(string folder)
    {
        var result = new List<(string, string)>();
        dynamic root;
        try { root = Connect().GetFolder(FolderPath(folder)); }
        catch (Exception ex) when (ex is COMException or FileNotFoundException or DirectoryNotFoundException) { return result; }
        Walk(root, result);
        return result;
    }

    private static void Walk(dynamic folder, List<(string, string)> acc)
    {
        string path = folder.Path;
        var prefix = path == "\\" ? "\\" : path + "\\";
        dynamic tasks = folder.GetTasks(1); // TASK_ENUM_HIDDEN
        int count = tasks.Count;
        for (var i = 1; i <= count; i++) acc.Add((prefix, (string)tasks[i].Name));
        dynamic subs = folder.GetFolders(0);
        int fc = subs.Count;
        for (var i = 1; i <= fc; i++) Walk(subs[i], acc);
    }
}

/// <summary>{ "type":"service", "name":"InventorySvc", "startup":"disabled|manual|automatic|automaticDelayed", "stop":true }</summary>
public sealed class ServiceHandler : ActionHandlerBase
{
    private static readonly string[] Startups = { "automatic", "automaticDelayed", "manual", "disabled" };
    public override string Type => "service";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        if (string.IsNullOrEmpty(J.Str(a, "name"))) yield return "name eksik";
        if (!Startups.Contains(J.Str(a, "startup"))) yield return $"geçersiz startup: {J.Str(a, "startup")}";
    }

    protected override string Describe(JsonObject a) => $"Servis {J.Str(a, "name")} -> {J.Str(a, "startup")}";

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var name = J.Req(inst.Action, "name");
        var startup = ReadStartup(name);
        if (startup is null) return DetectResult.NotApplicable("Servis bu sistemde yok");
        var running = IsRunning(name);
        var desired = J.Req(inst.Action, "startup");
        return new DetectResult(startup == desired ? DetectState.Applied : DetectState.NotApplied,
            startup + (running ? " (çalışıyor)" : ""), new JsonObject { ["startup"] = startup, ["running"] = running });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var name = J.Req(inst.Action, "name");
        var startup = J.Req(inst.Action, "startup");
        Native.SetServiceStartup(name, startup);
        if (startup == "disabled" && J.Bool(inst.Action, "stop", true)) TryStop(name);
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        var name = J.Req(a, "name");
        Native.SetServiceStartup(name, J.Str(before, "startup") ?? "manual");
        if (J.Bool(before, "running", false)) TryStart(name);
    }

    internal static string? ReadStartup(string name)
    {
        using var k = Registry.LocalMachine.OpenSubKey($@"SYSTEM\CurrentControlSet\Services\{name}");
        if (k?.GetValue("Start") is not int start) return null;
        var delayed = k.GetValue("DelayedAutostart") is int d && d == 1;
        return start switch
        {
            0 => "boot", 1 => "system", 2 => delayed ? "automaticDelayed" : "automatic", 3 => "manual", 4 => "disabled", _ => start.ToString(),
        };
    }

    private static bool IsRunning(string name)
    {
        try { using var sc = new ServiceController(name); return sc.Status == ServiceControllerStatus.Running; }
        catch (InvalidOperationException) { return false; }
    }

    private static void TryStop(string name)
    {
        try
        {
            using var sc = new ServiceController(name);
            if (sc.Status is ServiceControllerStatus.Stopped or ServiceControllerStatus.StopPending) return;
            sc.Stop();
            sc.WaitForStatus(ServiceControllerStatus.Stopped, TimeSpan.FromSeconds(15));
        }
        catch (Exception) { /* durdurulamazsa bir sonraki aciliste devre disi kalir */ }
    }

    private static void TryStart(string name)
    {
        try
        {
            using var sc = new ServiceController(name);
            if (sc.Status == ServiceControllerStatus.Running) return;
            sc.Start();
            sc.WaitForStatus(ServiceControllerStatus.Running, TimeSpan.FromSeconds(15));
        }
        catch (Exception) { /* tetiklemeli servisler kendiliginden baslar */ }
    }
}

/// <summary>
/// Etkin guc planinda bir ayar (prizdeyken / AC).
/// { "type":"powerSetting", "subgroup":"guid", "setting":"guid", "ac": 0 }
/// </summary>
public sealed class PowerSettingHandler : ActionHandlerBase
{
    public override string Type => "powerSetting";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        if (!Guid.TryParse(J.Str(a, "subgroup"), out _)) yield return "subgroup GUID değil";
        if (!Guid.TryParse(J.Str(a, "setting"), out _)) yield return "setting GUID değil";
        if (J.Long(a, "ac") is null) yield return "ac eksik";
    }

    protected override string Describe(JsonObject a) => $"Güç ayarı {J.Str(a, "setting")} (AC)";

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var (scheme, sub, set) = Ids(inst.Action);
        var rc = Native.PowerReadACValueIndex(IntPtr.Zero, ref scheme, ref sub, ref set, out var value);
        if (rc != 0) return DetectResult.NotApplicable($"Güç ayarı okunamadı (kod {rc})");
        var desired = (uint)J.Long(inst.Action, "ac")!.Value;
        return new DetectResult(value == desired ? DetectState.Applied : DetectState.NotApplied, value.ToString(),
            new JsonObject { ["ac"] = value, ["scheme"] = scheme.ToString() });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx) =>
        Write(inst.Action, (uint)J.Long(inst.Action, "ac")!.Value, null);

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx) =>
        Write(a, (uint)(J.Long(before, "ac") ?? 0), J.Str(before, "scheme"));

    private static void Write(JsonObject a, uint value, string? schemeOverride)
    {
        var (scheme, sub, set) = Ids(a);
        if (Guid.TryParse(schemeOverride, out var s)) scheme = s;
        var rc = Native.PowerWriteACValueIndex(IntPtr.Zero, ref scheme, ref sub, ref set, value);
        if (rc != 0) throw new InvalidOperationException($"Güç ayarı yazılamadı (kod {rc})");
        var active = Native.GetActivePowerScheme();
        Native.PowerSetActiveScheme(IntPtr.Zero, ref active);
    }

    private static (Guid Scheme, Guid Sub, Guid Setting) Ids(JsonObject a) =>
        (Native.GetActivePowerScheme(), Guid.Parse(J.Req(a, "subgroup")), Guid.Parse(J.Req(a, "setting")));
}
