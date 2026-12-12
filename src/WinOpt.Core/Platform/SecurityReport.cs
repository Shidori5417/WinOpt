using Microsoft.Win32;
using System.Management;
using System.Runtime.InteropServices;

namespace WinOpt.Core.Platform;

public sealed record ProtectionItem(string Name, string State, string Description);

public static class SecurityReport
{
    public static string State(bool? value) => value switch { true => "Açık", false => "Kapalı", _ => "Bilinmiyor" };
    internal static string SecureBoot(object? value) => State(value switch { 1 => true, 0 => false, _ => null });

    [StructLayout(LayoutKind.Sequential)]
    private struct DeviceInfo { public uint Version, TpmVersion, InterfaceType, Revision; }
    [DllImport("tbs.dll")]
    private static extern uint Tbsi_GetDeviceInfo(uint size, out DeviceInfo info);

    public static ProtectionItem[] Read()
    {
        var items = new List<ProtectionItem>();
        void Probe(string name, Action action)
        {
            try { action(); }
            catch (Exception ex) when (ex is ManagementException or UnauthorizedAccessException or COMException
                or InvalidOperationException or DllNotFoundException or EntryPointNotFoundException or System.Security.SecurityException)
            { items.Add(new(name, "Okunamadı", "Sağlayıcı kullanılamıyor veya ek yetki gerekiyor.")); }
        }
        Probe("Microsoft Defender", () =>
        {
            using var search = new ManagementObjectSearcher(@"root\Microsoft\Windows\Defender",
                "SELECT AntivirusEnabled,RealTimeProtectionEnabled,AntivirusSignatureLastUpdated FROM MSFT_MpComputerStatus");
            using var result = search.Get();
            using var row = result.Cast<ManagementObject>().FirstOrDefault() ?? throw new InvalidOperationException();
            var date = row["AntivirusSignatureLastUpdated"] as string;
            var detail = "İmza güncellemesi bilinmiyor.";
            if (!string.IsNullOrWhiteSpace(date))
            {
                try { detail = $"Son imza güncellemesi {ManagementDateTimeConverter.ToDateTime(date):g}"; }
                catch (ArgumentException) { }
            }
            items.Add(new("Defender antivirüs", State(row["AntivirusEnabled"] as bool?), detail));
            items.Add(new("Gerçek zamanlı koruma", State(row["RealTimeProtectionEnabled"] as bool?), "Microsoft Defender"));
        });
        Probe("Güvenli Önyükleme", () =>
        {
            using var key = Registry.LocalMachine.OpenSubKey(@"SYSTEM\CurrentControlSet\Control\SecureBoot\State");
            items.Add(new("Güvenli Önyükleme", SecureBoot(key?.GetValue("UEFISecureBootEnabled")), "Windows tarafından bildirilen UEFI durumu"));
        });
        Probe("TPM", () =>
        {
            var rc = Tbsi_GetDeviceInfo((uint)Marshal.SizeOf<DeviceInfo>(), out var info);
            var version = rc == 0 ? info.TpmVersion switch { 1 => "TPM 1.2", 2 => "TPM 2.0", _ => "Bilinmiyor" } : "Bilinmiyor";
            items.Add(new("Güvenilir Platform Modülü", version, "Algılanan donanım sürümü"));
        });
        Probe("Güvenlik duvarı", () =>
        {
            dynamic policy = Activator.CreateInstance(Type.GetTypeFromProgID("HNetCfg.FwPolicy2") ?? throw new InvalidOperationException())!;
            try
            {
                int active = policy.CurrentProfileTypes;
                foreach (var (flag, label) in new[] { (1, "Etki alanı"), (2, "Özel ağ"), (4, "Ortak ağ") })
                {
                    bool enabled = policy.FirewallEnabled[flag];
                    items.Add(new("Güvenlik duvarı • " + label, State(enabled), (active & flag) != 0 ? "Şu anda kullanılan profil" : "Diğer profil"));
                }
            }
            finally { Marshal.ReleaseComObject(policy); }
        });
        return items.ToArray();
    }
}
