using System.Text;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Apps;
using WinOpt.Core.Storage;

namespace WinOpt.Cli;

internal static class Program
{
    private const string Usage = """
        winopt - Windows optimizasyon motoru (prototip)

        Kullanim:
          winopt list    [--catalog gizlilik,ag,kisisellestirme,performans,gaming,guc]
          winopt audit   [--catalog ...] [--only id1,id2] [--details]
          winopt apply   [--catalog ...] [--only id1,id2] [--dry-run] [--yes]
                         [--no-restore-point] [--restart-explorer]
          winopt revert  [--journal <yol>] [--yes] [--restart-explorer]
          winopt journals
          winopt validate
          winopt measure    5 saniyelik CPU ve RAM ortalaması
          winopt hardware   Sistem ve donanım bilgileri
          winopt storage [--details] [--browsers] | --history   Salt okunur disk taraması veya geçmiş
          winopt startup  [--only ad1,ad2] [--details]   Başlangıç uygulamalarını listele
          winopt services [--only ad1,ad2] [--details]   Servisleri ve bağımlılıklarını listele
          winopt debloat [--only paketAdı,...]   Salt okunur tarama ve kaldırma önizlemesi
          winopt debloat --profiles | --profile profilAdı | --history
          winopt bench   [--rounds 3] [--no-ping]   DNS hiz testi + ping/jitter (salt okunur)
          winopt apps ...       uygulama yukleyici (winget) -> winopt apps help

        Secenekler:
          --catalog      Sadece bu kataloglar (varsayilan: hepsi)
          --only         Sadece bu ayar kimlikleri. Verilmezse 'apply' sadece varsayilan [V] ayarlari uygular.
          --dry-run      Neyin degisecegini gosterir, hicbir sey yapmaz.
          --catalog-dir  Katalog klasoru (varsayilan: programin yanindaki catalogs\)
          --journal-dir  Journal klasoru (varsayilan: %ProgramData%\WinOpt\journals)
        """;

