using System.Diagnostics;
using System.Management;
using System.Text;
using Microsoft.Win32;

namespace WinOpt.Core.Platform;

/// <summary>System32 araclarini (netsh vb.) kabuk olmadan, argumanlari ayri ayri vererek calistirir.</summary>
public static class ProcessRunner
{
    [System.Runtime.InteropServices.DllImport("kernel32.dll")]
    private static extern uint GetOEMCP();

    internal static Encoding ConsoleEncoding(int codePage)
    {
        Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);
        return Encoding.GetEncoding(codePage);
    }

    public static string Run(string exe, params string[] args)
    {
        var path = Path.IsPathRooted(exe) ? exe : Path.Combine(Environment.SystemDirectory, exe);
        var psi = new ProcessStartInfo(path)
        {
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            CreateNoWindow = true,
            StandardOutputEncoding = ConsoleEncoding((int)GetOEMCP()),
            StandardErrorEncoding = ConsoleEncoding((int)GetOEMCP()),
        };
        foreach (var a in args) psi.ArgumentList.Add(a);
        using var p = Process.Start(psi) ?? throw new InvalidOperationException($"{exe} başlatılamadı");
        var output = p.StandardOutput.ReadToEndAsync();
        var errors = p.StandardError.ReadToEndAsync();
        if (!p.WaitForExit(60_000)) { p.Kill(true); throw new TimeoutException($"{exe} zaman aşımı"); }
        var stdout = output.GetAwaiter().GetResult();
        var stderr = errors.GetAwaiter().GetResult();
        if (p.ExitCode == 5) throw new UnauthorizedAccessException("Erişim engellendi. Yönetici izni gerekebilir.");
        if (p.ExitCode != 0)
            throw new InvalidOperationException($"{exe} {string.Join(' ', args)} -> çıkış kodu {p.ExitCode}: {(stderr + stdout).Trim()}");
        return stdout;
    }
}

/// <summary>WMI/CIM sorgulari (root\StandardCimv2 ag siniflari, root\cimv2, root\default).</summary>
public static class Wmi
{
    public static List<ManagementObject> Query(string scope, string wql)
    {
        using var searcher = new ManagementObjectSearcher(new ManagementScope(scope), new ObjectQuery(wql));
        return searcher.Get().Cast<ManagementObject>().ToList();
    }
}

/// <summary>Ag kartini devre disi birakip yeniden etkinlestirir (surucu ayarlarinin yuklenmesi icin).</summary>
public static class AdapterControl
{
    public static void Restart(string guid)
    {
        var g = guid.Replace("'", "");
        var nics = Wmi.Query(@"root\cimv2", $"SELECT * FROM Win32_NetworkAdapter WHERE GUID = '{g}'");
        if (nics.Count == 0) throw new InvalidOperationException($"Ağ kartı bulunamadı: {guid}");
        foreach (var nic in nics)
        {
            nic.InvokeMethod("Disable", null);
            Thread.Sleep(1500);
            nic.InvokeMethod("Enable", null);
        }
    }
}

/// <summary>Windows'a ayarlarin degistigini bildirir; Explorer'i gerekirse yeniden baslatir.</summary>
public static class ShellRefresh
{
    private static readonly IntPtr HWND_BROADCAST = new(0xffff);
    private const uint WM_SETTINGCHANGE = 0x001A;
    private const uint SMTO_ABORTIFHUNG = 0x0002;

    public static void Broadcast()
    {
        foreach (var area in new[] { "ImmersiveColorSet", "TraySettings", "Policy", "Environment", null })
            Native.SendMessageTimeout(HWND_BROADCAST, WM_SETTINGCHANGE, UIntPtr.Zero, area, SMTO_ABORTIFHUNG, 3000, out _);
        Native.SHChangeNotify(0x08000000, 0, IntPtr.Zero, IntPtr.Zero); // SHCNE_ASSOCCHANGED
    }

    /// <summary>Fare ivmesini registry'deki degerlerle aninda uygular (SPI_SETMOUSE).</summary>
    public static void ApplyMouseFromRegistry()
    {
        using var k = Registry.CurrentUser.OpenSubKey(@"Control Panel\Mouse");
        int Read(string n) => int.TryParse(k?.GetValue(n) as string, out var v) ? v : 0;
        Native.SystemParametersInfo(0x0004, 0, new[] { Read("MouseThreshold1"), Read("MouseThreshold2"), Read("MouseSpeed") }, 0x02);
    }

    public static void RestartExplorer()
    {
        foreach (var p in Process.GetProcessesByName("explorer"))
        {
            try { p.Kill(); p.WaitForExit(5000); } catch { /* yoksay */ }
        }
        Thread.Sleep(2000);
        if (Process.GetProcessesByName("explorer").Length == 0)
            Process.Start(new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "explorer.exe")) { UseShellExecute = true });
    }

    public static void FlushDns() => Native.DnsFlushResolverCache();
}

/// <summary>Sistem geri yukleme noktasi. Windows'un 24 saatte bir siniri gecici olarak kaldirilir ve geri konur.</summary>
public static class RestorePoint
{
    private const string SrKey = @"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
    private const string FreqName = "SystemRestorePointCreationFrequency";

    public static (bool Ok, string Message) Create(string description)
    {
        using var hklm = RegistryPath.OpenBase(RegistryHive.LocalMachine);
        using var key = hklm.CreateSubKey(SrKey, true);
        var old = key.GetValue(FreqName);
        try
        {
            key.SetValue(FreqName, 0, RegistryValueKind.DWord);
            var drive = Path.GetPathRoot(Environment.SystemDirectory)!;
            using var sr = new ManagementClass(@"\\.\root\default", "SystemRestore", null);
            try { sr.InvokeMethod("Enable", new object[] { drive }); } catch { /* zaten acik olabilir */ }
            var inParams = sr.GetMethodParameters("CreateRestorePoint");
            inParams["Description"] = description;
            inParams["RestorePointType"] = 12; // MODIFY_SETTINGS
            inParams["EventType"] = 100;       // BEGIN_SYSTEM_CHANGE
            var outParams = sr.InvokeMethod("CreateRestorePoint", inParams, null);
            var rc = Convert.ToUInt32(outParams?["ReturnValue"] ?? 1u);
            return rc == 0 ? (true, "Geri yükleme noktası oluşturuldu.") : (false, $"Geri yükleme noktası oluşturulamadı (kod {rc}).");
        }
        catch (Exception ex)
        {
            return (false, $"Geri yükleme noktası oluşturulamadı: {ex.Message}");
        }
        finally
        {
            if (old is null) key.DeleteValue(FreqName, false);
            else key.SetValue(FreqName, old, RegistryValueKind.DWord);
        }
    }
}
