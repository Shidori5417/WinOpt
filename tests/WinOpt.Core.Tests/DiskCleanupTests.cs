using WinOpt.Core.Storage;

namespace WinOpt.Core.Tests;

public sealed class DiskCleanupTests : IDisposable
{
    private readonly string _root = Directory.CreateTempSubdirectory("WinOptStorage-").FullName;
    private DiskCleanup Cleanup => new(_root);

    private string Create(string relative, int age = 21)
    {
        var path = Path.GetFullPath(relative, _root);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllBytes(path, [1, 2, 3]);
        File.SetCreationTimeUtc(path, DateTime.UtcNow.AddDays(-age));
        File.SetLastWriteTimeUtc(path, DateTime.UtcNow.AddDays(-age));
        return path;
    }

    [Fact]
    public void ScanOnlyIncludesOldFilesInSupportedLocations()
    {
        var temp = Create("Temp/nested/örnek.tmp");
        var dump = Create("CrashDumps/test.DMP");
        var cache = Create("D3DSCache/cache.bin", 10);
        Create("CrashDumps/report.txt");
        Create("Downloads/important.zip");
        Create("Temp/recent.tmp", 1);
        File.SetCreationTimeUtc(Create("Temp/new.tmp"), DateTime.UtcNow);
        File.SetLastWriteTimeUtc(Create("Temp/changed.tmp"), DateTime.UtcNow);
        Assert.Equal(2, Cleanup.Scan().Files.Length);
        Assert.Empty(Cleanup.Scan(30).Files);
        Assert.Equal(new[] { temp, dump, cache }.Order(), Cleanup.Scan(7).Files.Select(x => x.Path).Order());
        Assert.True(File.Exists(temp));
    }

    [Fact]
    public void DeletesOnlySelectedFileAndSkipsLockedChangedOrMissing()
    {
        var target = Create("Temp/sil.tmp");
        var locked = Create("Temp/locked");
        var changed = Create("Temp/changed");
        var missing = Create("Temp/missing");
        var keep = Create("Temp/keep");
        var scan = Cleanup.Scan();
        Assert.Equal(5, scan.Files.Length);
        using var stream = File.Open(locked, FileMode.Open, FileAccess.ReadWrite, FileShare.None);
        File.AppendAllText(changed, "new");
        File.Delete(missing);
        var selected = scan.Files.Where(f => f.Path != keep).ToArray();
        Assert.Equal(new CleanupResult(1, 3, 3), Cleanup.DeleteSelected(selected.Concat(selected), 14));
        Assert.False(File.Exists(target));
        Assert.True(File.Exists(keep));
        Assert.True(File.Exists(locked));
        Assert.True(File.Exists(changed));
    }

    [Fact]
    public void SkipsReplacedFileEvenWithSameSizeAndDates()
    {
        var path = Create("Temp/example");
        var scan = Cleanup.Scan();
        File.Move(path, path + ".old");
        File.Copy(path + ".old", path);
        File.SetCreationTimeUtc(path, File.GetCreationTimeUtc(path + ".old"));
        Assert.Equal(1, Cleanup.DeleteSelected(scan.Files, 14).Skipped);
        Assert.True(File.Exists(path));
    }

    [Fact]
    public void ScopeAndMinimumAgeAreEnforcedAtDeletion()
    {
        var path = Create("Temp/sample", 9);
        var files = Cleanup.Scan(7).Files;
        Assert.Equal(1, new DiskCleanup(Path.Combine(_root, "other")).DeleteSelected(files, 7).Skipped);
        Assert.Equal(1, Cleanup.DeleteSelected(files, 14).Skipped);
        Assert.Throws<ArgumentOutOfRangeException>(() => Cleanup.DeleteSelected(files, 0));
        Assert.True(File.Exists(path));
    }

    [Fact]
    public void ReadOnlyAndCancelledScansDoNotDelete()
    {
        var path = Create("Temp/keep");
        File.SetAttributes(path, FileAttributes.ReadOnly);
        try
        {
            Assert.Empty(Cleanup.Scan().Files);
            Assert.Throws<OperationCanceledException>(() => Cleanup.Scan(14, new CancellationToken(true)));
        }
        finally { File.SetAttributes(path, FileAttributes.Normal); }
    }

    [Theory]
    [InlineData("Google/Chrome/User Data/Default", "Cache/Cache_Data/abcdef0123456789_0")]
    [InlineData("Microsoft/Edge/User Data/Profile 2", "Cache/Cache_Data/abcdef0123456789_1")]
    [InlineData("BraveSoftware/Brave-Browser/User Data/Default", "Cache/Cache_Data/abcdef0123456789_s")]
    [InlineData("zen/Profiles/örnek", "cache2/entries/0123456789012345678901234567890123456789")]
    [InlineData("Mozilla/Firefox/Profiles/sample", "cache2/entries/0123456789012345678901234567890123456789")]
    public void BrowserScanIsOptInAndLimitedToCacheEntries(string profile, string entry)
    {
        var cache = Create(profile + "/" + entry);
        Create(profile + "/Network/Cookies");
        Create(profile + "/sessionstore.jsonlz4");
        Create(profile + "/Cache/Cache_Data/index");
        Create(profile + "/cache2/entries/other");
        Create(profile + "/storage/" + entry);
        Assert.Empty(Cleanup.Scan().Files);
        Assert.Equal(cache, Assert.Single(Cleanup.Scan(includeBrowsers: true).Files).Path);
    }

    [Fact]
    public void HistoryStoresOnlySummariesAndIgnoresBrokenRecords()
    {
        var history = new CleanupHistory(_root);
        Create("Temp/private-filename.txt");
        var scan = Cleanup.Scan();
        Assert.Empty(history.Read());
        Cleanup.DeleteSelected(scan.Files, 14);
        var dir = Path.Combine(_root, "WinOpt", "CleanupHistory");
        Assert.DoesNotContain("private-filename", File.ReadAllText(Directory.GetFiles(dir).Single()));
        File.WriteAllText(Path.Combine(dir, "bad.json"), "{");
        var record = Assert.Single(history.Read());
        Assert.Equal(3, record.Bytes);
        Assert.Equal(1, record.Deleted);
        Assert.Equal("Geçici dosyalar", Assert.Single(record.Groups));
    }

    public void Dispose() => Directory.Delete(_root, true);
}
