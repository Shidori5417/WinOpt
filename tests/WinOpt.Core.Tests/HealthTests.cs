using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class HealthTests
{
    [Theory]
    [InlineData(MaintenanceTask.CheckImage, "dism.exe", "/CheckHealth", false)]
    [InlineData(MaintenanceTask.ScanImage, "dism.exe", "/ScanHealth", false)]
    [InlineData(MaintenanceTask.VerifyFiles, "sfc.exe", "/verifyonly", false)]
    [InlineData(MaintenanceTask.RepairImage, "dism.exe", "/RestoreHealth", true)]
    [InlineData(MaintenanceTask.RepairFiles, "sfc.exe", "/scannow", true)]
    public void MaintenanceRequiresKnownCommands(MaintenanceTask task, string exe, string suffix, bool repairs)
    {
        var command = SystemHealth.Command(task);
        Assert.Equal(exe, command.Executable);
        Assert.EndsWith(suffix, command.Arguments);
        Assert.Equal(repairs, command.Repairs);
        Assert.Throws<ArgumentOutOfRangeException>(() => SystemHealth.Command((MaintenanceTask)99));
    }
}
