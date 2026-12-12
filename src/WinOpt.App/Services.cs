using System.Diagnostics;
using WinOpt.Core.Platform;
using WinOpt.Core.Apps;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;

namespace WinOpt.App;

/// <summary>Uygulama genelinde paylasilan motor nesneleri. Kataloglar acilista bir kez yuklenir.</summary>
public static class Services
{
    public static readonly string CatalogDir = Path.Combine(AppContext.BaseDirectory, "catalogs");

    public static HandlerRegistry Handlers { get; } = HandlerRegistry.CreateDefault();
    public static SystemContext Context { get; } = new();
    public static TweakEngine Engine { get; } = new(Handlers, Context, new JournalStore(null));

    // Load and validate each catalog once while the first window is being built.
    // An early navigation still sees a complete catalog, never a partially filled list.
    private static readonly Lazy<CatalogLoadResult> TweakCatalog = new(() =>
    {
        try { return CatalogLoader.LoadDirectory(CatalogDir, Handlers); }
        catch (Exception ex) { return new CatalogLoadResult { Errors = { ex.Message } }; }
    });
    private static readonly Lazy<AppCatalog> ApplicationCatalog = new(() =>
    {
        try { return AppCatalogLoader.LoadDirectory(Path.Combine(CatalogDir, "apps")); }
        catch (Exception ex) { return new AppCatalog { Errors = { ex.Message } }; }
    });
    public static CatalogLoadResult Tweaks => TweakCatalog.Value;
    public static AppCatalog Apps => ApplicationCatalog.Value;
    public static Task CatalogsReady { get; } = Task.Run(() => { _ = Tweaks; _ = Apps; });

    private static readonly Lazy<WingetClient?> _winget = new(() =>
        WingetProcessRunner.Locate() is { } exe ? new WingetClient(new WingetProcessRunner(exe)) : null);
    public static WingetClient? Winget => _winget.Value;

    /// <summary>Ayni anda tek bir sistem degistiren islem (uygulama/kurulum/geri alma).</summary>
    public static SemaphoreSlim Busy { get; } = new(1, 1);

    /// <summary>Kurulu paket listesinin onbellegi (winget export ~5 sn surer).</summary>
    private static readonly SharedQuery<Dictionary<string, InstalledPackage>> Installed =
        new(() => Winget!.GetInstalled(), TimeSpan.FromMinutes(2));
    public static readonly SharedQuery<List<UpgradeInfo>> Upgrades =
        new(() => Winget!.GetUpgrades(), TimeSpan.FromMinutes(2));
    public static readonly SharedQuery<string?> WingetVersion =
        new(() => Winget!.Version(), TimeSpan.FromHours(1));

    public static void ClearPackages()
    {
        Installed.Clear();
        Upgrades.Clear();
    }

    public static Task<Dictionary<string, InstalledPackage>> GetInstalledAsync(bool refresh = false)
    {
        if (Winget == null) throw new InvalidOperationException("WinGet bulunamadı.");
        if (refresh) ClearPackages();
        return Installed.Get();
    }

    public static CatalogFile? Catalog(string id) =>
        Tweaks.Catalogs.FirstOrDefault(c => c.Id.Equals(id, StringComparison.OrdinalIgnoreCase));

    /// <summary>Uygulamayi yonetici olarak yeniden baslatir. Kullanici UAC'yi reddederse false.</summary>
    public static bool RestartElevated()
    {
        try
        {
            var exe = Environment.ProcessPath ?? Path.Combine(AppContext.BaseDirectory, "WinOpt.exe");
            Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true, Verb = "runas" });
            return true;
        }
        catch (System.ComponentModel.Win32Exception) { return false; } // UAC reddedildi
    }

    private static readonly string LogFile = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "gui.log");

    public static void Log(string message)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(LogFile)!);
            File.AppendAllText(LogFile, $"{DateTime.Now:yyyy-MM-dd HH:mm:ss} {message}{Environment.NewLine}");
        }
        catch { /* gunluk yazilamazsa yoksay */ }
    }
}