    private static int Main(string[] args)
    {
        Console.OutputEncoding = Encoding.UTF8;
        if (args.Length > 0 && args[0].Equals("apps", StringComparison.OrdinalIgnoreCase))
            return AppsCli.Run(args[1..]);
        try
        {
            var opts = Options.Parse(args);
            if (opts.Command == "hardware")
            {
                foreach (var item in WinOpt.Core.Platform.Hardware.Read()) Console.WriteLine(item);
                return 0;
            }
            if (opts.Command == "storage")
            {
                if (opts.History)
                {
                    var history = new CleanupHistory().Read();
                    if (history.Length == 0) Console.WriteLine("Henüz temizlik kaydı yok.");
                    foreach (var entry in history) Console.WriteLine(entry);
                    return 0;
                }
                foreach (var drive in DiskCleanup.Volumes()) Console.WriteLine(drive.Summary);
                var scan = new DiskCleanup().Scan(includeBrowsers: opts.Browsers);
                foreach (var group in scan.Files.GroupBy(x => x.Group))
                {
                    Console.WriteLine($"{group.Key} • {group.Count()} dosya • {DiskCleanup.Size(group.Sum(x => x.Length))}");
                    if (opts.Details) foreach (var file in group) Console.WriteLine($"  {file}");
                }
                Console.WriteLine($"14 günden eski {scan.Files.Length} dosya • {DiskCleanup.Size(scan.Files.Sum(x => x.Length))} • {scan.Skipped} öğe atlandı • Salt okunur tarama");
                return 0;
            }
            if (opts.Command is "startup" or "services")
            {
                try
                {
                    var manager = new WinOpt.Core.Handlers.StartupManager();
                    var rows = opts.Command == "startup" ? manager.Applications() : manager.Services();
                    if (opts.Only.Count > 0)
                        rows = rows.Where(r => opts.Only.Contains(r.Name, StringComparer.OrdinalIgnoreCase)).ToArray();
                    foreach (var row in rows)
                    {
                        Console.WriteLine($"{(row.Editable ? "[+]" : "[-]")} {row.Title} • {row.Detail} • {row.ModeLabel}");
                        if (!opts.Details) continue;
                        Console.WriteLine($"  {row.Note}");
                        if (row.IsService) Console.WriteLine(WinOpt.Core.Handlers.StartupManager.Dependencies(row.Name));
                    }
                    Console.WriteLine($"{rows.Length} kayıt • {rows.Count(r => r.Editable)} düzenlenebilir [+] • Salt okunur tarama");
                    return 0;
                }
                catch (Exception ex) { Out.Error(ex.Message); return 3; }
            }
            if (opts.Command == "debloat")
            {
                try
                {
                    if (opts.History)
                    {
                        var entries = new DebloatHistory().Read(out var skipped);
                        foreach (var entry in entries)
                        {
                            Console.WriteLine($"{entry.Title} • {entry.Details} • {entry.Family}");
                            if (entry.Error != null) Console.WriteLine($"  {entry.Error}");
                        }
                        Console.WriteLine($"{entries.Length} işlem • {skipped} okunamayan kayıt");
                        return 0;
                    }
                    if (opts.Profiles)
                    {
                        foreach (var p in DebloatProfile.All) Console.WriteLine($"{p.Id} • {p.Title} • {p.Description}");
                        return 0;
                    }
                    var profile = opts.Profile == null ? null : DebloatProfile.All.FirstOrDefault(p =>
                        p.Id.Equals(opts.Profile, StringComparison.OrdinalIgnoreCase))
                        ?? throw new ArgumentException("Profil bulunamadı. winopt debloat --profiles ile listeleyin.");
                    var items = new WinOpt.Core.Apps.Debloat().ScanAsync().GetAwaiter().GetResult();
                    var ids = opts.Only.ToHashSet(StringComparer.OrdinalIgnoreCase);
                    var rows = profile?.Select(items) ?? items.Where(x => ids.Count == 0 ? x.Package != null : ids.Contains(x.App.Name)).ToArray();
                    if (profile != null) Console.WriteLine($"{profile.Title} • {rows.Length} eşleşme");
                    if (ids.Count > 0 && rows.Length != ids.Count)
                        throw new ArgumentException("Listede olmayan paket adı. Önce winopt debloat ile tarayın.");
                    Console.WriteLine("Salt okunur önizleme • Kaldırmak için WinOpt > Debloat bölümünü kullanın.");
                    foreach (var row in rows)
                        Console.WriteLine($"{row.App.Title} • {row.App.Name} • {row.Status}\n  {row.App.Effect}");
                    Console.WriteLine($"{items.Length} tanımlı uygulama • {items.Count(x => x.CanRemove)} kaldırılabilir.");
                    return 0;
                }
                catch (Exception ex) { Out.Error(ex.Message); return 3; }
            }
            if (opts.Command == "measure")
            {
                try
                {
                    Console.WriteLine(WinOpt.Core.Platform.PerformanceSample.MeasureAsync().GetAwaiter().GetResult().Summary);
                    return 0;
                }
                catch (Exception ex) { Out.Error(ex.Message); return 3; }
            }
            if (opts.Command is null or "help" or "-h" or "--help") { Console.WriteLine(Usage); return 0; }

            var handlers = HandlerRegistry.CreateDefault();
            var load = CatalogLoader.LoadDirectory(opts.CatalogDir, handlers);
            if (!load.Ok)
            {
                Out.Error("Katalog hataları:");
                foreach (var e in load.Errors) Out.Error("  " + e);
                return 2;
            }

            var ctx = new SystemContext();
            var engine = new TweakEngine(handlers, ctx, new JournalStore(opts.JournalDir));

            return opts.Command switch
            {
                "list" => Commands.List(load, opts),
                "audit" => Commands.Audit(load, engine, opts),
                "apply" => Commands.Apply(load, engine, opts),
                "revert" => Commands.Revert(engine, opts),
                "journals" => Commands.Journals(engine),
                "validate" => Commands.Validate(load),
                "bench" => BenchCli.Run(load, opts),
                _ => throw new ArgumentException($"Bilinmeyen komut: {opts.Command}"),
            };
        }
        catch (ArgumentException ex)
        {
            Out.Error(ex.Message);
            Console.WriteLine();
            Console.WriteLine(Usage);
            return 64;
        }
    }
}

