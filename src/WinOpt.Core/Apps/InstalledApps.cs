using Microsoft.Win32;
using WinOpt.Core.Storage;

namespace WinOpt.Core.Apps;

public sealed record InstalledApp(string Name, string Publisher, string Version, string Kind, string Scope,
    string Key, long Bytes, bool Removable, AppxEntry? Store = null)
{
    public string Details => $"{Kind} • {Publisher} • {Version} • {(Scope == "user" ? "Bu hesap" : "Tüm kullanıcılar")}";
    public string SizeLabel => Bytes > 0 ? DiskCleanup.Size(Bytes) : "Boyut bilinmiyor";
    public override string ToString() => $"{Name} • {Details}";
}

public sealed class InstalledApps
{
    private readonly IAppxSource _source;
    private readonly Func<IEnumerable<InstalledApp>> _desktop;
    private readonly WingetClient? _client;
    public InstalledApps(WingetClient? client) : this(client, new WindowsAppxSource(), Desktop) { }
    internal InstalledApps(WingetClient? client, IAppxSource source, Func<IEnumerable<InstalledApp>> desktop)
        => (_client, _source, _desktop) = (client, source, desktop);

    private static IEnumerable<InstalledApp> Desktop()
    {
        foreach (var (hive, scope) in new[] { (RegistryHive.LocalMachine, "machine"), (RegistryHive.CurrentUser, "user") })
        foreach (var view in new[] { RegistryView.Registry64, RegistryView.Registry32 })
        {
            using var baseKey = RegistryKey.OpenBaseKey(hive, view);
            using var root = baseKey.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Uninstall");
            if (root == null) continue;
            foreach (var id in root.GetSubKeyNames())
            {
                using var k = root.OpenSubKey(id);
                if (k == null || k.GetValue("DisplayName") is not string name || string.IsNullOrWhiteSpace(name) ||
                    k.GetValue("SystemComponent") is 1 || k.GetValue("ParentKeyName") != null ||
                    k.GetValue("ReleaseType") is "Update" or "Security Update" or "Hotfix") continue;
                var size = k.GetValue("EstimatedSize") is int kb && kb > 0 ? kb * 1024L : 0;
                var msi = k.GetValue("WindowsInstaller") is 1;
                var allowed = k.GetValue("NoRemove") is not 1 && (msi || k.GetValue("UninstallString") is string { Length: > 0 })
                    && !id.StartsWith('-') && !id.Any(char.IsControl);
                yield return new(name, k.GetValue("Publisher") as string ?? "Bilinmiyor",
                    k.GetValue("DisplayVersion") as string ?? "—", msi ? "MSI" : "Win32", scope, id, size, allowed);
            }
        }
    }

    internal static InstalledApp StoreItem(AppxEntry p)
    {
        var name = p.Family.Split('_')[0];
        var protectedPackage = name is "Microsoft.DesktopAppInstaller" or "Microsoft.WindowsStore" or
            "Microsoft.StorePurchaseApp" or "Microsoft.SecHealthUI" || name.StartsWith("Microsoft.WindowsAppRuntime", StringComparison.OrdinalIgnoreCase);
        return new(name, "AppX", p.Version, "Store", "user", p.Family, 0, p.Removable && !protectedPackage, p);
    }

    public async Task<InstalledApp[]> ReadAsync()
    {
        var rows = _desktop().Distinct().ToList();
        rows.AddRange((await _source.ScanAsync().ConfigureAwait(false)).Select(StoreItem));
        return rows.OrderBy(r => r.Name).ToArray();
    }

    public async Task RemoveAsync(InstalledApp app)
    {
        bool Same(InstalledApp row) => row.Key.Equals(app.Key, StringComparison.OrdinalIgnoreCase) &&
            row.Scope == app.Scope && (row.Store == null) == (app.Store == null);
        if (!app.Removable || (await ReadAsync().ConfigureAwait(false)).Where(Same).SingleOrDefault() != app)
            throw new InvalidOperationException("Uygulama değişti veya korumalı. Yeniden tarayın.");
        if (app.Store != null) await _source.RemoveAsync(app.Store).ConfigureAwait(false);
        else
        {
            if (_client == null) throw new InvalidOperationException("WinGet bulunamadı. Windows ayarlarını kullanın.");
            var run = _client.Execute(["uninstall", "--product-code", app.Key, "--exact", "--scope", app.Scope,
                "--interactive", "--disable-interactivity"], null, CancellationToken.None);
            if (run.ExitCode != 0)
                throw new InvalidOperationException($"WinGet işlemi tamamlanamadı ({run.ExitCode}). Windows ayarlarını kullanabilirsiniz.\n" +
                    string.Join("\n", run.Lines.TakeLast(3)));
        }
        if ((await ReadAsync().ConfigureAwait(false)).Any(Same))
            throw new InvalidOperationException("Kaldırma doğrulanamadı. Uygulama hâlâ listede.");
    }
}
