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
        double? cpuTemp = null, gpuTemp = null;
        Query(@"root\LibreHardwareMonitor", "SELECT Identifier,Value FROM Sensor WHERE SensorType='Temperature'", row =>
        {
            if (row["Identifier"] is not string id || row["Value"] is not float t || !float.IsFinite(t) || t < -20 || t > 150) return;
            if (id.Contains("cpu", StringComparison.OrdinalIgnoreCase)) cpuTemp = Math.Max(t, cpuTemp ?? t);
            if (id.Contains("gpu", StringComparison.OrdinalIgnoreCase)) gpuTemp = Math.Max(t, gpuTemp ?? t);
        });
        return new(BusiestEngine(gpu), cpuTemp, gpuTemp);
    }

    public static async IAsyncEnumerable<PerformanceSample> Samples([EnumeratorCancellation] CancellationToken token = default)
    {
        while (!token.IsCancellationRequested)
            yield return await PerformanceSample.SampleAsync(1, token).ConfigureAwait(false);
    }
}
