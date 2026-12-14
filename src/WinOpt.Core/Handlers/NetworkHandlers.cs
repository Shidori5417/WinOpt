using System.Management;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Text.Json.Nodes;
using Microsoft.Win32;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Handlers;

/// <summary>
/// Ag karti gelismis ozelligi (surucu ayari). Her fiziksel kart icin ayri ornek uretilir.
/// { "type":"netAdapterProperty", "keyword":"*EEE", "value":"0" }
/// Okuma/yazma surucu sinif anahtari uzerinden ve keyword TAM eslesmeyle yapilir (joker karakter yok).
/// Kartta olmayan, gizli (ParamDesc'siz) veya hedef degeri desteklemeyen ozellikler atlanir.
/// </summary>
public sealed class NetAdapterPropertyHandler : ActionHandlerBase
{
    public override string Type => "netAdapterProperty";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        if (string.IsNullOrEmpty(J.Str(a, "keyword"))) yield return "keyword eksik";
        if (J.Str(a, "value") is null) yield return "value eksik";
    }

    protected override string Describe(JsonObject a) =>
        $"{J.Str(a, "adapterName") ?? "?"}: {J.Str(a, "displayName") ?? J.Str(a, "keyword")}";

    public override IEnumerable<ActionInstance> Expand(TweakDef tweak, int index, JsonObject action, SystemContext ctx)
    {
        var keyword = J.Req(action, "keyword");
        var value = J.Req(action, "value");
        foreach (var adapter in ctx.PhysicalAdapters)
        {
            using var param = Registry.LocalMachine.OpenSubKey($@"{adapter.ClassKeyPath}\Ndi\Params\{keyword}");
            var desc = param?.GetValue("ParamDesc") as string;
            if (param is null || string.IsNullOrEmpty(desc)) continue;
            using (var en = param.OpenSubKey("enum"))
            {
                if (en is not null && !en.GetValueNames().Contains(value, StringComparer.OrdinalIgnoreCase)) continue;
            }
            var a = (JsonObject)action.DeepClone();
            a["adapterGuid"] = adapter.Guid;
            a["adapterName"] = adapter.Name;
            a["classKey"] = adapter.ClassKeyPath;
            a["displayName"] = desc;
            yield return Make(tweak, index, a, $"{tweak.Id}#{index}@{adapter.Guid}");
        }
    }

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var keyword = J.Req(a, "keyword");
        using var key = Registry.LocalMachine.OpenSubKey(J.Req(a, "classKey"));
        if (key is null) return DetectResult.NotApplicable("Ağ kartı bulunamadı");
        using var param = key.OpenSubKey($@"Ndi\Params\{keyword}");
        var raw = key.GetValue(keyword);
        var existed = raw is not null;
        var current = raw?.ToString() ?? param?.GetValue("default")?.ToString() ?? "";
        string? label = null;
        using (var en = param?.OpenSubKey("enum")) label = en?.GetValue(current) as string;

        var before = new JsonObject { ["existed"] = existed, ["value"] = raw?.ToString() };
        return new DetectResult(current == J.Req(a, "value") ? DetectState.Applied : DetectState.NotApplied,
            label is null ? current : $"{current} ({label})", before);
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        using var key = Registry.LocalMachine.OpenSubKey(J.Req(a, "classKey"), true) ?? throw new InvalidOperationException("Ağ kartı anahtarı yok");
        key.SetValue(J.Req(a, "keyword"), J.Req(a, "value"), RegistryValueKind.String);
        ctx.AdaptersToRestart.Add(J.Req(a, "adapterGuid"));
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        using var key = Registry.LocalMachine.OpenSubKey(J.Req(a, "classKey"), true) ?? throw new InvalidOperationException("Ağ kartı anahtarı yok");
        if (J.Bool(before, "existed", false)) key.SetValue(J.Req(a, "keyword"), J.Str(before, "value") ?? "", RegistryValueKind.String);
        else key.DeleteValue(J.Req(a, "keyword"), false);
        ctx.AdaptersToRestart.Add(J.Req(a, "adapterGuid"));
    }
}

