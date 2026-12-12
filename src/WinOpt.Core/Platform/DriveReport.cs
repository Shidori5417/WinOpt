using System.Management;

namespace WinOpt.Core.Platform;

public static class DriveReport
{
    public static string Health(string? state) => state switch
    {
        "0" => "Sağlıklı", "1" => "Uyarı", "2" => "Sağlıksız", _ => "Bilinmiyor"
    };

    public static string Read(CancellationToken token)
    {
        const string scope = @"root\Microsoft\Windows\Storage";
        var lines = new List<string>();
        void Section(string title, Action read)
        {
            token.ThrowIfCancellationRequested();
            lines.Add(title);
            var count = lines.Count;
            try
            {
                read();
                if (count == lines.Count) lines.Add("Sağlayıcı veri döndürmedi.");
            }
            catch (Exception ex) { lines.Add("Okunamadı. Yönetici izni veya sürücü desteği gerekebilir. " + ex.Message); }
        }
        Section("Fiziksel diskler", () =>
        {
            foreach (var disk in Wmi.Query(scope, "SELECT DeviceId,FriendlyName,MediaType,HealthStatus,Size FROM MSFT_PhysicalDisk"))
                using (disk)
                {
                    var type = disk["MediaType"]?.ToString() switch { "4" => "SSD", "3" => "HDD", _ => "Diğer" };
                    lines.Add($"Disk {disk["DeviceId"]}   •   {disk["FriendlyName"]}   •   {type}   •   {Hardware.Capacity(disk["Size"])}   •   {Health(disk["HealthStatus"]?.ToString())}");
                }
        });
        Section("\nGüvenilirlik sayaçları", () =>
        {
            foreach (var r in Wmi.Query(scope, "SELECT DeviceId,Temperature,Wear,PowerOnHours,ReadErrorsUncorrected,WriteErrorsUncorrected FROM MSFT_StorageReliabilityCounter"))
                using (r)
                {
                    string Field(string key, string unit = "") => r[key] is { } v ? $"{v}{unit}" : "—";
                    lines.Add($"Disk {r["DeviceId"]}   •   Sıcaklık {Field("Temperature"," °C")}   •   Aşınma {Field("Wear","%")}   •   Çalışma {Field("PowerOnHours"," saat")}");
                    lines.Add($"Düzeltilemeyen hatalar   •   Okuma {Field("ReadErrorsUncorrected")}   •   Yazma {Field("WriteErrorsUncorrected")}");
                }
        });
        Section("\nTRIM bildirim ilkesi • 0 izin veriyor, 1 engelliyor", () =>
            lines.Add(ProcessRunner.Run("fsutil.exe", "behavior", "query", "DisableDeleteNotify").Trim()));
        Section("\nKullanılabilir alan", () =>
        {
            foreach (var d in DriveInfo.GetDrives().Where(d => d.DriveType == DriveType.Fixed && d.IsReady))
                lines.Add($"{d.Name}   {Hardware.Capacity(d.AvailableFreeSpace)} boş   •   {Hardware.Capacity(d.TotalSize)} toplam");
        });
        return string.Join("\n", lines);
    }
}
