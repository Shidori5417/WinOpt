using System.ComponentModel;
using System.Runtime.InteropServices;

namespace WinOpt.Core.Platform;

public sealed record PerformanceSample(double Cpu, double UsedGiB, double TotalGiB, DateTime TakenAt)
{
    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatus
    {
        public uint Length, Load;
        public ulong Total, Available, PageFile, FreePageFile, Virtual, FreeVirtual, Extended;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GlobalMemoryStatusEx(ref MemoryStatus status);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetSystemTimes(out long idle, out long kernel, out long user);

    private static (long Idle, long Total) ReadTimes()
    {
        if (!GetSystemTimes(out var idle, out var kernel, out var user)) throw new Win32Exception();
        // Windows kernel time includes idle time.
        return (idle, kernel + user);
    }

    internal static double Usage(long idle, long total)
    {
        if (total <= 0 || idle < 0 || idle > total)
            throw new InvalidOperationException("İşlemci sayaçları tutarsız. Ölçümü tekrarlayın.");
        return 100d * (total - idle) / total;
    }

    public static (double Used, double Total) Memory()
    {
        var info = new MemoryStatus { Length = (uint)Marshal.SizeOf<MemoryStatus>() };
        if (!GlobalMemoryStatusEx(ref info) || info.Total == 0) throw new Win32Exception();
        return ((info.Total - info.Available) / 1073741824d, info.Total / 1073741824d);
    }

    public static Task<PerformanceSample> MeasureAsync(CancellationToken token = default) => SampleAsync(5, token);

    internal static async Task<PerformanceSample> SampleAsync(int seconds, CancellationToken token)
    {
        var start = ReadTimes();
        double used = 0;
        var memory = new MemoryStatus { Length = (uint)Marshal.SizeOf<MemoryStatus>() };
        const double gib = 1024d * 1024 * 1024;
        for (var i = 0; i < seconds; i++)
        {
            await Task.Delay(1000, token).ConfigureAwait(false);
            if (!GlobalMemoryStatusEx(ref memory)) throw new Win32Exception();
            used += (memory.Total - memory.Available) / gib;
        }
        var end = ReadTimes();
        return new(Usage(end.Idle - start.Idle, end.Total - start.Total), used / seconds, memory.Total / gib, DateTime.Now);
    }

    public string Summary => $"{TakenAt:HH:mm:ss}   CPU %{Cpu:F1}   RAM {UsedGiB:F2} / {TotalGiB:F2} GiB";
    public string Compare(PerformanceSample first) =>
        $"CPU {Cpu - first.Cpu:+0.0;-0.0;0.0} puan   RAM {UsedGiB - first.UsedGiB:+0.00;-0.00;0.00} GiB";
}
