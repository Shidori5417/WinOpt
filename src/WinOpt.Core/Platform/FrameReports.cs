using System.Text.Json;
using System.Text.Json.Serialization;

namespace WinOpt.Core.Platform;

public sealed record FrameReport(DateTimeOffset Time, bool Imported, FrameMetrics Metrics)
{
    public override string ToString() =>
        $"{Metrics.Source} • {Time.LocalDateTime:G} • {(Imported ? "CSV" : "Canlı")} • {Metrics.Fps:N1} FPS";

    [JsonIgnore]
    public string SpikeSummary => $"Olası takılma • {Metrics.Threshold:N2} ms eşiğini aşan {Metrics.Spikes:N0} kare aralığı • En uzun {Metrics.Peaks.Max():N2} ms";

    public string Describe(FrameReport? reference)
    {
        var text = $"{this}\n{Metrics.Summary}\n{SpikeSummary}\n" +
            "Eşik, 50 ms ile medyan kare süresinin iki katından büyük olanıdır.";
        if (reference != null && Metrics.Matches(reference.Metrics))
            text += $"\n\nReferans • {reference}\n{reference.Metrics.Summary}\nFark • {Metrics.Compare(reference.Metrics)}";
        return text + "\n\nKare sırasına göre 60 bölümün tepe süreleri (ms)\n" +
            string.Join(" • ", Metrics.Peaks.Select(ms => ms.ToString("N2")));
    }
}

public sealed class FrameReports
{
    public const int Capacity = 30;
    private readonly string _path;
    private static readonly object Gate = new();

    public FrameReports() : this(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "WinOpt", "frame-reports.json")) { }
    internal FrameReports(string path) => _path = path;

    public FrameReport[] Read()
    {
        if (!File.Exists(_path)) return [];
        using var stream = File.Open(_path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete);
        if (stream.Length > 512 * 1024) throw new InvalidDataException("Ölçüm geçmişi çok büyük.");
        var reports = JsonSerializer.Deserialize<FrameReport[]>(stream) ?? [];
        return reports.Where(r => r?.Metrics is { Count: >= 100, Source.Length: > 0 and <= 255, Peaks.Length: FrameMetrics.BucketCount } m
            && m.Peaks.All(v => double.IsFinite(v) && v > 0) && m.Threshold >= 50 && m.Spikes >= 0 && m.Spikes <= m.Count)
            .Take(Capacity).ToArray();
    }

    public FrameReport[] Add(FrameReport report)
    {
        lock (Gate)
        {
            var reports = Read().Prepend(report).Take(Capacity).ToArray();
            Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
            var temp = _path + "." + Guid.NewGuid().ToString("N");
            try
            {
                File.WriteAllText(temp, JsonSerializer.Serialize(reports));
                File.Move(temp, _path, true);
            }
            finally { File.Delete(temp); }
            return reports;
        }
    }
}
