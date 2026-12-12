using WinOpt.Core.Apps;

namespace WinOpt.Core.Tests;

/// <summary>winget.exe yerine gecen sahte calistirici: komutlari kaydeder, sirayla hazir cevap doner.</summary>
internal sealed class FakeWinget : IWingetRunner
{
    public List<IReadOnlyList<string>> Calls { get; } = new();
    public Dictionary<string, InstalledPackage> Installed { get; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>install/upgrade/uninstall icin sirayla donecek cikis kodlari (bos ise 0).</summary>
    public Queue<int> Codes { get; } = new();
    /// <summary>Basarili kurulumda paketi kurulu listesine ekle (dogrulamanin gecmesi icin).</summary>
    public bool RegisterOnSuccess { get; set; } = true;
    /// <summary>Basarili kurulum/guncellemeden sonra raporlanacak surum.</summary>
    public string NewVersion { get; set; } = "2.0";
    /// <summary>false: upgrade "basarili" doner ama surum degismez (bozuk kurucu senaryosu).</summary>
    public bool ChangeVersionOnUpgrade { get; set; } = true;

    public WingetRun Run(IReadOnlyList<string> args, Action<string>? onLine = null, CancellationToken ct = default)
    {
        Calls.Add(args);
        switch (args[0])
        {
            case "list":
                return new WingetRun(Codes.TryDequeue(out var codeForList) ? codeForList : 0, []);
            case "export":
            {
                var path = args[2];
                var pkgs = string.Join(",", Installed.Values.Select(p => $"{{\"PackageIdentifier\":\"{p.Id}\",\"Version\":\"{p.Version}\"}}"));
                File.WriteAllText(path, $"{{\"Sources\":[{{\"SourceDetails\":{{\"Name\":\"winget\"}},\"Packages\":[{pkgs}]}}]}}");
                return new WingetRun(0, Array.Empty<string>());
            }
            case "install" or "upgrade" or "uninstall":
            {
                var code = Codes.Count > 0 ? Codes.Dequeue() : 0;
                var id = args[args.ToList().IndexOf("--id") + 1];
                onLine?.Invoke($"fake {args[0]} {id}");
                var success = code == 0 || WingetCodes.Describe(code).Kind == WingetResultKind.RebootRequired;
                if (success && RegisterOnSuccess)
                {
                    if (args[0] == "uninstall") Installed.Remove(id);
                    else if (args[0] == "install" || ChangeVersionOnUpgrade) Installed[id] = new InstalledPackage(id, NewVersion, "winget");
                }
                return new WingetRun(code, new[] { $"fake {args[0]} {id}" });
            }
            default: return new WingetRun(0, Array.Empty<string>());
        }
    }
}

public sealed class AppTests
{
    [Fact]
    public void LegacyWingetReadsWithoutLocaleFlag()
    {
        var fake = new FakeWinget();
        var client = new WingetClient(fake);
        client.GetInstalled();
        Assert.DoesNotContain("--output-locale", fake.Calls.Single());
        fake.Codes.Enqueue(unchecked((int)0x8A150002));
        client.GetUpgrades();
        Assert.Contains("--output-locale", fake.Calls[1]);
        Assert.DoesNotContain("--output-locale", fake.Calls[2]);
    }
    private static readonly string CatalogDir = Path.Combine(AppContext.BaseDirectory, "catalogs", "apps");

    private static AppDef App(string id, string? winget = null, string? store = null, string? scope = null) =>
        new() { Id = id, Name = id, Category = "Test", Winget = winget, Msstore = store, Scope = scope, Homepage = "https://example.org" };

    private static (AppInstaller, FakeWinget) Make()
    {
        var fake = new FakeWinget();
        var dir = Path.Combine(Path.GetTempPath(), "winopt-tests", Guid.NewGuid().ToString("N"));
        return (new AppInstaller(new WingetClient(fake), dir) { RetryDelay = TimeSpan.Zero }, fake);
    }

    [Fact]
    public void ShippedAppCatalog_IsValid()
    {
        var cat = AppCatalogLoader.LoadDirectory(CatalogDir);
        Assert.True(cat.Ok, string.Join("\n", cat.Errors));
        Assert.True(cat.Apps.Count > 150);
        Assert.Contains(cat.Presets, p => p.Id == "oyuncu");
    }

