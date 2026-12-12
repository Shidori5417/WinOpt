using Microsoft.Win32;
using System.Diagnostics;

namespace WinOpt.Core.Platform;

public static class GameCheck
{
    public static string Preference(object? value, int on = 1) => value switch
    {
        int n when n == on => "Açık tercihi",
        int n when n == (on == 2 ? 1 : 0) => "Kapalı tercihi",
        _ => "Varsayılan veya bilinmiyor"
    };

    public static string Read()
    {
        var rows = new List<string>();
        foreach (var gpu in Wmi.Query(@"root\cimv2", "SELECT Name,DriverVersion,CurrentRefreshRate,CurrentHorizontalResolution,CurrentVerticalResolution FROM Win32_VideoController"))
        {
            using (gpu)
            {
                rows.Add($"{gpu["Name"]}   •   {gpu["DriverVersion"]}");
                if (gpu["CurrentRefreshRate"] is uint hz && hz > 1)
                    rows.Add($"{gpu["CurrentHorizontalResolution"]} × {gpu["CurrentVerticalResolution"]}   •   {hz} Hz   •   {1000d / hz:N2} ms / yenileme");
                if (gpu["Name"]?.ToString()?.Contains("Arc", StringComparison.OrdinalIgnoreCase) == true)
                    rows.Add("Resizable BAR • Intel DSA ile doğrulayın. Windows bellek aralıklarından karar verilmedi.");
            }
        }
        object? User(string path, string name) => Registry.GetValue(@"HKEY_CURRENT_USER\" + path, name, null);
        rows.Add("\nKayıt tercihleri • Etkin donanım desteği ayrıca kontrol edilmelidir.");
        rows.Add("Oyun Modu • " + Preference(User(@"Software\Microsoft\GameBar", "AutoGameModeEnabled")));
        rows.Add("Arka plan kaydı • " + Preference(User(@"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled")));
        rows.Add("HAGS • " + Preference(Registry.GetValue(@"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", null), 2));
        var settings = User(@"Software\Microsoft\DirectX\UserGpuPreferences", "DirectXUserGlobalSettings")?.ToString();
        foreach (var (field, name) in new[] { ("SwapEffectUpgradeEnable","Pencereli oyunlar"), ("VRROptimizeEnable","Değişken yenileme") })
        {
            var entry = settings?.Split(';').FirstOrDefault(v => v.StartsWith(field + "=", StringComparison.OrdinalIgnoreCase));
            rows.Add(name + " • " + Preference(int.TryParse(entry?.Split('=').Last(), out var n) ? n : null));
        }
        rows.Add("\nÇalışan oyun ve kayıt araçları • İşlem varlığı kaplamanın etkin olduğunu göstermez.");
        foreach (var name in new[] {"GameBar","Discord","obs64","GameOverlayUI","RTSS","steam","EpicGamesLauncher","XboxPcApp"})
        {
            var matches = Process.GetProcessesByName(name);
            if (matches.Length > 0) rows.Add("• " + name);
            foreach (var p in matches) p.Dispose();
        }
        rows.Add("Aynı sahneyi Oyun ölçümü ile önce ve sonra karşılaştırın. Her seferinde tek tercihi değiştirin.");
        return string.Join("\n", rows);
    }
}
