using System.Diagnostics;
using System.Text.RegularExpressions;

namespace WinOpt.Core.Storage;

public sealed partial class DiskCleanup
{
    private sealed record Browser(string Name, string Process, string Profiles, bool Chromium);
    private static readonly Browser[] Browsers =
    [
        new("Chrome", "chrome", @"Google\Chrome\User Data", true),
        new("Edge", "msedge", @"Microsoft\Edge\User Data", true),
        new("Brave", "brave", @"BraveSoftware\Brave-Browser\User Data", true),
        new("Firefox", "firefox", @"Mozilla\Firefox\Profiles", false),
        new("Zen", "zen", @"zen\Profiles", false)
    ];

    private Browser? CacheOwner(string path)
    {
        var parts = Path.GetRelativePath(_local, path).Split(Path.DirectorySeparatorChar);
        foreach (var b in Browsers)
        {
            var prefix = b.Profiles.Split('\\');
            if (parts.Length != prefix.Length + 4 ||
                !parts.Take(prefix.Length).SequenceEqual(prefix, StringComparer.OrdinalIgnoreCase)) continue;
            if (b.Chromium)
            {
                if (Regex.IsMatch(parts[^4], @"^(Default|Profile [0-9]+)$") &&
                    parts[^3] == "Cache" && parts[^2] == "Cache_Data" &&
                    Regex.IsMatch(parts[^1], @"^[a-fA-F0-9]{16}_[01s]$")) return b;
            }
            else if (parts[^3] == "cache2" && parts[^2] == "entries" &&
                     Regex.IsMatch(parts[^1], @"^[a-fA-F0-9]{40}$")) return b;
        }
        return null;
    }

    private static bool Running(Browser browser)
    {
        var processes = Process.GetProcessesByName(browser.Process);
        foreach (var p in processes) p.Dispose();
        return processes.Length > 0;
    }

    private int ScanCaches(List<CleanupFile> files, DateTime cutoff, CancellationToken token)
    {
        int skipped = 0;
        foreach (var b in Browsers)
        {
            token.ThrowIfCancellationRequested();
            try
            {
                var root = new DirectoryInfo(Path.Combine(_local, b.Profiles));
                if (!root.Exists || (root.Attributes & Excluded) != 0) continue;
                foreach (var profile in root.EnumerateDirectories())
                {
                    if ((profile.Attributes & Excluded) != 0) continue;
                    var parent = new DirectoryInfo(Path.Combine(profile.FullName, b.Chromium ? "Cache" : "cache2"));
                    if (!parent.Exists || (parent.Attributes & Excluded) != 0) continue;
                    var cache = new DirectoryInfo(Path.Combine(parent.FullName, b.Chromium ? "Cache_Data" : "entries"));
                    if (!cache.Exists || (cache.Attributes & Excluded) != 0) continue;
                    foreach (var f in cache.EnumerateFiles())
                    {
                        token.ThrowIfCancellationRequested();
                        if ((f.Attributes & Excluded) != 0 || f.CreationTimeUtc >= cutoff || f.LastWriteTimeUtc >= cutoff ||
                            CacheOwner(f.FullName) != b) continue;
                        using var handle = Open(f.FullName, false);
                        var item = Inspect(handle, f.FullName, b.Name + " önbelleği", cutoff);
                        if (item != null) files.Add(item);
                        else skipped++;
                    }
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { skipped++; }
        }
        return skipped;
    }
}
