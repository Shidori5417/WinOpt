using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace WinOpt.Core.Apps;

public sealed record WingetRun(int ExitCode, IReadOnlyList<string> Lines);

/// <summary>winget.exe cagrisi. Testlerde sahte bir uygulama ile degistirilir.</summary>
public interface IWingetRunner
{
    WingetRun Run(IReadOnlyList<string> args, Action<string>? onLine = null, CancellationToken ct = default);
}

/// <summary>winget.exe'yi kabuk olmadan calistirir; ilerleme cubuklarini/donen imleci ayiklar.</summary>
public sealed partial class WingetProcessRunner : IWingetRunner
{
    public string ExePath { get; }

    public WingetProcessRunner(string exePath) => ExePath = exePath;

    /// <summary>winget.exe'yi PATH'te ve App Installer'in uygulama takma adi klasorunde arar.</summary>
    public static string? Locate()
    {
        var candidates = (Environment.GetEnvironmentVariable("PATH") ?? "")
            .Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries)
            .Select(d => Path.Combine(d.Trim(), "winget.exe"))
            .Append(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Microsoft\WindowsApps\winget.exe"));
        return candidates.FirstOrDefault(File.Exists);
    }

    [GeneratedRegex(@"\x1B\[[0-9;?]*[A-Za-z]")] private static partial Regex AnsiRx();

    /// <summary>Konsol ilerleme ciktisini temizler: \r ile ezilen satirlarin sonuncusu, ANSI kodlari ve spinner/cubuk satirlari atilir.</summary>
    public static string? CleanLine(string raw)
    {
        var seg = raw.Split('\r').Select(s => AnsiRx().Replace(s, "")).LastOrDefault(s => s.Trim().Length > 0);
        if (seg is null) return null;
        var t = seg.Trim();
        if (t is "-" or "\\" or "|" or "/") return null;
        if (t.Contains('█') || t.Contains('▒')) return null;
        return seg.TrimEnd();
    }

    public WingetRun Run(IReadOnlyList<string> args, Action<string>? onLine = null, CancellationToken ct = default)
    {
        var psi = new ProcessStartInfo(ExePath)
        {
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            RedirectStandardInput = true,
            CreateNoWindow = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
        };
        foreach (var a in args) psi.ArgumentList.Add(a);

        var lines = new List<string>();
        using var p = new Process { StartInfo = psi };
        void Handle(string? data)
        {
            if (data is null) return;
            var clean = CleanLine(data);
            if (clean is null) return;
            lock (lines) lines.Add(clean);
            onLine?.Invoke(clean);
        }
        p.OutputDataReceived += (_, e) => Handle(e.Data);
        p.ErrorDataReceived += (_, e) => Handle(e.Data);
        if (!p.Start()) throw new InvalidOperationException("winget başlatılamadı");
        p.StandardInput.Close(); // olasi istemler beklemesin
        p.BeginOutputReadLine();
        p.BeginErrorReadLine();
        using (ct.Register(() => { try { p.Kill(entireProcessTree: true); } catch { /* zaten bitmis */ } }))
            p.WaitForExit();
        ct.ThrowIfCancellationRequested();
        return new WingetRun(p.ExitCode, lines);
    }
}

/// <summary>winget CLI uzerinde yuksek seviye islemler. Ciktiyi yerelden bagimsiz tutmak icin
/// --output-locale en-US ve mumkun oldugunca JSON (export) + cikis kodlari kullanilir.</summary>
public sealed class WingetClient
{
    private readonly IWingetRunner _runner;
    public WingetClient(IWingetRunner runner) => _runner = runner;

    private static readonly string[] Common = { "--accept-source-agreements", "--disable-interactivity" };

    public string? Version()
    {
        var r = _runner.Run(new[] { "--version" });
        return r.ExitCode == 0 ? r.Lines.FirstOrDefault(l => l.TrimStart().StartsWith('v'))?.Trim() : null;
    }

    /// <summary>Kurulu ve winget'in tanidigi paketler (winget export JSON'u; tek cagri, ~5 sn).</summary>
    public Dictionary<string, InstalledPackage> GetInstalled(CancellationToken ct = default)
    {
        var tmp = Path.Combine(Path.GetTempPath(), $"winopt-export-{Guid.NewGuid():N}.json");
        try
        {
            var r = _runner.Run(new[] { "export", "-o", tmp, "--include-versions" }.Concat(Common).ToArray(), null, ct);
            if (!File.Exists(tmp))
                throw new InvalidOperationException($"winget export başarısız (kod 0x{r.ExitCode:X8}): {string.Join(" ", r.Lines.TakeLast(3))}");
            return ParseExport(File.ReadAllText(tmp));
        }
        finally { try { File.Delete(tmp); } catch { /* yoksay */ } }
    }

    public static Dictionary<string, InstalledPackage> ParseExport(string json)
    {
        var result = new Dictionary<string, InstalledPackage>(StringComparer.OrdinalIgnoreCase);
        using var doc = JsonDocument.Parse(json);
        if (!doc.RootElement.TryGetProperty("Sources", out var sources)) return result;
        foreach (var s in sources.EnumerateArray())
        {
            string? source = s.TryGetProperty("SourceDetails", out var d) && d.TryGetProperty("Name", out var n) ? n.GetString() : null;
            if (!s.TryGetProperty("Packages", out var pkgs)) continue;
            foreach (var p in pkgs.EnumerateArray())
            {
                var id = p.TryGetProperty("PackageIdentifier", out var i) ? i.GetString() : null;
                if (string.IsNullOrEmpty(id)) continue;
                var ver = p.TryGetProperty("Version", out var v) ? v.GetString() : null;
                result[id] = new InstalledPackage(id, ver, source);
            }
        }
        return result;
    }

