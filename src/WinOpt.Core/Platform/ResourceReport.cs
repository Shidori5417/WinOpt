using System.Diagnostics;
using System.ComponentModel;

namespace WinOpt.Core.Platform;

public static class ResourceReport
{
    private record Point(string Name, double Cpu, long Private, long Working);
    private static Dictionary<(int, DateTime), Point> Snapshot()
    {
        var result = new Dictionary<(int, DateTime), Point>();
        foreach (var p in Process.GetProcesses())
        {
            using (p)
            {
                try
                {
                    if (p.Id > 0) result[(p.Id, p.StartTime)] = new(p.ProcessName, p.TotalProcessorTime.TotalSeconds, p.PrivateMemorySize64, p.WorkingSet64);
                }
                catch (Exception ex) when (ex is InvalidOperationException or Win32Exception or NotSupportedException) { }
            }
        }
        return result;
    }

    public static double Usage(double seconds, double elapsed, int processors) =>
        elapsed <= 0 || processors <= 0 ? 0 : Math.Clamp(seconds / elapsed * 100 / processors, 0, 100);

    public static async Task<string> QuickSample(CancellationToken token)
    {
        var before = Snapshot();
        var timer = Stopwatch.StartNew();
        await Task.Delay(2000, token);
        var after = Snapshot();
        var elapsed = timer.Elapsed.TotalSeconds;
        var samples = after.Where(p => before.ContainsKey(p.Key))
            .GroupBy(p => p.Value.Name, StringComparer.OrdinalIgnoreCase)
            .Select(g => new
            {
                Name = g.Key,
                Cpu = Usage(g.Sum(p => p.Value.Cpu - before[p.Key].Cpu), elapsed, Environment.ProcessorCount),
                Memory = g.Sum(p => p.Value.Private) / 1048576d
            }).ToArray();
        if (samples.Length == 0) return "Süreç örneği alınamadı.";
        var cpu = samples.MaxBy(s => s.Cpu)!;
        var memory = samples.MaxBy(s => s.Memory)!;
        return $"2 sn örnek • En yüksek CPU {cpu.Name} %{cpu.Cpu:N1} • En fazla özel bellek {memory.Name} {memory.Memory:N0} MiB";
    }

    public static async Task<string> Measure(int seconds, CancellationToken token)
    {
        var before = Snapshot();
        var timer = Stopwatch.StartNew();
        var first = PerformanceSample.Memory();
        await Task.Delay(TimeSpan.FromSeconds(seconds), token);
        var after = Snapshot();
        var elapsed = timer.Elapsed.TotalSeconds;
        var last = PerformanceSample.Memory();
        var groups = after.Where(p => before.ContainsKey(p.Key)).GroupBy(p => p.Value.Name, StringComparer.OrdinalIgnoreCase)
            .Select(g => new
            {
                Name = g.Key,
                Cpu = Usage(g.Sum(p => p.Value.Cpu - before[p.Key].Cpu), elapsed, Environment.ProcessorCount),
                Private = g.Sum(p => p.Value.Private) / 1048576d,
                Delta = g.Sum(p => p.Value.Private - before[p.Key].Private) / 1048576d,
                Working = g.Sum(p => p.Value.Working) / 1048576d
            }).ToList();
        var lines = new List<string> { $"RAM {first.Used:N2} → {last.Used:N2} / {last.Total:N2} GiB   •   {elapsed:N1} saniye",
            "İki örnekte de okunabilen işlemler • CPU ortalaması ve sondaki çalışma kümesi" };
        lines.AddRange(groups.OrderByDescending(x => x.Cpu).Take(10).Select(x => $"{x.Name}   •   %{x.Cpu:N1}   •   {x.Working:N0} MiB"));
        lines.Add("\nÖzel bellek • Toplam ve değişim (fiziksel RAM ile aynı ölçü değildir)");
        lines.AddRange(groups.OrderByDescending(x => x.Private).Take(10).Select(x => $"{x.Name}   •   {x.Private:N0} MiB   •   {x.Delta:+0.0;-0.0;0} MiB"));
        token.ThrowIfCancellationRequested();
        try
        {
            foreach (var row in Wmi.Query(@"root\cimv2", "SELECT CurrentUsage,AllocatedBaseSize FROM Win32_PageFileUsage"))
                using (row) lines.Add($"\nDisk belleği dosyası   {row["CurrentUsage"]} / {row["AllocatedBaseSize"]} MiB");
            lines.Add("\nMantıksal işlemciler • Son sayaç örneği");
            foreach (var row in Wmi.Query(@"root\cimv2", "SELECT Name,PercentProcessorTime FROM Win32_PerfFormattedData_PerfOS_Processor"))
                using (row) if (int.TryParse(row["Name"]?.ToString(), out var id)) lines.Add($"CPU {id}   •   %{row["PercentProcessorTime"]}");
        }
        catch (Exception ex) { lines.Add("Ek sayaçlar okunamadı. " + ex.Message); }
        return string.Join("\n", lines);
    }
}