/// <summary>
/// Bagli fiziksel kartlarin DNS sunuculari. { "type":"dnsServers", "ipv4":["1.1.1.1","1.0.0.1"], "ipv6":[...] }
/// Onceki durum: kartin statik DNS listesi (bos = DHCP'den aliyor). Geri almada aynen konur.
/// </summary>
public sealed class DnsServersHandler : ActionHandlerBase
{
    public override string Type => "dnsServers";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        var v4 = J.List(a, "ipv4");
        if (v4.Count == 0) yield return "ipv4 listesi boş";
        foreach (var ip in v4.Concat(J.List(a, "ipv6")))
            if (!IPAddress.TryParse(ip, out _)) yield return $"geçersiz IP: {ip}";
    }

    protected override string Describe(JsonObject a) => $"{J.Str(a, "adapterName")}: DNS {string.Join(", ", J.List(a, "ipv4"))}";

    public override IEnumerable<ActionInstance> Expand(TweakDef tweak, int index, JsonObject action, SystemContext ctx)
    {
        foreach (var adapter in ctx.AdaptersFor("physicalAdapterUp"))
            yield return Make(tweak, index, Placeholders.Resolve(action, adapter), $"{tweak.Id}#{index}@{adapter.Guid}");
    }

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var guid = J.Req(a, "adapterGuid");
        var s4 = ReadStatic(guid, "Tcpip");
        var s6 = ReadStatic(guid, "Tcpip6");
        var want4 = J.List(a, "ipv4");
        var want6 = J.List(a, "ipv6");
        var applied = SameSet(Split(s4), want4) && (want6.Count == 0 || SameSet(Split(s6), want6));

        var effective = NetworkInterface.GetAllNetworkInterfaces()
            .FirstOrDefault(n => string.Equals(n.Id, guid, StringComparison.OrdinalIgnoreCase))?
            .GetIPProperties().DnsAddresses.Where(d => d.AddressFamily == AddressFamily.InterNetwork).Select(d => d.ToString()) ?? Array.Empty<string>();
        var display = string.Join(", ", effective) + (string.IsNullOrEmpty(s4) ? " (DHCP)" : "");
        return new DetectResult(applied ? DetectState.Applied : DetectState.NotApplied, display,
            new JsonObject { ["staticV4"] = s4, ["staticV6"] = s6 });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var name = CurrentAdapterName(a);
        SetServers(name, "ipv4", J.List(a, "ipv4"));
        var v6 = J.List(a, "ipv6");
        if (v6.Count > 0) SetServers(name, "ipv6", v6);
        ShellRefresh.FlushDns();
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        var name = CurrentAdapterName(a);
        SetServers(name, "ipv4", Split(J.Str(before, "staticV4")));
        SetServers(name, "ipv6", Split(J.Str(before, "staticV6")));
        ShellRefresh.FlushDns();
    }

    /// <summary>
    /// netsh kartı görünen adıyla bulur, ama ad kullanıcı tarafından değiştirilebilir; GUID değişmez.
    /// Bu yüzden işlem anında adı GUID'den çözeriz. Kayıttaki ad yalnızca GUID yoksa/bulunamazsa yedektir.
    /// </summary>
    private static string CurrentAdapterName(JsonObject a) =>
        ResolveAdapterName(J.Str(a, "adapterGuid"), J.Str(a, "adapterName"),
            NetworkInterface.GetAllNetworkInterfaces().Select(n => (n.Id, n.Name)));

    internal static string ResolveAdapterName(string? guid, string? cachedName, IEnumerable<(string Id, string Name)> interfaces)
    {
        if (!string.IsNullOrWhiteSpace(guid))
        {
            var wanted = guid.Trim('{', '}');
            foreach (var (id, name) in interfaces)
                if (string.Equals(id.Trim('{', '}'), wanted, StringComparison.OrdinalIgnoreCase) && !string.IsNullOrEmpty(name))
                    return name;
        }
        return !string.IsNullOrEmpty(cachedName) ? cachedName
            : throw new InvalidOperationException("Ağ kartı bulunamadı (GUID ve kayıtlı ad çözülemedi).");
    }

    private static void SetServers(string adapterName, string family, List<string> servers)
    {
        if (servers.Count == 0)
        {
            ProcessRunner.Run("netsh.exe", "interface", family, "set", "dnsservers", $"name={adapterName}", "source=dhcp");
            return;
        }
        ProcessRunner.Run("netsh.exe", "interface", family, "set", "dnsservers", $"name={adapterName}", "source=static",
            $"address={servers[0]}", "register=primary", "validate=no");
        for (var i = 1; i < servers.Count; i++)
            ProcessRunner.Run("netsh.exe", "interface", family, "add", "dnsservers", $"name={adapterName}",
                $"address={servers[i]}", $"index={i + 1}", "validate=no");
    }

    private static string ReadStatic(string guid, string stack)
    {
        using var k = Registry.LocalMachine.OpenSubKey($@"SYSTEM\CurrentControlSet\Services\{stack}\Parameters\Interfaces\{guid}");
        return (k?.GetValue("NameServer") as string ?? "").Trim();
    }

    internal static List<string> Split(string? s) =>
        (s ?? "").Split(new[] { ',', ' ', ';' }, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).ToList();

    private static bool SameSet(List<string> a, List<string> b) =>
        a.Count == b.Count && !a.Except(b, StringComparer.OrdinalIgnoreCase).Any();
}