    [Fact]
    public void InvalidAppCatalog_IsRejected()
    {
        var cat = new AppCatalog();
        cat.Apps.Add(App("a", winget: "Foo.Bar"));
        cat.Apps.Add(App("a", winget: "Foo Bar"));               // tekrar + bosluklu kimlik
        cat.Apps.Add(App("b", store: "kisa"));                    // gecersiz store kimligi
        cat.Apps.Add(new AppDef { Id = "c", Name = "c", Category = "x" }); // paket de homepage de yok
        cat.Presets.Add(new AppPreset { Id = "p", Title = "p", Apps = { "yok" } });
        AppCatalogLoader.Validate(cat);
        Assert.Equal(5, cat.Errors.Count);
    }

    [Fact]
    public void Install_SkipsInstalled_RunsRest_AndVerifies()
    {
        var (inst, fake) = Make();
        fake.Installed["Foo.Old"] = new InstalledPackage("Foo.Old", "1.0", "winget");
        var jobs = new[] { AppJob.From(App("old", "Foo.Old")), AppJob.From(App("new", "Foo.New")), AppJob.From(App("manual")) };

        var plan = inst.Run(AppOperation.Install, jobs, new AppRunOptions { DryRun = true });
        Assert.Equal(new[] { AppOutcome.Skipped, AppOutcome.Planned, AppOutcome.Manual }, plan.Select(r => r.Outcome));
        Assert.DoesNotContain(fake.Calls, c => c[0] == "install");

        fake.Calls.Clear();
        var res = inst.Run(AppOperation.Install, jobs, new AppRunOptions());
        Assert.Equal(AppOutcome.Done, res[1].Outcome);
        var call = Assert.Single(fake.Calls, c => c[0] == "install");
        Assert.Equal(new[] { "install", "--id", "Foo.New", "--exact", "--source", "winget", "--silent", "--accept-package-agreements" }, call.Take(8));
        Assert.Contains("--disable-interactivity", call);
        Assert.Equal(2, fake.Calls.Count(c => c[0] == "export")); // once + dogrulama
        Assert.True(File.Exists(Path.Combine(inst.LogDirectory, "history.jsonl")));
    }

    [Fact]
    public void Install_NoApplicableInstaller_RetriesWithoutScope()
    {
        var (inst, fake) = Make();
        fake.Codes.Enqueue(WingetCodes.NoApplicableInstaller);
        fake.Codes.Enqueue(0);
        var res = inst.Run(AppOperation.Install, new[] { AppJob.From(App("x", "Foo.X")) }, new AppRunOptions { Scope = "machine" });
        var calls = fake.Calls.Where(c => c[0] == "install").ToList();
        Assert.Equal(2, calls.Count);
        Assert.Contains("--scope", calls[0]);
        Assert.DoesNotContain("--scope", calls[1]);
        Assert.Equal(AppOutcome.Done, res[0].Outcome);
        Assert.Equal(2, res[0].Attempts);
    }

    [Fact]
    public void Install_DownloadFailedTwice_Fails_HashMismatch_NoRetry()
    {
        var (inst, fake) = Make();
        fake.Codes.Enqueue(WingetCodes.DownloadFailed);
        fake.Codes.Enqueue(WingetCodes.DownloadFailed);
        fake.Codes.Enqueue(WingetCodes.HashMismatch);
        var res = inst.Run(AppOperation.Install, new[] { AppJob.From(App("a", "Foo.A")), AppJob.From(App("b", "Foo.B")) }, new AppRunOptions());
        Assert.Equal(AppOutcome.Failed, res[0].Outcome);
        Assert.Equal(2, res[0].Attempts);
        Assert.Equal(AppOutcome.Failed, res[1].Outcome);
        Assert.Equal(1, res[1].Attempts);
        Assert.Contains("hash", res[1].Message);
    }

    [Fact]
    public void Install_SuccessButNotDetected_IsUnverified_RebootCodeIsDone()
    {
        var (inst, fake) = Make();
        fake.RegisterOnSuccess = false;
        fake.Codes.Enqueue(0);
        fake.Codes.Enqueue(WingetCodes.RebootRequiredToFinish);
        var res = inst.Run(AppOperation.Install, new[] { AppJob.From(App("a", "Foo.A")), AppJob.From(App("b", "Foo.B")) }, new AppRunOptions());
        Assert.Equal(AppOutcome.Unverified, res[0].Outcome);
        Assert.Equal(AppOutcome.Unverified, res[1].Outcome); // reboot gerekse de paket gorunmuyorsa dogrulanamadi
    }

    [Fact]
    public void Install_PackageNotInSource_IsFailure_NotSkip()
    {
        var (inst, fake) = Make();
        fake.Codes.Enqueue(WingetCodes.NoApplicationsFound);
        var res = inst.Run(AppOperation.Install, new[] { AppJob.From(App("x", "Foo.Missing")) }, new AppRunOptions());
        Assert.Equal(AppOutcome.Failed, res[0].Outcome);
        Assert.Contains("bulunamadı", res[0].Message);
    }