internal sealed class Options
{
    public string? Command { get; private set; }
    public HashSet<string> Catalogs { get; } = new(StringComparer.OrdinalIgnoreCase);
    public List<string> Only { get; } = new();
    public bool DryRun { get; private set; }
    public bool Yes { get; private set; }
    public bool Details { get; private set; }
    public bool NoRestorePoint { get; private set; }
    public bool RestartExplorer { get; private set; }
    public string? Journal { get; private set; }
    public string CatalogDir { get; private set; } = Path.Combine(AppContext.BaseDirectory, "catalogs");
    public string? JournalDir { get; private set; }
    public int Rounds { get; private set; } = 3;
    public bool NoPing { get; private set; }
    public bool History { get; private set; }
    public bool Browsers { get; private set; }
    public bool Profiles { get; private set; }
    public string? Profile { get; private set; }

    public static Options Parse(string[] args)
    {
        var o = new Options();
        for (var i = 0; i < args.Length; i++)
        {
            var a = args[i];
            string Next() => i + 1 < args.Length ? args[++i] : throw new ArgumentException($"{a} bir değer bekliyor");
            IEnumerable<string> Csv(string s) => s.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            switch (a)
            {
                case "--history": o.History = true; break;
                case "--browsers": o.Browsers = true; break;
                case "--profiles": o.Profiles = true; break;
                case "--profile": o.Profile = Next(); break;
                case "--catalog": foreach (var c in Csv(Next())) o.Catalogs.Add(c); break;
                case "--only": o.Only.AddRange(Csv(Next())); break;
                case "--dry-run": o.DryRun = true; break;
                case "--yes" or "-y": o.Yes = true; break;
                case "--details": o.Details = true; break;
                case "--no-restore-point": o.NoRestorePoint = true; break;
                case "--restart-explorer": o.RestartExplorer = true; break;
                case "--journal": o.Journal = Next(); break;
                case "--catalog-dir": o.CatalogDir = Next(); break;
                case "--journal-dir": o.JournalDir = Next(); break;
                case "--rounds": o.Rounds = int.TryParse(Next(), out var n) && n is >= 1 and <= 10 ? n : throw new ArgumentException("--rounds 1-10 arası olmalı"); break;
                case "--no-ping": o.NoPing = true; break;
                default:
                    if (a.StartsWith('-')) throw new ArgumentException($"Bilinmeyen seçenek: {a}");
                    if (o.Command is not null) throw new ArgumentException($"Beklenmeyen argüman: {a}");
                    o.Command = a.ToLowerInvariant();
                    break;
            }
        }
        if (o.Browsers && (o.Command != "storage" || o.History))
            throw new ArgumentException("--browsers yalnızca depolama taramasında kullanılabilir.");
        if ((o.History && o.Command != "storage") || o.Profiles || o.Profile != null)
        {
            if (o.Command != "debloat" || o.Only.Count > 0 || new[] { o.History, o.Profiles, o.Profile != null }.Count(v => v) > 1)
                throw new ArgumentException("Debloat için --history, --profiles, --profile ve --only seçeneklerinden yalnızca birini kullanın.");
        }
        return o;
    }
}

internal static class Commands
{
    private static IEnumerable<TweakDef> Scope(CatalogLoadResult load, Options o)
    {
        var unknown = o.Catalogs.Where(c => load.Catalogs.All(k => !k.Id.Equals(c, StringComparison.OrdinalIgnoreCase))).ToList();
        if (unknown.Count > 0) throw new ArgumentException($"Bilinmeyen katalog: {string.Join(", ", unknown)} (mevcut: {string.Join(", ", load.Catalogs.Select(c => c.Id))})");
        return load.Catalogs.Where(c => o.Catalogs.Count == 0 || o.Catalogs.Contains(c.Id)).SelectMany(c => c.Tweaks);
    }

