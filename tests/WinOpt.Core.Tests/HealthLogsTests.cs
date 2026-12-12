using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class HealthLogsTests
{
    [Fact]
    public void ApplicationFilterPairsIdsWithTheirProviders()
    {
        var query = HealthLogs.Query(true, 30);
        Assert.Contains("EventID=1000 and Provider[@Name='Application Error']", query);
        Assert.Contains("EventID=1002 and Provider[@Name='Application Hang']", query);
        Assert.Contains("2592000000", query);
        var system = HealthLogs.Query(false, 1);
        Assert.Contains("Level=1 or Level=2", system);
        Assert.DoesNotContain("EventID", system);
        Assert.Contains("86400000", system);
    }

    [Theory]
    [InlineData(@"C:\Users\someone\AppData\My App.EXE", "My App.EXE")]
    [InlineData("D:/Games/test.exe", "test.exe")]
    [InlineData("İşlem.exe", "İşlem.exe")]
    [InlineData(null, "Bilinmeyen uygulama")]
    [InlineData("test.exe --args", "Bilinmeyen uygulama")]
    [InlineData("secret\napp.exe", "Bilinmeyen uygulama")]
    [InlineData("foo\u202Eapp.exe", "Bilinmeyen uygulama")]
    [InlineData("error message", "Bilinmeyen uygulama")]
    public void OnlyApplicationFileNamesAreReturned(string? value, string expected) =>
        Assert.Equal(expected, HealthLogs.ApplicationName(value));

    [Fact]
    public void ValidationAndCancellationPrecedeLogAccess()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => HealthLogs.Read(false, 0, default));
        Assert.Throws<ArgumentOutOfRangeException>(() => HealthLogs.Read(true, 366, default));
        Assert.Throws<OperationCanceledException>(() => HealthLogs.Read(true, 7, new CancellationToken(true)));
    }
}
