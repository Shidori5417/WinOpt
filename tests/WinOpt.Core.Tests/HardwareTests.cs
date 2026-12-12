using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class HardwareTests
{
    [Fact]
    public void MissingFieldsAndSize()
    {
        Assert.Equal("Bilinmiyor", Hardware.Value("  "));
        Assert.Equal("Bilinmiyor", Hardware.Capacity(null));
        Assert.EndsWith("GiB", Hardware.Capacity(16L << 30));
    }

    [Fact]
    public void FailureDoesNotPreventOtherQueries()
    {
        var items = Hardware.Read(sql =>
        {
            Assert.DoesNotContain("SerialNumber", sql);
            Assert.DoesNotContain("SELECT *", sql);
            if (sql.Contains("Processor")) throw new UnauthorizedAccessException();
            return [];
        });
        Assert.Equal(7, items.Length);
        Assert.Equal("Okunamadı", items.Single(x => x.Category == "İşlemci").Model);
        Assert.Equal("Algılanmadı", items.Last().Model);
    }
}