    private static (AppInstaller, FakeWinget, AppJob) UpgradeSetup(string? target = "2.0")
    {
        var (inst, fake) = Make();
        fake.Installed["Foo.U"] = new InstalledPackage("Foo.U", "1.0", "winget");
        return (inst, fake, AppJob.From(App("u", "Foo.U")) with { TargetVersion = target });
    }

    [Fact]
    public void Upgrade_VersionChanged_IsDone_WithVersions()
    {
        var (inst, _, job) = UpgradeSetup();
        var r = Assert.Single(inst.Run(AppOperation.Upgrade, new[] { job }, new AppRunOptions()));
        Assert.Equal(AppOutcome.Done, r.Outcome);
        Assert.Equal("Güncellendi (1.0 -> 2.0)", r.Message);
    }

    [Fact]
    public void Upgrade_VersionUnchanged_IsUnverified_AndLogged()
    {
        var (inst, fake, job) = UpgradeSetup();
        fake.ChangeVersionOnUpgrade = false;
        var r = Assert.Single(inst.Run(AppOperation.Upgrade, new[] { job }, new AppRunOptions()));
        Assert.Equal(AppOutcome.Unverified, r.Outcome);
        Assert.Contains("sürüm değişmedi (1.0)", r.Message);
        var history = File.ReadAllLines(Path.Combine(inst.LogDirectory, "history.jsonl"));
        Assert.Equal(2, history.Length); // islem + dogrulama kaydi
        Assert.Contains("\"verification\":true", history[1]);
        Assert.Contains("Unverified", history[1]);
    }

    [Fact]
    public void Upgrade_RebootPending_VersionUnchanged_StaysRebootRequired()
    {
        var (inst, fake, job) = UpgradeSetup();
        fake.ChangeVersionOnUpgrade = false;
        fake.Codes.Enqueue(WingetCodes.RebootRequiredToFinish);
        var r = Assert.Single(inst.Run(AppOperation.Upgrade, new[] { job }, new AppRunOptions()));
        Assert.Equal(AppOutcome.DoneRebootRequired, r.Outcome);
        Assert.Contains("yeniden başlatmadan sonra", r.Message);
    }

    [Fact]
    public void Upgrade_DifferentThanExpected_IsDone_WithNote()
    {
        var (inst, fake, job) = UpgradeSetup(target: "3.0");
        fake.NewVersion = "2.5";
        var r = Assert.Single(inst.Run(AppOperation.Upgrade, new[] { job }, new AppRunOptions()));
        Assert.Equal(AppOutcome.Done, r.Outcome);
        Assert.Equal("Güncellendi (1.0 -> 2.5; beklenen 3.0)", r.Message);
    }

    [Theory]
    [InlineData("1.2", "1.2.0.0", true)]
    [InlineData("14.52.37029.0", "14.52.37029", true)]
    [InlineData("1.24.11911.0", "1.25.3131.0", false)]
    [InlineData("1.0", "1.0.1", false)]
    public void SameVersion_NormalizesTrailingZeros(string a, string b, bool same) =>
        Assert.Equal(same, AppInstaller.SameVersion(a, b));

    [Fact]
    public void StoreApp_UsesMsstoreSource_WithoutScope()
    {
        var args = WingetClient.BuildInstallArgs(new PackageRef("9NKSQGP7F2NH", "msstore"), new WingetClient.InstallArgs { Scope = "machine" });
        Assert.Contains("msstore", args);
        Assert.DoesNotContain("--scope", args);
    }

    [Fact]
    public void Uninstall_And_Cancel()
    {
        var (inst, fake) = Make();
        fake.Installed["Foo.A"] = new InstalledPackage("Foo.A", "1", "winget");
        fake.Installed["Foo.B"] = new InstalledPackage("Foo.B", "1", "winget");
        using var cts = new CancellationTokenSource();
        var res = inst.Run(AppOperation.Uninstall, new[] { AppJob.From(App("a", "Foo.A")), AppJob.From(App("b", "Foo.B")), AppJob.From(App("c", "Foo.C")) },
            new AppRunOptions { Cancellation = cts.Token, OnDone = _ => cts.Cancel() });
        Assert.Equal(AppOutcome.Done, res[0].Outcome);
        Assert.Equal(AppOutcome.Cancelled, res[1].Outcome);
        Assert.Equal(AppOutcome.Skipped, res[2].Outcome); // kurulu degildi
        Assert.False(fake.Installed.ContainsKey("Foo.A"));
    }

