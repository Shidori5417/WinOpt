using System.Text.Json.Nodes;
using Microsoft.Win32;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Handlers;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

/// <summary>Motorun uygula -> dogrula -> journal -> geri al dongusu. Sadece HKCU\Software\WinOptTest_* altinda calisir.</summary>
public sealed class EngineRoundTripTests : IDisposable
{
    private readonly string _root = $@"Software\WinOptTest_{Guid.NewGuid():N}";
    private readonly string _journalDir = Path.Combine(Path.GetTempPath(), "winopt-tests", Guid.NewGuid().ToString("N"));
    private readonly TweakEngine _engine;

    public EngineRoundTripTests()
    {
        using (var k = Registry.CurrentUser.CreateSubKey($@"{_root}\Mevcut"))
        {
            k.SetValue("Metin", "eski", RegistryValueKind.String);
            k.SetValue("Sayi", 7, RegistryValueKind.DWord);
            k.SetValue("Ikili", new byte[] { 1, 2, 3 }, RegistryValueKind.Binary);
        }
        _engine = new TweakEngine(HandlerRegistry.CreateDefault(), new SystemContext(), new JournalStore(_journalDir)) { SideEffects = false };
    }

    public void Dispose()
    {
        Registry.CurrentUser.DeleteSubKeyTree(_root, false);
        if (Directory.Exists(_journalDir)) Directory.Delete(_journalDir, true);
    }

    private JsonObject Reg(string sub, string name, string kind, JsonNode? value, string? removeKey = null)
    {
        var o = new JsonObject { ["type"] = "registry", ["path"] = $@"HKCU\{_root}\{sub}", ["name"] = name, ["kind"] = kind, ["value"] = value };
        if (removeKey is not null) o["removeKeyOnRevert"] = $@"HKCU\{_root}\{removeKey}";
        return o;
    }

