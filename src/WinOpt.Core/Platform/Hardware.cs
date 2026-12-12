using System.Management;
using WinOpt.Core.Storage;

namespace WinOpt.Core.Platform;

public sealed record HardwareItem(string Category, string Model, string Details)
{
    public override string ToString() => $"{Category} • {Model} • {Details}";
}

public static class Hardware
{
    internal static string Value(object? value) => value?.ToString()?.Trim() switch
    {
        null or "" or "Default string" or "To be filled by O.E.M." => "Bilinmiyor",
        var s => s
    };

    internal static string Capacity(object? bytes) =>
        long.TryParse(bytes?.ToString(), out var size) && size > 0 ? DiskCleanup.Size(size) : "Bilinmiyor";

    internal static HardwareItem[] Read(Func<string, IEnumerable<ManagementObject>> query)
    {
        var result = new List<HardwareItem>();
        void Collect(string label, string cls, string fields, Func<ManagementObject, (string, string)> format)
        {
            int before = result.Count;
            try
            {
                foreach (var row in query($"SELECT {fields} FROM Win32_{cls}"))
                {
                    using (row)
                    {
                        var (model, detail) = format(row);
                        result.Add(new(label, model, detail));
                    }
                }
                if (before == result.Count) result.Add(new(label, "Algılanmadı", "Aygıt bilgisi yok"));
            }
            catch (Exception ex) when (ex is ManagementException or UnauthorizedAccessException or
                System.Runtime.InteropServices.COMException or InvalidOperationException or TimeoutException)
            { result.Add(new(label, "Okunamadı", ex.Message)); }
        }

        Collect("Windows", "OperatingSystem", "Caption,Version,OSArchitecture,TotalVisibleMemorySize",
            r => (Value(r["Caption"]), $"{Value(r["Version"])} • {Value(r["OSArchitecture"])} • Kullanılabilir kapasite {Capacity(Convert.ToInt64(r["TotalVisibleMemorySize"]) * 1024)}"));
        Collect("İşlemci", "Processor", "Name,NumberOfCores,NumberOfLogicalProcessors",
            r => (Value(r["Name"]), $"{Value(r["NumberOfCores"])} çekirdek • {Value(r["NumberOfLogicalProcessors"])} mantıksal işlemci"));
        Collect("Ekran kartı", "VideoController", "Name,DriverVersion",
            r => (Value(r["Name"]), $"Sürücü {Value(r["DriverVersion"])}"));
        Collect("Bellek", "PhysicalMemory", "Capacity,Manufacturer,DeviceLocator,ConfiguredClockSpeed",
            r => ($"{Capacity(r["Capacity"])} • {Value(r["Manufacturer"])}", $"{Value(r["DeviceLocator"])} • Yapılandırılmış hız {Value(r["ConfiguredClockSpeed"])} MHz"));
        Collect("Anakart", "BaseBoard", "Manufacturer,Product",
            r => (Value(r["Product"]), Value(r["Manufacturer"])));
        Collect("BIOS", "BIOS", "Manufacturer,SMBIOSBIOSVersion",
            r => (Value(r["Manufacturer"]), Value(r["SMBIOSBIOSVersion"])));
        Collect("Fiziksel disk", "DiskDrive", "Model,Size,InterfaceType",
            r => (Value(r["Model"]), $"{Capacity(r["Size"])} • {Value(r["InterfaceType"])}"));
        return result.ToArray();
    }

    public static HardwareItem[] Read() => Read(sql => Wmi.Query(@"root\cimv2", sql));
}