    private static List<TweakDef> Select(CatalogLoadResult load, Options o, bool defaultsOnly)
    {
        var scope = Scope(load, o).ToList();
        if (o.Only.Count == 0) return defaultsOnly ? scope.Where(t => t.Default).ToList() : scope;
        var byId = load.AllTweaks.ToDictionary(t => t.Id, StringComparer.OrdinalIgnoreCase);
        var missing = o.Only.Where(id => !byId.ContainsKey(id)).ToList();
        if (missing.Count > 0) throw new ArgumentException($"Bilinmeyen ayar: {string.Join(", ", missing)}  ->  winopt list");
        return o.Only.Select(id => byId[id]).Distinct().ToList();
    }

    public static int List(CatalogLoadResult load, Options o)
    {
        foreach (var cat in load.Catalogs.Where(c => o.Catalogs.Count == 0 || o.Catalogs.Contains(c.Id)))
        {
            Out.Header($"{cat.Title}  ({cat.Id}, {cat.Tweaks.Count} ayar)");
            foreach (var g in cat.Tweaks.GroupBy(t => t.Category))
            {
                Out.Dim($"  {g.Key}");
                foreach (var t in g)
                {
                    Console.Write($"    {(t.Default ? "[V]" : "   ")} ");
                    Out.Risk(t.Risk);
                    Console.WriteLine($" {t.Id,-34} {t.Title}");
                    if (!string.IsNullOrEmpty(t.Breaks)) Out.Warn($"                                                ! {t.Breaks}");
                }
            }
            Console.WriteLine();
        }
        Out.Dim("[V] = varsayılan (--only verilmeden 'apply' ile uygulanır).  Risk: [G]üvenli [O]rta [D]ikkat");
        return 0;
    }

    public static int Audit(CatalogLoadResult load, TweakEngine engine, Options o)
    {
        var statuses = engine.Audit(Select(load, o, defaultsOnly: false));
        Out.Dim($"Windows build {engine.Context.BuildString} | yönetici: {(engine.Context.IsElevated ? "evet" : "hayır")}");
        foreach (var cat in statuses.GroupBy(s => s.Tweak.CatalogId))
        {
            Out.Header(cat.Key);
            foreach (var s in cat)
            {
                Out.State(s.State);
                var relevant = s.Actions.Where(a => a.Result?.State != DetectState.NotApplicable).ToList();
                var summary = s.State switch
                {
                    TweakState.NotApplicable => s.Reason ?? "uygulanamaz",
                    TweakState.Error => s.Reason ?? s.Actions.FirstOrDefault(a => a.Error is not null)?.Error ?? "hata",
                    _ when relevant.Count == 1 => $"şimdi: {relevant[0].Result!.Current}",
                    _ => $"{relevant.Count(a => a.Result!.State == DetectState.Applied)}/{relevant.Count} uygulanmış",
                };
                Console.WriteLine($" {(s.Tweak.Default ? "[V]" : "   ")} {s.Tweak.Id,-34} {Out.Trunc(summary, 60)}");
                if (o.Details)
                    foreach (var a in s.Actions)
                        Out.Dim($"        {(a.Error is not null ? "HATA" : a.Result!.State.ToString()),-13} {Out.Trunc(a.Instance.Label, 70)} = {a.Error ?? a.Result!.Current}");
            }
        }
        var open = statuses.Count(s => s.State is TweakState.NotApplied or TweakState.Partial);
        Console.WriteLine();
        Out.Info($"{statuses.Count} ayar | uygulanmamış/kısmi: {open} | uygulanmış: {statuses.Count(s => s.State == TweakState.Applied)} | uygulanamaz: {statuses.Count(s => s.State == TweakState.NotApplicable)} | hata: {statuses.Count(s => s.State == TweakState.Error)}");
        return 0;
    }