/// <summary>
/// DNS-over-HTTPS sunucu tanimi (Windows'un bilinen DoH listesi).
/// { "type":"dohServer", "server":"1.1.1.1", "template":"https://...", "autoUpgrade":true, "allowFallbackToUdp":false }
/// Okuma: root\StandardCimv2 MSFT_DnsClientDohServerAddress; yazma: netsh dns encryption.
/// </summary>
public sealed class DohServerHandler : ActionHandlerBase
{
    public override string Type => "dohServer";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        if (!IPAddress.TryParse(J.Str(a, "server"), out _)) yield return "server geçerli bir IP değil";
        if (!Uri.TryCreate(J.Str(a, "template"), UriKind.Absolute, out var u) || u.Scheme != "https") yield return "template https adresi olmalı";
    }

    protected override string Describe(JsonObject a) => $"DoH {J.Str(a, "server")} (otomatik yükseltme)";

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var cur = Read(J.Req(a, "server"));
        if (cur is null)
            return new DetectResult(DetectState.NotApplied, "<tanımsız>", new JsonObject { ["exists"] = false });

        var applied = cur.Value.AutoUpgrade == J.Bool(a, "autoUpgrade", true)
                      && cur.Value.Fallback == J.Bool(a, "allowFallbackToUdp", false)
                      && string.Equals(cur.Value.Template, J.Str(a, "template"), StringComparison.OrdinalIgnoreCase);
        return new DetectResult(applied ? DetectState.Applied : DetectState.NotApplied,
            $"AutoUpgrade={cur.Value.AutoUpgrade} UDP-geri-düşme={cur.Value.Fallback}",
            new JsonObject { ["exists"] = true, ["template"] = cur.Value.Template, ["autoUpgrade"] = cur.Value.AutoUpgrade, ["fallback"] = cur.Value.Fallback });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx)
    {
        var a = inst.Action;
        var server = J.Req(a, "server");
        Write(Read(server) is null ? "add" : "set", server, J.Req(a, "template"), J.Bool(a, "autoUpgrade", true), J.Bool(a, "allowFallbackToUdp", false));
    }

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx)
    {
        var server = J.Req(a, "server");
        if (!J.Bool(before, "exists", false))
        {
            ProcessRunner.Run("netsh.exe", "dns", "delete", "encryption", $"server={server}");
            return;
        }
        Write("set", server, J.Str(before, "template") ?? J.Req(a, "template"), J.Bool(before, "autoUpgrade", false), J.Bool(before, "fallback", false));
    }

    private static void Write(string verb, string server, string template, bool autoUpgrade, bool fallback) =>
        ProcessRunner.Run("netsh.exe", "dns", verb, "encryption", $"server={server}", $"dohtemplate={template}",
            $"autoupgrade={(autoUpgrade ? "yes" : "no")}", $"udpfallback={(fallback ? "yes" : "no")}");

    private static (string Template, bool AutoUpgrade, bool Fallback)? Read(string server)
    {
        foreach (var mo in Wmi.Query(@"root\StandardCimv2", "SELECT * FROM MSFT_DnsClientDohServerAddress"))
        {
            using (mo)
            {
                if (!string.Equals(mo["ServerAddress"]?.ToString(), server, StringComparison.OrdinalIgnoreCase)) continue;
                return (mo["DohTemplate"]?.ToString() ?? "", mo["AutoUpgrade"] is bool au && au, mo["AllowFallbackToUdp"] is bool fb && fb);
            }
        }
        return null;
    }
}

