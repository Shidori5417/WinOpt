using Microsoft.Win32;
using System.Diagnostics;
using System.Text;
using WinOpt.Core.Storage;

namespace WinOpt.Core.Platform;

public enum MaintenanceTask { CheckImage, ScanImage, VerifyFiles, RepairImage, RepairFiles }

public sealed record MaintenanceCommand(string Title, string Executable, string Arguments, bool Repairs)
{
    public override string ToString() => Title;
}

public static class SystemHealth
{
    public static MaintenanceCommand Command(MaintenanceTask task) => task switch
    {
        MaintenanceTask.CheckImage => new("Bileşen deposu • Bilinen bozulmayı kontrol et", "dism.exe", "/Online /Cleanup-Image /CheckHealth", false),
        MaintenanceTask.ScanImage => new("Bileşen deposu • Ayrıntılı tara", "dism.exe", "/Online /Cleanup-Image /ScanHealth", false),
        MaintenanceTask.VerifyFiles => new("Sistem dosyaları • Doğrula", "sfc.exe", "/verifyonly", false),
        MaintenanceTask.RepairImage => new("Bileşen deposu • Onar", "dism.exe", "/Online /Cleanup-Image /RestoreHealth", true),
        MaintenanceTask.RepairFiles => new("Sistem dosyaları • Tara ve onar", "sfc.exe", "/scannow", true),
        _ => throw new ArgumentOutOfRangeException(nameof(task))
    };

    public static string[] Read()
    {
        var uptime = TimeSpan.FromMilliseconds(Environment.TickCount64);
        var lines = new List<string> { $"Çalışma süresi   {uptime.Days} gün {uptime.Hours} saat {uptime.Minutes} dakika" };
        foreach (var drive in DiskCleanup.Volumes())
            lines.Add($"{drive.Summary}" + (drive.Percent >= 90 ? " • Alan azaldı" : ""));
        try
        {
            using var cbs = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending");
            using var update = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired");
            lines.Add("Windows bakım ve güncelleme durumu   " + (cbs != null || update != null ? "Yeniden başlatma bekleniyor" : "Bekleyen işaret yok"));
        }
        catch (UnauthorizedAccessException) { lines.Add("Yeniden başlatma durumu okunamadı."); }
        try
        {
            var since = System.Management.ManagementDateTimeConverter.ToDmtfDateTime(DateTime.Now.AddHours(-24));
            var errors = Wmi.Query(@"root\cimv2", $"SELECT SourceName,EventCode FROM Win32_NTLogEvent WHERE LogFile='System' AND EventType=1 AND TimeGenerated >= '{since}'");
            try
            {
                lines.Add($"Son 24 saatte sistem günlüğündeki hata sayısı   {errors.Count}");
                lines.AddRange(errors.GroupBy(e => $"{e["SourceName"]} • {e["EventCode"]}")
                    .OrderByDescending(g => g.Count()).Take(5).Select(g => $"    {g.Key}   ({g.Count()} kez)"));
            }
            finally { foreach (var error in errors) error.Dispose(); }
        }
        catch (Exception ex) { lines.Add("Sistem günlüğü okunamadı. " + ex.Message); }
        return lines.ToArray();
    }

    public static async Task<(int Code, string Output)> RunAsync(MaintenanceTask task)
    {
        var command = Command(task);
        var info = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, command.Executable), command.Arguments)
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true
        };
        if (command.Executable == "sfc.exe") info.StandardOutputEncoding = Encoding.Unicode;
        using var process = Process.Start(info) ?? throw new InvalidOperationException("Bakım aracı açılamadı.");
        var output = process.StandardOutput.ReadToEndAsync();
        var error = process.StandardError.ReadToEndAsync();
        await process.WaitForExitAsync().ConfigureAwait(false);
        return (process.ExitCode, (await output + "\n" + await error).Trim());
    }
}