    public static int Apply(CatalogLoadResult load, TweakEngine engine, Options o)
    {
        var selected = Select(load, o, defaultsOnly: true);
        foreach (var g in selected.Where(t => t.ExclusiveGroup is not null).GroupBy(t => t.ExclusiveGroup))
            if (g.Count() > 1) throw new ArgumentException($"Çelişen seçim ({g.Key}): {string.Join(", ", g.Select(t => t.Id))} birlikte uygulanamaz.");

        var plan = engine.Apply(selected, new ApplyOptions { DryRun = true });
        var planned = plan.Items.Where(i => i.Outcome == ApplyOutcome.Planned).ToList();
        PrintApply(plan);
        if (o.DryRun || planned.Count == 0)
        {
            if (planned.Count == 0) Out.Info("Değişecek bir şey yok.");
            return 0;
        }

        var needAdmin = engine.Audit(selected).Where(s => s.State is TweakState.NotApplied or TweakState.Partial && s.RequiresAdmin).Select(s => s.Tweak.Id).ToList();
        if (needAdmin.Count > 0 && !engine.Context.IsElevated)
        {
            Out.Error($"Şu ayarlar yönetici yetkisi ister: {string.Join(", ", needAdmin)}");
            Out.Error("Terminali 'Yönetici olarak çalıştır' ile açın (kendi kullanıcı hesabınızla).");
            return 5;
        }

        if (!o.Yes && !Confirm($"{planned.Count} değişiklik uygulanacak. Devam edilsin mi? (e/h) ")) return 1;

        var label = o.Catalogs.Count == 1 ? o.Catalogs.First() : string.Join("+", selected.Select(t => t.CatalogId).Distinct());
        var result = engine.Apply(selected, new ApplyOptions
        {
            ExpectedPowerScheme = plan.PowerScheme,
            CreateRestorePoint = !o.NoRestorePoint && engine.Context.IsElevated,
            RestartExplorer = o.RestartExplorer,
            Label = label,
            Log = m => Out.Dim("  > " + m),
        });
        Console.WriteLine();
        PrintApply(result);
        foreach (var n in result.Notes) Out.Dim(n);
        if (result.JournalPath is not null) Out.Info($"Journal: {result.JournalPath}\nGeri almak için: winopt revert --journal \"{result.JournalPath}\"");
        return result.HasFailures ? 3 : 0;
    }

    public static int Revert(TweakEngine engine, Options o)
    {
        var path = o.Journal ?? engine.Journals.ListActive().FirstOrDefault()?.FullName;
        if (path is null) { Out.Error($"Geri alınacak journal yok ({engine.Journals.Directory})."); return 4; }
        var journal = engine.Journals.Load(path);
        Out.Header($"Geri alınacak: {Path.GetFileName(path)}  ({journal.CreatedAt:dd.MM.yyyy HH:mm}, {journal.Entries.Count} değişiklik, build {journal.WindowsBuild})");
        foreach (var e in journal.Entries) Out.Dim($"  {e.TweakId,-34} {Out.Trunc(e.Label, 70)}");
        if (!engine.Context.IsElevated) Out.Warn("Uyarı: yönetici değilsiniz; HKLM/servis/ağ değişiklikleri geri alınamayabilir.");
        if (!o.Yes && !Confirm("Geri alınsın mi? (e/h) ")) return 1;

        var r = engine.Revert(path, o.RestartExplorer);
        foreach (var i in r.Items)
        {
            if (i.Success) Out.Ok($"  GERİ ALINDI{i.TweakId}: {Out.Trunc(i.Label, 70)}");
            else Out.Error($"  HATA         {i.TweakId}: {i.Label}: {i.Message}");
        }
        if (r.HasFailures) Out.Warn("Bazı maddeler geri alınamadı; journal yerinde bırakıldı (tekrar deneyebilirsiniz).");
        return r.HasFailures ? 3 : 0;
    }

