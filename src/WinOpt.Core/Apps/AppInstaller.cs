using System.Text.Json;
using WinOpt.Core.Catalog;

namespace WinOpt.Core.Apps;

public enum AppOperation { Install, Upgrade, Uninstall }

public enum AppOutcome
{
    /// <summary>Dry-run: yapilacak.</summary>
    Planned,
    Done,
    /// <summary>Kuruldu / guncellendi; yeniden baslatma gerekiyor.</summary>
    DoneRebootRequired,
    /// <summary>Zaten kurulu / zaten guncel / zaten kaldirilmis.</summary>
    Skipped,
    /// <summary>winget/Store paketi yok; elle kurulum (homepage).</summary>
    Manual,
    /// <summary>winget basarili dedi ama kurulum sonrasi tespit edilemedi.</summary>
    Unverified,
    Failed,
    Cancelled,
}

/// <summary>Kuyruktaki bir is: katalog uygulamasi veya katalogda olmayan bir winget paketi.</summary>
public sealed record AppJob(string Key, string Name, PackageRef? Package, AppDef? App)
{
    public static AppJob From(AppDef a) => new(a.Id, a.Name, a.Package, a);
    public static AppJob From(PackageRef p) => new(p.Id, p.Id, p, null);

    /// <summary>Guncelleme listesindeki bir satirdan is olusturur (katalogdaysa katalog girisine baglar, hedef surumu tasir).</summary>
    public static AppJob ForUpgrade(AppCatalog catalog, UpgradeInfo u)
    {
        var app = catalog.FindByPackage(u.Id);
        var job = app is not null && app.Package!.Id.Equals(u.Id, StringComparison.OrdinalIgnoreCase)
            ? From(app)
            : new AppJob(u.Id, u.Name, new PackageRef(u.Id, u.Source), null);
        return job with { TargetVersion = u.Available };
    }

    /// <summary>Guncellemede beklenen yeni surum (winget'in "Available" sutunu); dogrulamada kullanilir.</summary>
    public string? TargetVersion { get; init; }
}

public sealed class AppJobResult
{
    public required AppJob Job { get; init; }
    public AppOutcome Outcome { get; set; }
    public string Message { get; set; } = "";
    public int? ExitCode { get; set; }
    public int Attempts { get; set; }
    public string? LogPath { get; set; }
    public TimeSpan Duration { get; set; }
}

public sealed class AppRunOptions
{
    public bool DryRun { get; init; }
    /// <summary>machine | user | null (winget secsin)</summary>
    public string? Scope { get; init; }
    public Action<AppJob, int, int>? OnStart { get; init; }
    public Action<AppJob, string>? OnOutput { get; init; }
    public Action<AppJobResult>? OnDone { get; init; }
    public CancellationToken Cancellation { get; init; }
}

/// <summary>Uygulama kurma/guncelleme/kaldirma kuyrugu. Isler SIRAYLA calisir (msiexec tek seferde bir kurulum kabul eder);
/// her is icin: plan (kurulu mu?) -> calistir -> hata turune gore yeniden dene / kapsam yedegi -> sonunda export ile dogrula.</summary>
public sealed class AppInstaller
{
    private readonly WingetClient _winget;
    public string LogDirectory { get; }
    /// <summary>Yeniden denemeler arasi bekleme (testlerde 0).</summary>
    public TimeSpan RetryDelay { get; init; } = TimeSpan.FromSeconds(20);

    public AppInstaller(WingetClient winget, string? logDirectory = null)
    {
        _winget = winget;
        LogDirectory = logDirectory ?? DefaultLogDirectory();
    }

