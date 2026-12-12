using WinOpt.Core.Apps;
using WinOpt.Core.Engine;

namespace WinOpt.Cli;

/// <summary>winopt apps ... : winget tabanli uygulama yukleyici.</summary>
internal static class AppsCli
{
    public const string Usage = """
        winopt apps - uygulama yukleyici (winget)

        Kullanim:
          winopt apps list      [--category <ad>] [--preset <id>] [--search <metin>] [--installed] [--no-status]
          winopt apps presets
          winopt apps install   <id> [<id> ...] [--preset <id>] [--scope machine|user] [--dry-run] [--yes]
          winopt apps uninstall <id> [<id> ...] [--dry-run] [--yes]
          winopt apps upgrade   [<id> ...] [--all] [--include-unknown] [--dry-run] [--yes]
          winopt apps export    -o <dosya> [--others]
          winopt apps import    -i <dosya> [--scope ...] [--dry-run] [--yes]
          winopt apps validate

        Kimlikler: katalog kimligi (chrome, vscode ...), katalogdaki bir paket kimligi (Google.Chrome)
                   ya da katalogda olmayan paket icin winget:<Paket.Kimligi> / msstore:<9XXXXXXXXXXX>.
        'upgrade' kimlik ve --all olmadan sadece guncellenebilir paketleri listeler.
        'export --others' katalogda olmayan kurulu winget paketlerini de listeye ekler.
        'import' kendi listemizi ve 'winget export' JSON'unu okur.
        Kurulumlar sirayla yapilir; Ctrl+C kalanlari iptal eder. Gunlukler: %ProgramData%\WinOpt\logs\apps
        """;

    private sealed class Opts
    {
        public string? Sub;
        public List<string> Ids = new();
        public string? Preset, Category, Search, Scope, Output, Input;
        public bool Installed, NoStatus, DryRun, Yes, All, IncludeUnknown, Others;
        public string CatalogDir = Path.Combine(AppContext.BaseDirectory, "catalogs", "apps");
        public string? LogDir;
    }

    public static int Run(string[] args)
    {
        Opts o;
        try { o = Parse(args); }
        catch (ArgumentException ex) { Out.Error(ex.Message); Console.WriteLine(); Console.WriteLine(Usage); return 64; }
        if (o.Sub is null or "help") { Console.WriteLine(Usage); return 0; }

        var catalog = AppCatalogLoader.LoadDirectory(o.CatalogDir);
        if (!catalog.Ok)
        {
            Out.Error("Uygulama kataloğu hataları:");
            foreach (var e in catalog.Errors) Out.Error("  " + e);
            return 2;
        }
        if (o.Sub == "validate")
        {
            Out.Ok($"{catalog.Apps.Count} uygulama, {catalog.Presets.Count} hazır paket - geçerli");
            Out.Dim($"winget: {catalog.Apps.Count(a => a.Winget is not null)}  yalnızca Store: {catalog.Apps.Count(a => a.Winget is null && a.Msstore is not null)}  elle: {catalog.Apps.Count(a => a.Package is null)}");
            return 0;
        }
        if (o.Sub == "presets") return Presets(catalog);

        var exe = WingetProcessRunner.Locate();
        WingetClient? winget = exe is null ? null : new WingetClient(new WingetProcessRunner(exe));
        if (o.Sub != "list" && winget is null) return NoWinget();

        using var cts = new CancellationTokenSource();
        Console.CancelKeyPress += (_, e) =>
        {
            if (cts.IsCancellationRequested) return; // ikinci Ctrl+C: varsayilan davranis (cikis)
            e.Cancel = true; cts.Cancel();
            Out.Warn("\nİptal ediliyor... (çalışan kurulum durduruluyor, kalanlar başlatılmayacak)");
        };

        try
        {
            return o.Sub switch
            {
                "list" => List(catalog, winget, o),
                "install" => Install(catalog, winget!, o, cts.Token),
                "uninstall" => Uninstall(catalog, winget!, o, cts.Token),
                "upgrade" => Upgrade(catalog, winget!, o, cts.Token),
                "export" => Export(catalog, winget!, o),
                "import" => Import(catalog, winget!, o, cts.Token),
                _ => throw new ArgumentException($"Bilinmeyen apps komutu: {o.Sub}"),
            };
        }
        catch (ArgumentException ex) { Out.Error(ex.Message); return 64; }
        catch (OperationCanceledException) { Out.Warn("İptal edildi."); return 130; }
        catch (InvalidOperationException ex) { Out.Error(ex.Message); return 6; }
    }

