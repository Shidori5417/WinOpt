namespace WinOpt.Core.Platform;

public static class ThermalReport
{
    internal static string Passive(uint? value) => value switch
    {
        < 100 => $"Pasif soğutma sınırı etkin • %{value}",
        100 => "Pasif kısıtlama yok",
        _ => "Sınır bilinmiyor"
    };

    public static async Task<string> Read(CancellationToken token, int count = 10)
    {
        var log = new List<string> { "ACPI bölgeleri işlemci çekirdek sıcaklığı değildir. CPU performans sınırı tek başına ısıl kısıtlama kanıtı değildir." };
        var hits = 0;
        var readings = 0;
        for (var i = 0; i < count; i++)
        {
            token.ThrowIfCancellationRequested();
            var gpu = IntelPci.Read(true);
            if (gpu.Contains("ısıl sınır")) hits++;
            if (gpu.StartsWith("Intel GPU")) readings++;
            log.Add($"\n{DateTime.Now:T}   •   {gpu}");
            try
            {
                foreach (var cpu in Wmi.Query(@"root\cimv2", "SELECT ProcessorFrequency,PercentPerformanceLimit FROM Win32_PerfFormattedData_Counters_ProcessorInformation WHERE Name='_Total'"))
                    using (cpu) log.Add($"CPU • {cpu["ProcessorFrequency"]} MHz • Performans sınırı %{cpu["PercentPerformanceLimit"]}");
                foreach (var zone in Wmi.Query(@"root\cimv2", "SELECT Name,HighPrecisionTemperature,PercentPassiveLimit FROM Win32_PerfFormattedData_Counters_ThermalZoneInformation"))
                    using (zone)
                    {
                        var t = Convert.ToDouble(zone["HighPrecisionTemperature"]) / 10 - 273.15;
                        var temp = t is > -50 and < 180 ? $"{t:N1} °C" : "—";
                        log.Add($"{zone["Name"]} • {temp} • {Passive(zone["PercentPassiveLimit"] as uint?)}");
                    }
            }
            catch (Exception ex) { log.Add("Windows sayacı okunamadı. " + ex.Message); }
            if (i + 1 < count) await Task.Delay(1000, token);
        }
        if (readings > 0) log.Insert(0, $"Intel GPU ısıl sınırı • {readings} örneğin {hits} tanesinde etkin");
        return string.Join("\n", log);
    }
}