/// <summary>
/// TCP genel ayarlari (saglik kontrolu: biri "optimize" diye bozduysa varsayilana dondurur).
/// { "type":"tcpGlobal", "setting":"autotuning", "value":"normal" } | { "setting":"rss", "value":"enabled" }
/// </summary>
public sealed class TcpGlobalHandler : ActionHandlerBase
{
    private static readonly string[] AutoTuning = { "disabled", "highlyrestricted", "restricted", "normal", "experimental" };
    public override string Type => "tcpGlobal";

    public override IEnumerable<string> Validate(JsonObject a)
    {
        var s = J.Str(a, "setting");
        var v = J.Str(a, "value");
        if (s == "autotuning" && !AutoTuning.Contains(v)) yield return $"geçersiz autotuning: {v}";
        else if (s == "rss" && v is not ("enabled" or "disabled")) yield return $"geçersiz rss: {v}";
        else if (s is not ("autotuning" or "rss")) yield return $"bilinmeyen setting: {s}";
    }

    protected override string Describe(JsonObject a) => $"TCP {J.Str(a, "setting")} = {J.Str(a, "value")}";

    public override DetectResult Detect(ActionInstance inst, SystemContext ctx)
    {
        var setting = J.Req(inst.Action, "setting");
        var cur = Read(setting);
        if (cur is null) return DetectResult.NotApplicable("Okunamadı");
        return new DetectResult(cur == J.Req(inst.Action, "value") ? DetectState.Applied : DetectState.NotApplied, cur,
            new JsonObject { ["value"] = cur });
    }

    public override void Apply(ActionInstance inst, SystemContext ctx) => Write(J.Req(inst.Action, "setting"), J.Req(inst.Action, "value"));

    public override void Revert(JsonObject a, JsonNode? before, SystemContext ctx) =>
        Write(J.Req(a, "setting"), J.Str(before, "value") ?? throw new InvalidOperationException("Önceki değer yok"));

    private static void Write(string setting, string value) =>
        ProcessRunner.Run("netsh.exe", "int", "tcp", "set", "global", setting == "autotuning" ? $"autotuninglevel={value}" : $"rss={value}");

    internal static string? Read(string setting)
    {
        if (setting == "autotuning")
        {
            var rows = Wmi.Query(@"root\StandardCimv2", "SELECT SettingName, AutoTuningLevelLocal FROM MSFT_NetTCPSetting");
            try
            {
                var row = rows.FirstOrDefault(r => r["SettingName"]?.ToString() == "Internet") ?? rows.FirstOrDefault();
                if (row?["AutoTuningLevelLocal"] is null) return null;
                var i = Convert.ToInt32(row["AutoTuningLevelLocal"]);
                return i >= 0 && i < AutoTuning.Length ? AutoTuning[i] : i.ToString();
            }
            finally { rows.ForEach(r => r.Dispose()); }
        }

        var off = Wmi.Query(@"root\StandardCimv2", "SELECT ReceiveSideScaling FROM MSFT_NetOffloadGlobalSetting");
        try
        {
            var v = off.FirstOrDefault()?["ReceiveSideScaling"];
            return v is null ? null : Convert.ToInt32(v) == 1 ? "enabled" : "disabled";
        }
        finally { off.ForEach(r => r.Dispose()); }
    }
}
