using WinOpt.Core.Storage;

namespace WinOpt.Core.Tests;

public class StorageMapTests
{
    [Theory]
    [InlineData(900, 300)]
    [InlineData(230, 450)]
    public void AreasMatchBytesWithoutOverlap(double w, double h)
    {
        var folders = Enumerable.Range(1, 30).Reverse().Select(n => new FolderShare($"f{n}", n, 1, 0, false)).ToArray();
        var tiles = StorageMap.Layout(folders, w, h);
        Assert.Equal(12, tiles.Length);
        Assert.Equal(190, Assert.Single(tiles, t => t.Folder == null).Bytes);
        Assert.Equal(465, tiles.Sum(t => t.Bytes));
        foreach (var a in tiles)
        {
            Assert.Equal(a.Bytes / 465d, a.Width * a.Height / (w * h), 9);
            Assert.InRange(a.X + a.Width, 0, w + 1e-8);
            Assert.InRange(a.Y + a.Height, 0, h + 1e-8);
            foreach (var b in tiles.Where(t => t != a))
                Assert.True(a.X + a.Width <= b.X + 1e-8 || b.X + b.Width <= a.X + 1e-8 ||
                            a.Y + a.Height <= b.Y + 1e-8 || b.Y + b.Height <= a.Y + 1e-8);
        }
    }

    [Fact]
    public void EmptyFilesAndCollapsedCanvasDoNotCreateTiles()
    {
        Assert.Empty(StorageMap.Layout([new("empty", 0, 5, 0, true)], 100, 100));
        var direct = new FolderShare("direct", 10, 2, 100, true);
        Assert.Empty(StorageMap.Layout([direct], 0, 100));
        Assert.Same(direct, Assert.Single(StorageMap.Layout([direct], 100, 100)).Folder);
    }
}
