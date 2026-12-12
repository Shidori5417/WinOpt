using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class HealthHistoryTests
{
    private static readonly DateTimeOffset Now = DateTimeOffset.UtcNow;
    private readonly HealthEvent[] _events =
    [
        new(Now.AddHours(-2), "Application Error", 1000, false, "Editor.exe"),
        new(Now, "Application Error", 1000, false, "editor.EXE"),
        new(Now.AddHours(-1), "Application Hang", 1002, false, "Editor.exe"),
        new(Now, "Disk", 1000, false, null),
        new(Now, "Kernel-Power", 41, true, null)
    ];

    [Fact]
    public void ApplicationAndSystemIdsDoNotMix()
    {
        Assert.Equal(2, HealthHistory.Filter(_events, HealthFilter.Crash, " 1000 ").Length);
        Assert.Single(HealthHistory.Filter(_events, HealthFilter.System, "1000"));
        Assert.Single(HealthHistory.Filter(_events, HealthFilter.Hang, "editor"));
        Assert.Single(HealthHistory.Filter(_events, HealthFilter.Critical, "power"));
        Assert.Empty(HealthHistory.Filter(_events, HealthFilter.All, "10"));
    }

    [Fact]
    public void GroupsOnlyMatchingIncidentsAndKeepsLatestFirst()
    {
        var matches = HealthHistory.Filter(_events, HealthFilter.All, ".exe");
        Assert.Equal(Now, matches[0].Time);
        Assert.Contains("× 2", Assert.Single(HealthHistory.Recurring(matches)));
        Assert.Contains("Donma", HealthHistory.Describe(matches[1]));
        Assert.Contains("Kritik", HealthHistory.Describe(_events[^1]));
    }
}