    [Fact]
    public void UpgradeTable_IsParsed_IncludingMisalignedRows()
    {
        var lines = new[]
        {
            "Name                                                         Id                           Version       Available     Source",
            "----------------------------------------------------------------------------------------------------------------------------",
            "Microsoft Visual C++ v14 Redistributable (x64) - 14.51.36247 Microsoft.VCRedist.2015+.x64 14.51.36247.0 14.52.37029.0 winget",
            "Windows Terminal                                             Microsoft.WindowsTerminal    1.24.11911.0  1.25.3131.0   winget",
            "日本語アプリ名前                                              Foo.Wide                     1.0           2.0           winget",
            "3 upgrades available.",
        };
        var u = WingetClient.ParseUpgradeTable(lines);
        Assert.Equal(3, u.Count);
        Assert.Equal("Microsoft.VCRedist.2015+.x64", u[0].Id);
        Assert.Equal("14.52.37029.0", u[0].Available);
        Assert.Equal("Microsoft.WindowsTerminal", u[1].Id);
        Assert.Equal("winget", u[1].Source);
        Assert.Equal("Foo.Wide", u[2].Id);
        Assert.Equal("2.0", u[2].Available);
    }

    [Theory]
    [InlineData("\r   - \r   \\ \rName  Id", "Name  Id")]
    [InlineData("  ██████████▒▒▒▒  10 MB / 20 MB", null)]
    [InlineData("   /", null)]
    [InlineData("\u001b[32mSuccessfully installed\u001b[0m", "Successfully installed")]
    public void ProgressNoise_IsCleaned(string raw, string? expected) =>
        Assert.Equal(expected, WingetProcessRunner.CleanLine(raw)?.Trim());

    [Fact]
    public void AppSet_RoundTrip_And_WingetExportImport()
    {
        var cat = new AppCatalog();
        cat.Apps.Add(App("chrome", "Google.Chrome"));
        var installed = new Dictionary<string, InstalledPackage>(StringComparer.OrdinalIgnoreCase)
        {
            ["Google.Chrome"] = new("Google.Chrome", "1", "winget"),
            ["Other.Tool"] = new("Other.Tool", "1", "winget"),
        };
        var set = AppSetStore.FromInstalled(cat, installed, includeOthers: true);
        var path = Path.Combine(Path.GetTempPath(), $"winopt-appset-{Guid.NewGuid():N}.json");
        try
        {
            AppSetStore.Save(set, path);
            var (jobs, unknown) = AppSetStore.ToJobs(AppSetStore.Load(path), cat);
            Assert.Empty(unknown);
            Assert.Equal(new[] { "chrome", "Other.Tool" }, jobs.Select(j => j.Key));
            Assert.NotNull(jobs[0].App);

            File.WriteAllText(path, """{"$schema":"x","Sources":[{"SourceDetails":{"Name":"winget"},"Packages":[{"PackageIdentifier":"Google.Chrome"}]}]}""");
            var (jobs2, _) = AppSetStore.ToJobs(AppSetStore.Load(path), cat);
            Assert.Equal("chrome", Assert.Single(jobs2).Key);
        }
        finally { File.Delete(path); }
    }

    [Theory]
    [InlineData(0, WingetResultKind.Success)]
    [InlineData(-1978335135, WingetResultKind.AlreadyInstalled)] // 0x8A150061
    [InlineData(-1978335189, WingetResultKind.NoUpdate)]         // 0x8A15002B
    [InlineData(1618, WingetResultKind.InstallerBusy)]
    [InlineData(3010, WingetResultKind.RebootRequired)]
    [InlineData(12345, WingetResultKind.Failed)]
    public void ExitCodes_AreMapped(int code, WingetResultKind kind) => Assert.Equal(kind, WingetCodes.Describe(code).Kind);
}

/// <summary>Gercek winget'e karsi SALT OKUNUR testler (kurulum yapmaz).</summary>
public sealed class WingetLiveReadOnlyTests
{
    [Fact]
    public void Version_Export_UpgradeList_Work()
    {
        var exe = WingetProcessRunner.Locate();
        if (exe is null) return; // winget olmayan makine
        var w = new WingetClient(new WingetProcessRunner(exe));
        Assert.StartsWith("v", w.Version());
        var installed = w.GetInstalled();
        Assert.NotEmpty(installed);
        var ups = w.GetUpgrades();
        Assert.All(ups, u => { Assert.DoesNotContain(' ', u.Id); Assert.NotEmpty(u.Available); });
    }
}