    private static Opts Parse(string[] args)
    {
        var o = new Opts();
        for (var i = 0; i < args.Length; i++)
        {
            var a = args[i];
            string Next() => i + 1 < args.Length ? args[++i] : throw new ArgumentException($"{a} bir değer bekliyor");
            switch (a)
            {
                case "--preset": o.Preset = Next(); break;
                case "--category": o.Category = Next(); break;
                case "--search": o.Search = Next(); break;
                case "--scope":
                    o.Scope = Next().ToLowerInvariant();
                    if (o.Scope is not ("machine" or "user")) throw new ArgumentException("--scope machine veya user olmalı");
                    break;
                case "-o" or "--output": o.Output = Next(); break;
                case "-i" or "--input": o.Input = Next(); break;
                case "--installed": o.Installed = true; break;
                case "--no-status": o.NoStatus = true; break;
                case "--dry-run": o.DryRun = true; break;
                case "--yes" or "-y": o.Yes = true; break;
                case "--all": o.All = true; break;
                case "--include-unknown": o.IncludeUnknown = true; break;
                case "--others": o.Others = true; break;
                case "--catalog-dir": o.CatalogDir = Next(); break;
                case "--log-dir": o.LogDir = Next(); break;
                default:
                    if (a.StartsWith('-')) throw new ArgumentException($"Bilinmeyen seçenek: {a}");
                    if (o.Sub is null) o.Sub = a.ToLowerInvariant();
                    else o.Ids.AddRange(a.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries));
                    break;
            }
        }
        return o;
    }

    private static int NoWinget()
    {
        Out.Error("winget bulunamadı. Microsoft Store'dan 'Uygulama Yükleyicisi' (App Installer) kurun veya güncelleyin:");
        Out.Error("  ms-windows-store://pdp/?ProductId=9NBLGGH4NNS1");
        return 6;
    }

    // ---------------------------------------------------------------- secim

    private static List<AppJob> Resolve(AppCatalog catalog, Opts o, bool allowPreset)
    {
        var jobs = new List<AppJob>();
        if (o.Preset is not null)
        {
            if (!allowPreset) throw new ArgumentException("--preset bu komutta kullanılamaz");
            var p = catalog.Presets.FirstOrDefault(p => p.Id.Equals(o.Preset, StringComparison.OrdinalIgnoreCase))
                    ?? throw new ArgumentException($"Bilinmeyen hazır paket: {o.Preset}  ->  winopt apps presets");
            jobs.AddRange(p.Apps.Select(id => AppJob.From(catalog.ById[id])));
        }
        var unknown = new List<string>();
        foreach (var id in o.Ids)
        {
            if (catalog.ById.TryGetValue(id, out var app)) { jobs.Add(AppJob.From(app)); continue; }
            var byPkg = catalog.FindByPackage(id);
            if (byPkg is not null) { jobs.Add(AppJob.From(byPkg)); continue; }
            var colon = id.IndexOf(':');
            if (colon > 0)
            {
                var src = id[..colon].ToLowerInvariant(); var pid = id[(colon + 1)..];
                if (src is PackageRef.WingetSource or PackageRef.StoreSource && pid.Length > 0)
                {
                    var known = catalog.FindByPackage(pid);
                    jobs.Add(known is not null ? AppJob.From(known) : AppJob.From(new PackageRef(pid, src)));
                    continue;
                }
            }
            unknown.Add(id);
        }
        if (unknown.Count > 0)
            throw new ArgumentException($"Bilinmeyen uygulama: {string.Join(", ", unknown)}  ->  winopt apps list --search <metin>  (katalog dışı için winget:<Kimlik>)");
        jobs = jobs.DistinctBy(j => j.Package?.Id ?? j.Key, StringComparer.OrdinalIgnoreCase).ToList();
        foreach (var g in jobs.Where(j => j.App?.ExclusiveGroup is not null).GroupBy(j => j.App!.ExclusiveGroup))
            if (g.Count() > 1) throw new ArgumentException($"Çelişen seçim ({g.Key}): {string.Join(", ", g.Select(j => j.Key))} birlikte kurulmamalı.");
        return jobs;
    }

    // ---------------------------------------------------------------- komutlar

    private static int Presets(AppCatalog catalog)
    {
        foreach (var p in catalog.Presets)
        {
            Out.Header($"{p.Id}  -  {p.Title}  ({p.Apps.Count} uygulama)");
            if (p.Description is not null) Out.Dim("  " + p.Description);
            Console.WriteLine("  " + string.Join(", ", p.Apps.Select(id => catalog.ById[id].Name)));
        }
        Console.WriteLine();
        Out.Dim("Kurmak için: winopt apps install --preset <id> --dry-run");
        return 0;
    }

    private static int List(AppCatalog catalog, WingetClient? winget, Opts o)
    {
        IEnumerable<AppDef> apps = catalog.Apps;
        if (o.Preset is not null)
        {
            var p = catalog.Presets.FirstOrDefault(p => p.Id.Equals(o.Preset, StringComparison.OrdinalIgnoreCase))
                    ?? throw new ArgumentException($"Bilinmeyen hazır paket: {o.Preset}");
            var set = p.Apps.ToHashSet(StringComparer.OrdinalIgnoreCase);
            apps = apps.Where(a => set.Contains(a.Id));
        }
        if (o.Category is not null) apps = apps.Where(a => a.Category.Contains(o.Category, StringComparison.CurrentCultureIgnoreCase));
        if (o.Search is not null)
            apps = apps.Where(a => new[] { a.Id, a.Name, a.Winget, a.Msstore, a.Description }
                .Any(s => s?.Contains(o.Search, StringComparison.CurrentCultureIgnoreCase) == true));

        Dictionary<string, InstalledPackage>? installed = null;
        if (!o.NoStatus || o.Installed)
        {
            if (winget is null) Out.Warn("winget bulunamadı; kurulu durumu gösterilemiyor.");
            else
            {
                Out.Dim("Kurulu uygulamalar okunuyor (winget export)...");
                installed = winget.GetInstalled();
            }
        }
        var list = apps.ToList();
        if (o.Installed && installed is not null) list = list.Where(a => a.Package is { } p && installed.ContainsKey(p.Id)).ToList();

        foreach (var g in list.GroupBy(a => a.Category))
        {
            Out.Header($"{g.Key}  ({g.Count()})");
            foreach (var a in g)
            {
                var state = installed is null ? "" : a.Package is { } p && installed.TryGetValue(p.Id, out var inst) ? "KURULU" : "";
                var src = a.Winget is not null ? "" : a.Msstore is not null ? " [Store]" : " [elle]";
                Console.Write($"  {(state.Length > 0 ? "*" : " ")} {a.Id,-18} ");
                Console.Write($"{Out.Trunc(a.Name + src, 34),-35}");
                Out.Dim(Out.Trunc(a.Description ?? "", 70));
                if (a.Note is not null) Out.Warn($"{"",23}! {a.Note}");
            }
        }
        Console.WriteLine();
        var instCount = installed is null ? "" : $" | kurulu: {list.Count(a => a.Package is { } p && installed.ContainsKey(p.Id))} (*)";
        Out.Info($"{list.Count} uygulama{instCount}");
        return 0;
    }

    private static int Install(AppCatalog catalog, WingetClient winget, Opts o, CancellationToken ct)
    {
        var jobs = Resolve(catalog, o, allowPreset: true);
        if (jobs.Count == 0) throw new ArgumentException("Kurulacak uygulama verilmedi (kimlik veya --preset).");
        return RunJobs(AppOperation.Install, jobs, winget, o, ct);
    }

    private static int Uninstall(AppCatalog catalog, WingetClient winget, Opts o, CancellationToken ct)
    {
        var jobs = Resolve(catalog, o, allowPreset: false);
        if (jobs.Count == 0) throw new ArgumentException("Kaldırılacak uygulama verilmedi.");
        return RunJobs(AppOperation.Uninstall, jobs, winget, o, ct);
    }

    private static int Upgrade(AppCatalog catalog, WingetClient winget, Opts o, CancellationToken ct)
    {
        Out.Dim("Güncellemeler kontrol ediliyor (winget list --upgrade-available)...");
        var upgrades = winget.GetUpgrades(o.IncludeUnknown, ct);
        var byId = upgrades.Where(u => u.Source.Length > 0).GroupBy(u => u.Id, StringComparer.OrdinalIgnoreCase)
                           .ToDictionary(g => g.Key, g => g.First(), StringComparer.OrdinalIgnoreCase);

        if (o.Ids.Count == 0 && !o.All)
        {
            if (upgrades.Count == 0) { Out.Ok("Tüm paketler güncel."); return 0; }
            foreach (var u in upgrades)
            {
                var app = catalog.FindByPackage(u.Id);
                Console.WriteLine($"  {Out.Trunc(app?.Name ?? u.Name, 40),-41} {u.Id,-38} {u.Version,-16} -> {u.Available,-16} {u.Source}");
            }
            Console.WriteLine();
            Out.Info($"{upgrades.Count} güncelleme var.  Hepsi: winopt apps upgrade --all   Seçili: winopt apps upgrade <id> ...");
            var noSource = upgrades.Count(u => u.Source.Length == 0);
            if (noSource > 0) Out.Dim($"{noSource} paketin kaynağı belirsiz; bunlar --all ile güncellenmez.");
            return 0;
        }

        List<AppJob> jobs;
        if (o.All)
            jobs = byId.Values.Select(u => AppJob.ForUpgrade(catalog, u)).ToList();
        else
        {
            jobs = Resolve(catalog, o, allowPreset: false);
            foreach (var j in jobs.Where(j => j.Package is not null && !byId.ContainsKey(j.Package.Id)))
                Out.Dim($"  {j.Key}: güncelleme yok veya kurulu değil");
            jobs = jobs.Where(j => j.Package is not null && byId.ContainsKey(j.Package.Id))
                       .Select(j => j with { TargetVersion = byId[j.Package!.Id].Available }).ToList();
        }
        if (jobs.Count == 0) { Out.Ok("Güncellenecek bir şey yok."); return 0; }
        return RunJobs(AppOperation.Upgrade, jobs, winget, o, ct);
    }

    private static int Export(AppCatalog catalog, WingetClient winget, Opts o)
    {
        if (o.Output is null) throw new ArgumentException("export için -o <dosya> gerekli");
        var set = AppSetStore.FromInstalled(catalog, winget.GetInstalled(), o.Others);
        AppSetStore.Save(set, o.Output);
        Out.Ok($"{set.Apps.Count} katalog uygulaması{(o.Others ? $" + {set.Packages.Count} diğer paket" : "")} yazıldı: {Path.GetFullPath(o.Output)}");
        if (!o.Others) Out.Dim("Katalogda olmayan kurulu paketleri de eklemek için: --others");
        return 0;
    }

    private static int Import(AppCatalog catalog, WingetClient winget, Opts o, CancellationToken ct)
    {
        if (o.Input is null) throw new ArgumentException("import için -i <dosya> gerekli");
        var set = AppSetStore.Load(o.Input);
        var (jobs, unknown) = AppSetStore.ToJobs(set, catalog);
        if (unknown.Count > 0) Out.Warn($"Katalogda olmayan kimlikler atlandı: {string.Join(", ", unknown)}");
        if (jobs.Count == 0) { Out.Info("Listede kurulacak uygulama yok."); return 0; }
        return RunJobs(AppOperation.Install, jobs, winget, o, ct);
    }

    // ---------------------------------------------------------------- ortak calistirici

    private static int RunJobs(AppOperation op, List<AppJob> jobs, WingetClient winget, Opts o, CancellationToken ct)
    {
        var installer = new AppInstaller(winget, o.LogDir);
        Out.Dim("Kurulu uygulamalar okunuyor (winget export)...");
        var installed = winget.GetInstalled(ct);
        var plan = installer.Run(op, jobs, new AppRunOptions { DryRun = true, Scope = o.Scope }, installed);

        var verb = op switch { AppOperation.Install => "KURULACAK", AppOperation.Upgrade => "GÜNCELLENECEK", _ => "KALDIRILACAK" };
        foreach (var r in plan.OrderBy(r => r.Outcome)) PrintResult(r, verb);
        foreach (var r in plan.Where(r => r.Outcome == AppOutcome.Planned && r.Job.App?.Note is not null))
            Out.Warn($"  ! {r.Job.Name}: {r.Job.App!.Note}");

        var todo = plan.Count(r => r.Outcome == AppOutcome.Planned);
        Console.WriteLine();
        if (todo == 0) { Out.Info("Yapılacak bir şey yok."); return 0; }
        if (o.DryRun) { Out.Info($"{todo} işlem planlandı (--dry-run: hiçbir şey yapılmadı)."); return 0; }

        if (op != AppOperation.Uninstall)
            Out.Dim("Not: devam ederseniz winget kaynak sözleşmeleri ve kurulan paketlerin lisans sözleşmeleri sizin adınıza kabul edilir (--accept-package-agreements).");
        if (!new SystemContext().IsElevated)
            Out.Dim("Not: yönetici değilsiniz; makine geneline kurulan uygulamalar için ayrıca UAC onayı istenebilir.");
        if (!o.Yes && !Confirm($"{todo} uygulama {verb.ToLowerInvariant()}. Devam edilsin mi? (e/h) ")) return 1;

        var results = installer.Run(op, jobs, new AppRunOptions
        {
            Scope = o.Scope,
            Cancellation = ct,
            OnStart = (j, i, n) => Out.Info($"\n[{i}/{n}] {j.Name}  ({j.Package})"),
            OnOutput = (_, line) => Out.Dim("    " + Out.Trunc(line.Trim(), 110)),
            OnDone = r => PrintResult(r, verb),
        }, installed);

        Console.WriteLine();
        Out.Header("Özet");
        foreach (var g in results.GroupBy(r => r.Outcome).OrderBy(g => g.Key))
            Console.WriteLine($"  {OutcomeText(g.Key, verb),-16} {g.Count(),3}  {Out.Trunc(string.Join(", ", g.Select(r => r.Job.Key)), 90)}");
        foreach (var r in results.Where(r => r.Outcome is AppOutcome.Failed or AppOutcome.Unverified))
            Out.Error($"  {r.Job.Key}: {r.Message}{(r.LogPath is not null && File.Exists(r.LogPath) ? $"\n      günlük: {r.LogPath}" : "")}");
        if (results.Any(r => r.Outcome == AppOutcome.DoneRebootRequired))
            Out.Warn("Bazı kurulumların tamamlanması için bilgisayarı yeniden başlatın.");
        Out.Dim($"Geçmiş: {Path.Combine(installer.LogDirectory, "history.jsonl")}");
        return results.Any(r => r.Outcome is AppOutcome.Failed or AppOutcome.Unverified) ? 3
             : results.Any(r => r.Outcome == AppOutcome.Cancelled) ? 130 : 0;
    }

    private static string OutcomeText(AppOutcome o, string verb) => o switch
    {
        AppOutcome.Planned => verb,
        AppOutcome.Done => "TAMAM",
        AppOutcome.DoneRebootRequired => "TAMAM+RESTART",
        AppOutcome.Skipped => "ATLANDI",
        AppOutcome.Manual => "ELLE",
        AppOutcome.Unverified => "DOĞRULANAMADI",
        AppOutcome.Failed => "HATA",
        AppOutcome.Cancelled => "İPTAL",
        _ => o.ToString(),
    };

    private static void PrintResult(AppJobResult r, string verb)
    {
        var text = $"  {OutcomeText(r.Outcome, verb),-16} {r.Job.Key,-22} {Out.Trunc(r.Job.Name, 32),-33} {Out.Trunc(r.Message, 70)}";
        switch (r.Outcome)
        {
            case AppOutcome.Done or AppOutcome.DoneRebootRequired: Out.Ok(text); break;
            case AppOutcome.Failed or AppOutcome.Unverified: Out.Error(text); break;
            case AppOutcome.Planned or AppOutcome.Manual or AppOutcome.Cancelled: Out.Warn(text); break;
            default: Out.Dim(text); break;
        }
    }

    private static bool Confirm(string question)
    {
        if (Console.IsInputRedirected) { Out.Error("Onay için etkileşimli terminal gerekli; --yes kullanın."); return false; }
        Console.Write(question);
        var answer = Console.ReadLine()?.Trim().ToLowerInvariant();
        return answer is "e" or "evet" or "y" or "yes";
    }
}