    public static string DefaultLogDirectory()
    {
        var pd = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "WinOpt", "logs", "apps");
        try
        {
            Directory.CreateDirectory(pd);
            var probe = Path.Combine(pd, $".probe-{Environment.ProcessId}");
            File.WriteAllText(probe, ""); File.Delete(probe);
            return pd;
        }
        catch
        {
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "logs", "apps");
        }
    }

    /// <summary>Kurulu durumuna gore planlar; DryRun degilse calistirir.</summary>
    public List<AppJobResult> Run(AppOperation op, IReadOnlyList<AppJob> jobs, AppRunOptions o, IReadOnlyDictionary<string, InstalledPackage>? installed = null)
    {
        installed ??= _winget.GetInstalled(o.Cancellation);
        var results = jobs.Select(j => Plan(op, j, installed)).ToList();
        if (o.DryRun) return results;

        Directory.CreateDirectory(LogDirectory);
        var todo = results.Where(r => r.Outcome == AppOutcome.Planned).ToList();
        for (var i = 0; i < todo.Count; i++)
        {
            var r = todo[i];
            if (o.Cancellation.IsCancellationRequested) { r.Outcome = AppOutcome.Cancelled; r.Message = "İptal edildi (başlamadan)"; continue; }
            o.OnStart?.Invoke(r.Job, i + 1, todo.Count);
            var started = DateTime.Now;
            try { Execute(op, r, o); }
            catch (OperationCanceledException) { r.Outcome = AppOutcome.Cancelled; r.Message = "İptal edildi (işlem yarıda kesildi; uygulama yarım kurulmuş olabilir)"; }
            catch (Exception ex) { r.Outcome = AppOutcome.Failed; r.Message = ex.Message; }
            r.Duration = DateTime.Now - started;
            WriteHistory(op, r);
            o.OnDone?.Invoke(r);
        }

        // Dogrulama: winget "basarili" dese bile paket gercekten kurulu / kaldirilmis / yeni surumde mi?
        var changed = todo.Where(r => r.Outcome is AppOutcome.Done or AppOutcome.DoneRebootRequired).ToList();
        if (changed.Count > 0 && !o.Cancellation.IsCancellationRequested)
        {
            try
            {
                var after = _winget.GetInstalled(o.Cancellation);
                foreach (var r in changed)
                {
                    var before = r.Outcome;
                    Verify(op, r, installed, after);
                    if (r.Outcome != before) WriteHistory(op, r, verification: true);
                }
            }
            catch (Exception ex)
            {
                foreach (var r in changed) r.Message += $" (doğrulama yapılamadı: {ex.Message})";
            }
        }
        return results;
    }

    /// <summary>Islem sonrasi durumu, islem oncesi durumla karsilastirir.</summary>
    internal static void Verify(AppOperation op, AppJobResult r,
        IReadOnlyDictionary<string, InstalledPackage> before, IReadOnlyDictionary<string, InstalledPackage> after)
    {
        var id = r.Job.Package!.Id;
        var present = after.TryGetValue(id, out var now);
        switch (op)
        {
            case AppOperation.Install when !present:
                r.Outcome = AppOutcome.Unverified;
                r.Message = "winget başarılı dedi ama paket kurulu listesinde görünmüyor (kurucu arka planda devam ediyor olabilir)";
                return;
            case AppOperation.Install:
                r.Message = $"Kuruldu ({now!.Version})";
                return;
            case AppOperation.Uninstall when present:
                r.Outcome = AppOutcome.Unverified;
                r.Message = "winget başarılı dedi ama paket hâlâ kurulu görünüyor";
                return;
            case AppOperation.Uninstall:
                return;
        }

        // Guncelleme
        var oldVer = before.TryGetValue(id, out var was) ? was.Version : null;
        if (!present)
        {
            r.Outcome = AppOutcome.Unverified;
            r.Message = "Güncellemeden sonra paket kurulu listesinde görünmüyor";
            return;
        }
        var newVer = now!.Version;
        if (oldVer is not null && SameVersion(oldVer, newVer))
        {
            if (r.Outcome == AppOutcome.DoneRebootRequired)
            {
                r.Message = $"Sürüm hâlâ {newVer}; yeniden başlatmadan sonra değişecek";
                return;
            }
            r.Outcome = AppOutcome.Unverified;
            r.Message = $"winget başarılı dedi ama sürüm değişmedi ({newVer})";
            return;
        }
        var target = r.Job.TargetVersion;
        r.Message = target is not null && newVer is not null && !SameVersion(target, newVer)
            ? $"Güncellendi ({oldVer} -> {newVer}; beklenen {target})"
            : $"Güncellendi ({oldVer} -> {newVer})";
    }

    /// <summary>"1.2" ile "1.2.0.0" ayni kabul edilir.</summary>
    internal static bool SameVersion(string? a, string? b)
    {
        if (a is null || b is null) return a == b;
        static string Norm(string v)
        {
            var parts = v.Trim().Split('.').ToList();
            while (parts.Count > 1 && parts[^1] == "0") parts.RemoveAt(parts.Count - 1);
            return string.Join('.', parts);
        }
        return string.Equals(Norm(a), Norm(b), StringComparison.OrdinalIgnoreCase);
    }

    private static AppJobResult Plan(AppOperation op, AppJob job, IReadOnlyDictionary<string, InstalledPackage> installed)
    {
        var r = new AppJobResult { Job = job };
        if (job.Package is null)
        {
            r.Outcome = AppOutcome.Manual;
            r.Message = $"winget/Store paketi yok; elle kurun: {job.App?.Homepage}";
            return r;
        }
        var isInstalled = installed.TryGetValue(job.Package.Id, out var cur);
        (r.Outcome, r.Message) = op switch
        {
            AppOperation.Install when isInstalled => (AppOutcome.Skipped, $"Zaten kurulu ({cur!.Version})"),
            AppOperation.Uninstall when !isInstalled => (AppOutcome.Skipped, "Kurulu değil"),
            AppOperation.Upgrade when !isInstalled => (AppOutcome.Skipped, "Kurulu değil"),
            AppOperation.Install => (AppOutcome.Planned, "Kurulacak"),
            AppOperation.Uninstall => (AppOutcome.Planned, $"Kaldırılacak ({cur!.Version})"),
            _ => (AppOutcome.Planned, $"Güncellenecek ({cur!.Version})"),
        };
        return r;
    }

    private void Execute(AppOperation op, AppJobResult r, AppRunOptions o)
    {
        var pkg = r.Job.Package!;
        var scope = o.Scope ?? (r.Job.App?.Scope is "machine" or "user" ? r.Job.App.Scope : null);
        var stamp = DateTime.Now.ToString("yyyyMMdd-HHmmss");
        var safe = string.Concat(r.Job.Key.Select(c => Path.GetInvalidFileNameChars().Contains(c) ? '_' : c));
        r.LogPath = Path.Combine(LogDirectory, $"{stamp}-{op.ToString().ToLowerInvariant()}-{safe}.log");
        var retriedDownload = false; var retriedBusy = false; var retriedScope = false;

        while (true)
        {
            r.Attempts++;
            var args = op switch
            {
                AppOperation.Install => WingetClient.BuildInstallArgs(pkg, new WingetClient.InstallArgs { Scope = scope, LogPath = r.LogPath }),
                AppOperation.Upgrade => WingetClient.BuildUpgradeArgs(pkg, r.LogPath),
                _ => WingetClient.BuildUninstallArgs(pkg, r.LogPath),
            };
            var run = _winget.Execute(args, line => o.OnOutput?.Invoke(r.Job, line), o.Cancellation);
            r.ExitCode = run.ExitCode;
            var (kind, msg) = WingetCodes.Describe(run.ExitCode);

            switch (kind)
            {
                case WingetResultKind.Success:
                    r.Outcome = AppOutcome.Done;
                    r.Message = op switch { AppOperation.Install => "Kuruldu", AppOperation.Upgrade => "Güncellendi", _ => "Kaldırıldı" };
                    return;
                case WingetResultKind.RebootRequired:
                    r.Outcome = AppOutcome.DoneRebootRequired; r.Message = msg; return;
                case WingetResultKind.NotInstalled when op == AppOperation.Install:
                    // kurulumda 0x8A150014 = kaynakta eslesen paket yok
                    r.Outcome = AppOutcome.Failed; r.Message = $"Paket '{pkg.Id}' {pkg.Source} kaynağında bulunamadı"; return;
                case WingetResultKind.AlreadyInstalled or WingetResultKind.NoUpdate or WingetResultKind.NotInstalled:
                    r.Outcome = AppOutcome.Skipped; r.Message = msg; return;
                case WingetResultKind.NoApplicableInstaller when scope is not null && !retriedScope:
                    // ornegin paket 'machine' kapsamini desteklemiyor: kapsamsiz tekrar dene
                    retriedScope = true; scope = null;
                    o.OnOutput?.Invoke(r.Job, $"[winopt] '{msg}' -> kapsam belirtmeden yeniden deneniyor");
                    continue;
                case WingetResultKind.DownloadFailed when !retriedDownload:
                    retriedDownload = true;
                    o.OnOutput?.Invoke(r.Job, $"[winopt] {msg} -> {RetryDelay.TotalSeconds:0} sn sonra yeniden deneniyor");
                    Wait(o.Cancellation);
                    continue;
                case WingetResultKind.InstallerBusy when !retriedBusy:
                    retriedBusy = true;
                    o.OnOutput?.Invoke(r.Job, $"[winopt] {msg} -> {RetryDelay.TotalSeconds:0} sn sonra yeniden deneniyor");
                    Wait(o.Cancellation);
                    continue;
                case WingetResultKind.Cancelled:
                    r.Outcome = AppOutcome.Cancelled; r.Message = msg; return;
                default:
                    r.Outcome = AppOutcome.Failed;
                    var tail = run.Lines.Where(l => !l.StartsWith("[winopt]")).TakeLast(2).Select(l => l.Trim());
                    r.Message = $"{msg}. {string.Join(" | ", tail)}".Trim();
                    return;
            }
        }
    }

    private void Wait(CancellationToken ct)
    {
        if (RetryDelay > TimeSpan.Zero) ct.WaitHandle.WaitOne(RetryDelay);
        ct.ThrowIfCancellationRequested();
    }

    private static readonly JsonSerializerOptions HistoryJson = new(CatalogJson.Options) { WriteIndented = false };

    private void WriteHistory(AppOperation op, AppJobResult r, bool verification = false)
    {
        try
        {
            var line = JsonSerializer.Serialize(new
            {
                time = DateTimeOffset.Now,
                op = op.ToString().ToLowerInvariant(),
                verification,
                key = r.Job.Key,
                package = r.Job.Package?.Id,
                source = r.Job.Package?.Source,
                outcome = r.Outcome.ToString(),
                exitCode = r.ExitCode is int c ? $"0x{c:X8}" : null,
                attempts = r.Attempts,
                seconds = Math.Round(r.Duration.TotalSeconds, 1),
                message = r.Message,
                log = r.LogPath,
            }, HistoryJson);
            File.AppendAllText(Path.Combine(LogDirectory, "history.jsonl"), line + Environment.NewLine);
        }
        catch { /* gunluk yazilamazsa islem yine de basarili sayilir */ }
    }
}
