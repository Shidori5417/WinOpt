using System.Management;
using System.Runtime.CompilerServices;

namespace WinOpt.Core.Platform;

public sealed record SensorSample(double? Gpu, double? CpuTemperature, double? GpuTemperature);

public static class LiveMonitor
{
    internal static double? BusiestEngine(IEnumerable<(string Name, double Load)> rows)
    {
        var engines = new Dictionary<string, double>(StringComparer.OrdinalIgnoreCase);
        foreach (var (name, load) in rows)
        {
            int start = name.IndexOf("luid_", StringComparison.OrdinalIgnoreCase);
            if (start < 0 || !double.IsFinite(load) || load < 0) continue;
            var key = name[start..];
            engines[key] = engines.GetValueOrDefault(key) + load;
        }
        return engines.Count == 0 ? null : Math.Min(100, engines.Values.Max());
    }

    private static void Query(string scope, string sql, Action<ManagementObject> read)
    {
        try
        {
            using var searcher = new ManagementObjectSearcher(scope, sql);
            searcher.Options.Timeout = TimeSpan.FromSeconds(4);
            using var rows = searcher.Get();
            foreach (ManagementObject row in rows)
                using (row) read(row);
        }
        catch (Exception ex) when (ex is ManagementException or UnauthorizedAccessException or TimeoutException
            or System.Runtime.InteropServices.COMException or InvalidOperationException) { }
    }

    public static SensorSample Sensors()
    {
        var gpu = new List<(string, double)>();
        Query(@"root\cimv2", "SELECT Name,UtilizationPercentage FROM Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine",
            row => { if (row["Name"] is string name && row["UtilizationPercentage"] is { } load) gpu.Add((name, Convert.ToDouble(load))); });
        var readings = new List<(string, double)>();
        foreach (var scope in new[] { @"root\LibreHardwareMonitor", @"root\OpenHardwareMonitor" })
            Query(scope, "SELECT Identifier,Name,Value FROM Sensor WHERE SensorType='Temperature'", row =>
            {
                if (row["Identifier"] is string id && IsTemperature(row["Name"] as string)
                    && row["Value"] is float or double or int)
                    readings.Add((id, Convert.ToDouble(row["Value"])));
            });
        return Combine(BusiestEngine(gpu), readings, DisplayTemperature.Read);
    }

    // LibreHardwareMonitor also marks the remaining thermal margin as Temperature.
    internal static bool IsTemperature(string? name) =>
        name?.Contains("Distance to TjMax", StringComparison.OrdinalIgnoreCase) != true;

    public static double? HighestCpuTemperature(IEnumerable<(string Name, float? Value)> sensors)
    {
        double? highest = null;
        foreach (var (name, value) in sensors)
            if (IsTemperature(name) && value is >= -20 and <= 150)
                highest = Math.Max(highest ?? value.Value, value.Value);
        return highest;
    }

    internal static SensorSample Combine(double? usage, IEnumerable<(string Id, double Value)> readings,
        Func<double?> driverTemperature)
    {
        double? cpuTemp = null, gpuTemp = null;
        foreach (var (id, t) in readings)
        {
            if (!double.IsFinite(t) || t < -20 || t > 150) continue;
            if (id.Contains("cpu", StringComparison.OrdinalIgnoreCase)) cpuTemp = Math.Max(t, cpuTemp ?? t);
            if (id.Contains("gpu", StringComparison.OrdinalIgnoreCase)) gpuTemp = Math.Max(t, gpuTemp ?? t);
        }
        return new(usage, cpuTemp, gpuTemp ?? driverTemperature());
    }

    public static async IAsyncEnumerable<PerformanceSample> Samples([EnumeratorCancellation] CancellationToken token = default)
    {
        while (!token.IsCancellationRequested)
            yield return await PerformanceSample.SampleAsync(1, token).ConfigureAwait(false);
    }
}
