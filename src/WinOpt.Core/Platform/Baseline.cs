using System.Text.Json;

namespace WinOpt.Core.Platform;

public sealed record Baseline(DateTime Time, double Cpu, double Range, double Ram, double Total, double Free)
{
    public static Baseline From(PerformanceSample[] values, double free)
    {
        if (values.Length != 3 || values.Any(v => v.TotalGiB != values[0].TotalGiB))
            throw new ArgumentException("Aynı sistemden üç ölçüm gerekli.");
        return new(values[^1].TakenAt, values.Average(v => v.Cpu), values.Max(v => v.Cpu) - values.Min(v => v.Cpu),
            values.Average(v => v.UsedGiB), values[0].TotalGiB, free);
    }

    public string Summary => $"{Time:g}  •  CPU %{Cpu:N1} (aralık {Range:N1} puan)  •  RAM {Ram:N2} GiB  •  Boş alan {Free:N1} GiB";
    public string Compare(Baseline first)
    {
        if (first.Total != Total) return "Bellek kapasitesi farklı. Yeni referans oluşturun.";
        var delta = Cpu - first.Cpu;
        var note = Math.Abs(delta) <= Math.Max(1, Math.Max(first.Range, Range)) ? "CPU farkı küçük veya örnekler değişken." : "Aynı yükle tekrarlayarak doğrulayın.";
        return $"CPU {delta:+0.0;-0.0;0} puan   RAM {Ram-first.Ram:+0.00;-0.00;0} GiB   Boş alan {Free-first.Free:+0.0;-0.0;0} GiB\n{note}";
    }

    private static string PathName => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "measurements.json");
    public static string History() => Describe(Read());
    static Baseline[] Read() => File.Exists(PathName) ? JsonSerializer.Deserialize<Baseline[]>(File.ReadAllText(PathName)) ?? [] : [];
    static string Describe(Baseline[] rows) => rows.Length == 0 ? "Henüz ölçüm yok." :
        (rows.Length > 1 ? "Son iki ölçümün farkı\n" + rows[0].Compare(rows[1]) + "\n\n" : "") +
        string.Join("\n", rows.Select(r => r.Summary));

    public static async Task<string> Capture(CancellationToken token)
    {
        var samples = new PerformanceSample[3];
        for (int i = 0; i < samples.Length; i++) samples[i] = await PerformanceSample.MeasureAsync(token);
        var disk = new DriveInfo(Path.GetPathRoot(Environment.SystemDirectory)!);
        var rows = Read().Prepend(From(samples, disk.AvailableFreeSpace / 1073741824d)).Take(20).ToArray();
        Directory.CreateDirectory(Path.GetDirectoryName(PathName)!);
        var temp = PathName + Guid.NewGuid().ToString("N");
        File.WriteAllText(temp, JsonSerializer.Serialize(rows));
        File.Move(temp, PathName, true);
        return Describe(rows);
    }
}
