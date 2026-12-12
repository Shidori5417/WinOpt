using System.Diagnostics;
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
    public static CatalogLoadResult Tweaks { get; } = CatalogLoader.LoadDirectory(CatalogDir, Handlers);
    public static TweakEngine Engine { get; } = new(Handlers, Context, new JournalStore(null));
    public static AppCatalog Apps { get; } = AppCatalogLoader.LoadDirectory(Path.Combine(CatalogDir, "apps"));

    private static readonly Lazy<WingetClient?> _winget = new(() =>
        WingetProcessRunner.Locate() is { } exe ? new WingetClient(new WingetProcessRunner(exe)) : null);
    public static WingetClient? Winget => _winget.Value;

    /// <summary>Ayni anda tek bir sistem degistiren islem (uygulama/kurulum/geri alma).</summary>
    public static SemaphoreSlim Busy { get; } = new(1, 1);

    /// <summary>Kurulu paket listesinin onbellegi (winget export ~5 sn surer).</summary>
    public static Dictionary<string, InstalledPackage>? InstalledCache { get; set; }

    public static async Task<Dictionary<string, InstalledPackage>> GetInstalledAsync(bool refresh = false)
    {
        if (!refresh && InstalledCache is not null) return InstalledCache;
        var w = Winget ?? throw new InvalidOperationException("winget bulunamadı. Microsoft Store'dan 'Uygulama Yükleyicisi'ni kurun.");
        InstalledCache = await Task.Run(() => w.GetInstalled());
        return InstalledCache;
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
