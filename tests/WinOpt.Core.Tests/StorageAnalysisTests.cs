using WinOpt.Core.Storage;

namespace WinOpt.Core.Tests;

public sealed class StorageAnalysisTests : IDisposable
{
    private readonly string _root = Directory.CreateTempSubdirectory("WinOptMap-").FullName;
    private string Write(string relative, string contents)
    {
        var file = Path.GetFullPath(relative, _root);
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        File.WriteAllText(file, contents);
        return file;
    }

    [Fact]
    public void MapCountsChildrenOnceAndSeparatesFilesAtCurrentLevel()
    {
        Write("foo/bar/small", "12");
        Write("foo/file", "345");
        Write("foobar/file", "1234");
        Write("root.txt", "1");
        var result = DiskCleanup.Analyze(_root, 100, false);
        var map = result.Map(_root);
        Assert.Equal(3, map.Length);
        Assert.Equal(50, map[0].Percent);
        Assert.Equal(2, map[0].Count);
        Assert.Equal(1, map.Single(x => x.Direct).Bytes);
        Assert.Equal(5, result.Map(map[0].FullPath).Sum(x => x.Bytes));
        Assert.Equal(new long[] { 4, 3, 2, 1 }, result.Files.Select(x => x.Bytes));
    }

    [Fact]
    public void OnlyIdenticalContentIsGroupedAndNoFilesAreChanged()
    {
        var a = Write("a", "copy");
        var b = Write("test/b", "copy");
        Write("test/c", "diff");
        Write("d", "copy");
        Write("empty1", "");
        Write("empty2", "");
        var scan = DiskCleanup.Analyze(_root, 0, true);
        var group = Assert.Single(scan.Duplicates);
        Assert.Equal(3, group.Copies.Length);
        Assert.Equal(8, group.ExtraBytes);
        Assert.Contains(a, group.Paths);
        Assert.Contains(b, group.Paths);
        Assert.Equal(6, Directory.GetFiles(_root, "*", SearchOption.AllDirectories).Length);
        Assert.Empty(DiskCleanup.Analyze(_root, 5, true).Duplicates);
        Assert.Empty(DiskCleanup.Analyze(_root, 0, false).Duplicates);
    }

    [Fact]
    public void LockedFilesRemainInMapButAreNotCompared()
    {
        var a = Write("locked", "abc");
        Write("b", "abc");
        using var locked = File.Open(a, FileMode.Open, FileAccess.ReadWrite, FileShare.None);
        var scan = DiskCleanup.Analyze(_root, 0, true);
        Assert.Equal(1, scan.HashSkipped);
        Assert.Empty(scan.Duplicates);
        Assert.Equal(2, scan.Files.Length);
    }

    [Fact]
    public void CancellationAndMissingPathsAreHandled()
    {
        Assert.Throws<OperationCanceledException>(() => DiskCleanup.Analyze(_root, 0, true, new CancellationToken(true)));
        Assert.Throws<ArgumentException>(() => DiskCleanup.Analyze(Path.Combine(_root, "missing"), 0, true));
        Assert.Empty(DiskCleanup.Analyze(_root, 0, true).Map(_root));
    }

    public void Dispose() => Directory.Delete(_root, true);
}
