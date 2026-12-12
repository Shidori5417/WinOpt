using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class HealthAdviceTests
{
    private static HealthEvent Event(string source, int id, string? app = null) =>
        new(DateTimeOffset.UtcNow, source, id, false, app);

    private static HealthLog Log(params HealthEvent[] events) => new(events, false, null);

    [Fact]
    public void RejectsUnrelatedProvidersAndSingleAppEvents()
    {
        var system = Log(Event("other", 41), Event("disk", 55), Event("Ntfs", 7));
        var apps = Log(Event("Application Error", 1000, "a.exe"), Event("Application Hang", 1000, "a.exe"),
            Event("Application Error", 1000, "Bilinmeyen uygulama"), Event("Application Error", 1000, "Bilinmeyen uygulama"));
        Assert.Empty(HealthAdvice.Suggest(system, apps));
        Assert.Empty(HealthAdvice.Suggest(new([], false, "Erişim yok"), Log()));
    }

    [Fact]
    public void MergesCaseInsensitiveAppNamesAndRanksByFrequency()
    {
        var crash = Event("Application Error", 1000, "b.exe");
        var hang = Event("Application Hang", 1002, "a.exe");
        var tips = HealthAdvice.Suggest(Log(), Log(hang, crash, hang, crash, crash with { App = "B.EXE" }));
        Assert.Equal(2, tips.Length);
        Assert.StartsWith("b.exe • 3", tips[0]);
        Assert.StartsWith("a.exe • 2", tips[1]);
    }

    [Fact]
    public void PrioritizesStorageAndHardwareAndLimitsSuggestions()
    {
        var system = Log(Event("Microsoft-Windows-Kernel-Power", 41), Event("Service Control Manager", 7026),
            Event("Microsoft-Windows-WHEA-Logger", 18), Event("DISK", 7), Event("Microsoft-Windows-Ntfs", 55));
        var apps = Log(Event("Application Error", 1000, "a.exe"), Event("Application Hang", 1002, "a.exe"),
            Event("Application Error", 1000, "b.exe"), Event("Application Error", 1000, "b.exe"));
        var tips = HealthAdvice.Suggest(system, apps);
        Assert.Equal(5, tips.Length);
        Assert.StartsWith("2 kayıt • Depolama", tips[0]);
        Assert.Contains("WHEA", tips[1]);
        Assert.Contains("kapanma", tips[2]);
        Assert.Contains("sürücü", tips[3]);
        Assert.StartsWith("a.exe", tips[4]);
    }
}
