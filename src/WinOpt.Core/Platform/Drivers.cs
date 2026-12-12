using System.Text.RegularExpressions;

namespace WinOpt.Core.Platform;

public sealed record DriverItem(string Name, string Category, string Provider, string Version, string Inf, bool? Signed)
{
    public bool CanExport => Regex.IsMatch(Inf, @"\Aoem[0-9]+\.inf\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    public string Details => $"{Category} • {Provider} • {Inf} • " + (Signed switch
        { true => "İmzalı", false => "İmzasız", _ => "İmza bilinmiyor" });
    public override string ToString() => $"{Name} • {Version} • {Details}";
}

public static class Drivers
{
    public static DriverItem[] Read()
    {
        var items = new List<DriverItem>();
        foreach (var r in Wmi.Query(@"root\cimv2",
            "SELECT DeviceName,DeviceClass,DriverProviderName,DriverVersion,InfName,IsSigned FROM Win32_PnPSignedDriver"))
        {
            using (r)
            {
                if (string.IsNullOrWhiteSpace(r["DeviceName"] as string)) continue;
                items.Add(new(Hardware.Value(r["DeviceName"]), Hardware.Value(r["DeviceClass"]),
                    Hardware.Value(r["DriverProviderName"]), Hardware.Value(r["DriverVersion"]),
                    Hardware.Value(r["InfName"]), r["IsSigned"] as bool?));
            }
        }
        return items.Distinct().OrderByDescending(x => x.CanExport).ThenBy(x => x.Name).ToArray();
    }

    public static string Export(DriverItem selected, string parent)
    {
        if (!selected.CanExport || !Read().Contains(selected))
            throw new InvalidOperationException("Paket değişti veya dışa aktarılamıyor.");
        var path = Path.Combine(parent, $"WinOpt-{Path.GetFileNameWithoutExtension(selected.Inf)}-{Guid.NewGuid():N}");
        Directory.CreateDirectory(path);
        ProcessRunner.Run("pnputil.exe", "/export-driver", selected.Inf, path);
        if (!Directory.EnumerateFiles(path, "*.inf", SearchOption.AllDirectories).Any())
            throw new IOException("Sürücü dosyaları doğrulanamadı.");
        return path;
    }
}