    /// <summary>Guncellemesi olan paketler.</summary>
    public List<UpgradeInfo> GetUpgrades(bool includeUnknown = false, CancellationToken ct = default)
    {
        var args = new List<string> { "list", "--upgrade-available" };
        if (includeUnknown) args.Add("--include-unknown");
        args.AddRange(Common);
        // Older WinGet builds reject --output-locale. Only retry this read-only query.
        var r = _runner.Run([.. args, "--output-locale", "en-US"], null, ct);
        if (r.ExitCode == unchecked((int)0x8A150002)) r = _runner.Run(args, null, ct);
        if (r.ExitCode != 0 && r.ExitCode != WingetCodes.NoApplicationsFound)
            throw new InvalidOperationException($"winget list başarısız (kod 0x{r.ExitCode:X8}): {string.Join(" ", r.Lines.TakeLast(3))}");
        return ParseUpgradeTable(r.Lines);
    }

    /// <summary>winget tablo ciktisini ayristirir. Sutun baslangiclari baslik satirindan (tire cizgisinin ustu) alinir;
    /// satirda Name sutunu tasarsa (genis karakterler) Id/Version/Available/Source sagdan token olarak okunur.</summary>
    public static List<UpgradeInfo> ParseUpgradeTable(IReadOnlyList<string> lines)
    {
        var list = new List<UpgradeInfo>();
        for (var i = 1; i < lines.Count; i++)
        {
            var dash = lines[i].Trim();
            if (dash.Length < 10 || dash.Any(c => c != '-')) continue;
            var header = lines[i - 1];
            var starts = new List<int>();
            for (var c = 0; c < header.Length; c++)
                if (header[c] != ' ' && (c == 0 || header[c - 1] == ' ')) starts.Add(c);
            if (starts.Count < 4) continue;

            for (var j = i + 1; j < lines.Count; j++)
            {
                var row = lines[j];
                if (row.Trim().Length == 0 || row.Length <= starts[1]) break; // ozet satiri ("2 upgrades available.")
                var tokens = row.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                if (tokens.Length < starts.Count) break;
                string Col(int k) => k + 1 < starts.Count
                    ? Slice(row, starts[k], starts[k + 1])
                    : (starts[k] < row.Length ? row[starts[k]..].Trim() : "");
                var hasSource = starts.Count >= 5;
                // Hizalama dogru mu? Her sutun baslangicinda tam bir kelime baslamali (son sutun bos olabilir).
                var aligned = true;
                for (var k = 1; k < starts.Count && aligned; k++)
                {
                    if (starts[k] >= row.Length) { aligned = k == starts.Count - 1; continue; }
                    aligned = row[starts[k]] != ' ' && row[starts[k] - 1] == ' ';
                }
                var name = Col(0);
                var id = Col(1);
                if (!aligned || id.Contains(' ') || id.Length == 0)
                {
                    // hizalama kaymis: sagdan oku
                    var t = tokens;
                    var off = hasSource ? 1 : 0;
                    list.Add(new UpgradeInfo(string.Join(' ', t[..^(3 + off)]), t[^(3 + off)], t[^(2 + off)], t[^(1 + off)], hasSource ? t[^1] : ""));
                    continue;
                }
                list.Add(new UpgradeInfo(name, id, Col(2), Col(3), hasSource ? Col(4) : ""));
            }
        }
        return list;
    }

    private static string Slice(string s, int from, int to)
    {
        if (from >= s.Length) return "";
        return s[from..Math.Min(to, s.Length)].Trim();
    }

    public sealed class InstallArgs
    {
        public string? Scope { get; init; }
        public string? LogPath { get; init; }
        public bool Force { get; init; }
    }

    public static List<string> BuildInstallArgs(PackageRef pkg, InstallArgs o)
    {
        var a = new List<string> { "install", "--id", pkg.Id, "--exact", "--source", pkg.Source, "--silent", "--accept-package-agreements" };
        if (o.Scope is "machine" or "user" && pkg.Source == PackageRef.WingetSource) { a.Add("--scope"); a.Add(o.Scope); }
        if (o.LogPath is not null) { a.Add("--log"); a.Add(o.LogPath); }
        if (o.Force) a.Add("--force");
        a.AddRange(Common);
        return a;
    }

    public static List<string> BuildUpgradeArgs(PackageRef pkg, string? logPath)
    {
        var a = new List<string> { "upgrade", "--id", pkg.Id, "--exact", "--source", pkg.Source, "--silent", "--accept-package-agreements" };
        if (logPath is not null) { a.Add("--log"); a.Add(logPath); }
        a.AddRange(Common);
        return a;
    }

    public static List<string> BuildUninstallArgs(PackageRef pkg, string? logPath)
    {
        var a = new List<string> { "uninstall", "--id", pkg.Id, "--exact", "--source", pkg.Source, "--silent" };
        if (logPath is not null) { a.Add("--log"); a.Add(logPath); }
        a.AddRange(Common);
        return a;
    }

    public WingetRun Execute(IReadOnlyList<string> args, Action<string>? onLine, CancellationToken ct) => _runner.Run(args, onLine, ct);
}