    [Fact]
    public void RevertPreservesLaterChangesAndCanBeRetried()
    {
        var result = _engine.Apply([Tweaks()[0]], new());
        using var key = Registry.CurrentUser.OpenSubKey(_root + @"\Mevcut", true)!;
        key.SetValue("Metin", "başka");
        Assert.True(_engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal("başka", key.GetValue("Metin"));
        Assert.Equal(7, key.GetValue("Sayi"));
        key.SetValue("Metin", "yeni");
        Assert.False(_engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal("eski", key.GetValue("Metin"));
    }

    [Fact]
    public async Task SessionRestoresEvenWhenWaitFails()
    {
        await Assert.ThrowsAsync<IOException>(() => GameSession.Run(_engine, [Tweaks()[0]],
            () => throw new IOException("interrupted"), _ => { }));
        using var key = Registry.CurrentUser.OpenSubKey(_root + @"\Mevcut")!;
        Assert.Equal("eski", key.GetValue("Metin"));
        Assert.Empty(_engine.Journals.ListActive());
    }

    [Fact]
    public void RevertLeavesUnrelatedSiblingKeysAlone()
    {
        var op = _engine.Apply([Tweaks()[2]], new());
        using var sibling = Registry.CurrentUser.CreateSubKey(_root + @"\CLSID\{x}\Later");
        Assert.False(_engine.Revert(op.JournalPath!).HasFailures);
        using var check = Registry.CurrentUser.OpenSubKey(_root + @"\CLSID\{x}\Later");
        Assert.NotNull(check);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("SwapEffectUpgradeEnable=1;GpuPreference=1;Other=7;")]
    public void GamePreferencePreservesOtherOptionsAndReverts(string? prior)
    {
        var path = Environment.ProcessPath!;
        var handlers = HandlerRegistry.CreateDefault().Register(new GpuPreferenceHandler($@"HKCU\{_root}"));
        var engine = new TweakEngine(handlers, new SystemContext(), new JournalStore(_journalDir)) { SideEffects = false };
        using var key = Registry.CurrentUser.OpenSubKey(_root, true)!;
        if (prior != null) key.SetValue(path, prior);
        var choices = GpuPreferenceHandler.ForGame(path).ToArray();
        Assert.Equal(3, choices.Length);
        Assert.Equal(TweakState.Applied, engine.AuditOne(choices[prior == null ? 0 : 1]).State);
        var high = choices[2];
        Assert.False(engine.AuditOne(high).RequiresAdmin);
        Assert.Null(engine.Apply([high], new() { DryRun = true }).JournalPath);
        Assert.Equal(prior, key.GetValue(path));
        var result = engine.Apply([high], new());
        Assert.False(result.HasFailures);
        var expected = prior == null ? "GpuPreference=2;" : "SwapEffectUpgradeEnable=1;Other=7;GpuPreference=2;";
        Assert.Equal(expected, key.GetValue(path));
        key.SetValue(path, expected + "Later=1;");
        Assert.True(engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal(expected + "Later=1;", key.GetValue(path));
        key.SetValue(path, expected);
        Assert.False(engine.Revert(result.JournalPath!).HasFailures);
        Assert.Equal(prior, key.GetValue(path));
    }

    [Fact]
    public void PerformanceCountersUseBusyTimeAndRejectInvalidSamples()
    {
        Assert.Equal(75d, PerformanceSample.Usage(25, 100));
        Assert.Equal(0d, PerformanceSample.Usage(100, 100));
        Assert.Equal(100d, PerformanceSample.Usage(0, 100));
        Assert.Throws<InvalidOperationException>(() => PerformanceSample.Usage(0, 0));
        Assert.Throws<InvalidOperationException>(() => PerformanceSample.Usage(101, 100));
    }

    private List<TweakDef> Tweaks() => new()
    {
        new TweakDef { Id = "t.existing", Category = "Test", Title = "Var olan degerler degisir", Actions = new()
        {
            Reg("Mevcut", "Metin", "String", "yeni"),
            Reg("Mevcut", "Sayi", "DWord", 0),
            Reg("Mevcut", "Ikili", "Binary", "0A0B"),
        }},
        new TweakDef { Id = "t.newvalues", Category = "Test", Title = "Yeni degerler", Actions = new()
        {
            Reg("Mevcut", "BuyukDword", "DWord", 4294967295),
            Reg("Mevcut", "Q", "QWord", 1L << 40),
            Reg("Mevcut", "Coklu", "MultiString", new JsonArray("a", "b")),
            Reg("Mevcut", "NumLock", "String", "2147483650"),
        }},
        new TweakDef { Id = "t.newkey", Category = "Test", Title = "Yeni anahtar + varsayılan değer (klasik menu benzeri)", Actions = new()
        {
            Reg(@"CLSID\{x}\InprocServer32", "", "String", "", removeKey: @"CLSID\{x}"),
        }},
    };

    [Fact]
    public void Apply_Verify_Idempotent_Revert()
    {
        var tweaks = Tweaks();

        // Uygula
        var r = _engine.Apply(tweaks, new ApplyOptions { CreateRestorePoint = false, Label = "test" });
        Assert.All(r.Items, i => Assert.Equal(ApplyOutcome.Applied, i.Outcome));
        Assert.Equal(8, r.Items.Count);
        Assert.NotNull(r.JournalPath);

        using (var k = Registry.CurrentUser.OpenSubKey($@"{_root}\Mevcut")!)
        {
            Assert.Equal("yeni", k.GetValue("Metin"));
            Assert.Equal(0, k.GetValue("Sayi"));
            Assert.Equal(new byte[] { 0x0A, 0x0B }, (byte[])k.GetValue("Ikili")!);
            Assert.Equal(-1, k.GetValue("BuyukDword")); // 0xFFFFFFFF
            Assert.Equal(1L << 40, k.GetValue("Q"));
            Assert.Equal(new[] { "a", "b" }, (string[])k.GetValue("Coklu")!);
            Assert.Equal("2147483650", k.GetValue("NumLock"));
        }
        using (var k = Registry.CurrentUser.OpenSubKey($@"{_root}\CLSID\{{x}}\InprocServer32")!)
            Assert.Contains("", k.GetValueNames());

        Assert.All(_engine.Audit(tweaks), s => Assert.Equal(TweakState.Applied, s.State));

        // Ikinci kez: hicbir sey degismemeli, bos journal olusmamali
        var again = _engine.Apply(tweaks, new ApplyOptions { CreateRestorePoint = false, Label = "test" });
        Assert.All(again.Items, i => Assert.Equal(ApplyOutcome.AlreadyApplied, i.Outcome));
        Assert.Null(again.JournalPath);
        Assert.Single(Directory.GetFiles(_journalDir, "*.json"));

        // Geri al: sadece journal ile (katalog verilmez)
        var rv = _engine.Revert(r.JournalPath!);
        Assert.False(rv.HasFailures, string.Join("; ", rv.Items.Where(i => !i.Success).Select(i => i.Message)));

        using (var k = Registry.CurrentUser.OpenSubKey($@"{_root}\Mevcut")!)
        {
            Assert.Equal("eski", k.GetValue("Metin"));
            Assert.Equal(7, k.GetValue("Sayi"));
            Assert.Equal(RegistryValueKind.DWord, k.GetValueKind("Sayi"));
            Assert.Equal(new byte[] { 1, 2, 3 }, (byte[])k.GetValue("Ikili")!);
            Assert.Equal(new[] { "Ikili", "Metin", "Sayi" }, k.GetValueNames().OrderBy(n => n));
        }
        Assert.Null(Registry.CurrentUser.OpenSubKey($@"{_root}\CLSID\{{x}}"));
        Assert.True(File.Exists(r.JournalPath + ".reverted"));
        Assert.All(_engine.Audit(tweaks), s => Assert.NotEqual(TweakState.Applied, s.State));
    }

    [Fact]
    public void DryRun_ChangesNothing()
    {
        var r = _engine.Apply(Tweaks(), new ApplyOptions { DryRun = true });
        Assert.All(r.Items, i => Assert.Equal(ApplyOutcome.Planned, i.Outcome));
        using var k = Registry.CurrentUser.OpenSubKey($@"{_root}\Mevcut")!;
        Assert.Equal("eski", k.GetValue("Metin"));
        Assert.False(Directory.Exists(_journalDir) && Directory.GetFiles(_journalDir).Length > 0);
    }

    [Fact]
    public void PartialState_IsDetected()
    {
        using (var k = Registry.CurrentUser.OpenSubKey($@"{_root}\Mevcut", true)!) k.SetValue("Metin", "yeni");
        var s = _engine.AuditOne(Tweaks()[0]);
        Assert.True(s.State == TweakState.Partial,
            $"{s.State}: {s.Reason} {string.Join("; ", s.Actions.Select(a => $"{a.Instance.Label}={a.Error ?? a.Result?.State.ToString()}"))}");
    }
}

public sealed class CatalogTests
{
    private static string CatalogDir => Path.Combine(AppContext.BaseDirectory, "catalogs");

    [Fact]
    public void ShippedCatalogs_AreValid()
    {
        var r = CatalogLoader.LoadDirectory(CatalogDir, HandlerRegistry.CreateDefault());
        Assert.True(r.Ok, string.Join("\n", r.Errors));
        Assert.Equal(new[] { "ag", "gaming", "gizlilik", "guc", "kisisellestirme", "performans" }, r.Catalogs.Select(c => c.Id).OrderBy(x => x));
        Assert.True(r.AllTweaks.Count() > 50);
    }

    [Fact]
    public void InvalidCatalog_IsRejected()
    {
        var dir = Path.Combine(Path.GetTempPath(), "winopt-badcat", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            File.WriteAllText(Path.Combine(dir, "bad.json"), """
            { "id": "bad", "title": "Bad", "tweaks": [
              { "id": "a", "category": "x", "title": "A", "default": true, "exclusiveGroup": "g",
                "actions": [ { "type": "registry", "path": "HKCU\\Software\\X", "name": "v", "kind": "Dword", "value": 1 } ] },
              { "id": "a", "category": "x", "title": "Tekrar", "actions": [ { "type": "uydurma" } ] },
              { "id": "b", "category": "x", "title": "B", "default": true, "exclusiveGroup": "g", "risk": "yuksek",
                "actions": [ { "type": "service", "name": "X", "startup": "kapali" } ] },
              { "id": "c", "category": "x", "title": "C",
                "actions": [ { "type": "registry", "path": "HKCU\\Software\\X", "name": "v", "kind": "DWord", "value": "yazi" } ] }
            ] }
            """);
            var r = CatalogLoader.LoadDirectory(dir, HandlerRegistry.CreateDefault());
            Assert.False(r.Ok);
            Assert.Contains(r.Errors, e => e.Contains("geçersiz kind"));
            Assert.Contains(r.Errors, e => e.Contains("tekrar ediyor"));
            Assert.Contains(r.Errors, e => e.Contains("bilinmeyen tur 'uydurma'"));
            Assert.Contains(r.Errors, e => e.Contains("geçersiz startup"));
            Assert.Contains(r.Errors, e => e.Contains("geçersiz risk"));
            Assert.Contains(r.Errors, e => e.Contains("birden fazla varsayılan"));
            Assert.Contains(r.Errors, e => e.Contains("çevrilemiyor"));
        }
        finally { Directory.Delete(dir, true); }
    }

    [Fact]
    public void Placeholders_AreResolved()
    {
        var a = new JsonObject { ["type"] = "registry", ["path"] = @"HKLM\X\Tcpip_{adapter.guid}", ["list"] = new JsonArray("{adapter.name}") };
        var adapter = new AdapterInfo { Guid = "{ABC}", Name = "Ethernet", Description = "", IsUp = true, IsWireless = false, ClassKeyPath = "" };
        var r = Placeholders.Resolve(a, adapter);
        Assert.Equal(@"HKLM\X\Tcpip_{ABC}", J.Str(r, "path"));
        Assert.Equal("Ethernet", r["list"]![0]!.ToString());
        Assert.Equal("{adapter.guid}", J.Str(a, "path")!.Split('_')[1]); // orijinal degismez
    }
}

/// <summary>Gercek sistemde SALT OKUNUR denetim: hicbir sey degistirmez, sadece tum handler'larin okuyabildigini dogrular.</summary>
public sealed class LiveSystemReadOnlyTests
{
    [Fact]
    public void AuditAllShippedCatalogs_NoErrors()
    {
        var handlers = HandlerRegistry.CreateDefault();
        var load = CatalogLoader.LoadDirectory(Path.Combine(AppContext.BaseDirectory, "catalogs"), handlers);
        var engine = new TweakEngine(handlers, new SystemContext(), new JournalStore(Path.GetTempPath())) { SideEffects = false };
        var statuses = engine.Audit(load.AllTweaks);
        var errors = statuses.Where(s => s.State == TweakState.Error)
            .Select(s => $"{s.Tweak.Id}: {s.Reason ?? string.Join("; ", s.Actions.Where(a => a.Error is not null).Select(a => a.Error))}");
        Assert.Empty(errors);
    }
}