    public static int Journals(TweakEngine engine)
    {
        var files = engine.Journals.ListActive().ToList();
        if (files.Count == 0) { Out.Info($"Aktif journal yok ({engine.Journals.Directory})."); return 0; }
        foreach (var f in files)
        {
            var j = engine.Journals.Load(f.FullName);
            Console.WriteLine($"{j.CreatedAt:dd.MM.yyyy HH:mm}  {j.Entries.Count,3} değişiklik  {f.FullName}");
        }
        return 0;
    }

    public static int Validate(CatalogLoadResult load)
    {
        foreach (var c in load.Catalogs)
            Out.Ok($"{c.Id}: {c.Tweaks.Count} ayar, {c.Tweaks.Sum(t => t.Actions.Count)} eylem - geçerli");
        return 0;
    }

    private static void PrintApply(ApplyResult r)
    {
        foreach (var i in r.Items.OrderBy(i => i.Outcome))
        {
            var text = $"  {Out.OutcomeText(i.Outcome),-14} {i.TweakId,-34} {Out.Trunc(i.Label, 60)}{(i.Message is null ? "" : "  " + Out.Trunc(i.Message, 50))}";
            switch (i.Outcome)
            {
                case ApplyOutcome.Applied: Out.Ok(text); break;
                case ApplyOutcome.Failed or ApplyOutcome.Unverified: Out.Error(text); break;
                case ApplyOutcome.Planned: Out.Warn(text); break;
                default: Out.Dim(text); break;
            }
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

internal static class Out
{
    private static void W(ConsoleColor c, string s) { var old = Console.ForegroundColor; Console.ForegroundColor = c; Console.WriteLine(s); Console.ForegroundColor = old; }
    public static void Header(string s) { Console.WriteLine(); W(ConsoleColor.Cyan, s); }
    public static void Info(string s) => W(ConsoleColor.Cyan, s);
    public static void Ok(string s) => W(ConsoleColor.Green, s);
    public static void Warn(string s) => W(ConsoleColor.Yellow, s);
    public static void Error(string s) => W(ConsoleColor.Red, s);
    public static void Dim(string s) => W(ConsoleColor.DarkGray, s);

    public static string Trunc(string s, int n) => s.Length <= n ? s : s[..(n - 1)] + "…";

    public static void Risk(string risk)
    {
        var (c, t) = risk switch { "caution" => (ConsoleColor.Red, "[D]"), "moderate" => (ConsoleColor.Yellow, "[O]"), _ => (ConsoleColor.Green, "[G]") };
        var old = Console.ForegroundColor; Console.ForegroundColor = c; Console.Write(t); Console.ForegroundColor = old;
    }

    public static void State(TweakState s)
    {
        var (c, t) = s switch
        {
            TweakState.Applied => (ConsoleColor.Green, "OK    "),
            TweakState.NotApplied => (ConsoleColor.Yellow, "AÇIK  "),
            TweakState.Partial => (ConsoleColor.Yellow, "KISMİ "),
            TweakState.NotApplicable => (ConsoleColor.DarkGray, "YOK   "),
            _ => (ConsoleColor.Red, "HATA  "),
        };
        var old = Console.ForegroundColor; Console.ForegroundColor = c; Console.Write("  " + t); Console.ForegroundColor = old;
    }

    public static string OutcomeText(ApplyOutcome o) => o switch
    {
        ApplyOutcome.Applied => "UYGULANDI",
        ApplyOutcome.AlreadyApplied => "ZATEN",
        ApplyOutcome.NotApplicable => "UYGULANAMAZ",
        ApplyOutcome.Unverified => "DOĞRULANAMADI",
        ApplyOutcome.Failed => "HATA",
        ApplyOutcome.Planned => "DEĞİŞECEK",
        _ => o.ToString(),
    };
}
