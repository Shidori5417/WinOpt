using System.Diagnostics;
using System.Globalization;
using System.Security.Cryptography;
using System.Text.Json.Serialization;
using Microsoft.VisualBasic.FileIO;

namespace WinOpt.Core.Platform;

public sealed record FrameMetrics(string Source, int Count, double Fps, double Low, double Mean, double P99)
{
    public const int BucketCount = 60;
    public double[] Peaks { get; init; } = [];
    public int Spikes { get; init; }
    public double Threshold { get; init; }
    [JsonIgnore]
    public string Summary => $"{Source} • {Count:N0} kare aralığı\nOrtalama {Fps:N1} FPS • %1 düşük {Low:N1} FPS\nKare süresi {Mean:N2} ms • P99 {P99:N2} ms";
    public bool Matches(FrameMetrics first) =>
        !string.IsNullOrWhiteSpace(Source) && Source != "Kayıt" && Source.Equals(first.Source, StringComparison.OrdinalIgnoreCase);
    public string Compare(FrameMetrics first) => !Matches(first) ? "Aynı uygulamaya ait iki ölçüm gerekli." :
        $"Ortalama {Fps - first.Fps:+0.0;-0.0;0} FPS • %1 düşük {Low - first.Low:+0.0;-0.0;0} FPS • P99 {P99 - first.P99:+0.00;-0.00;0} ms";

    public static FrameMetrics Parse(TextReader reader)
    {
        using var csv = new TextFieldParser(reader);
        csv.SetDelimiters(",");
        var header = csv.ReadFields() ?? throw new InvalidDataException("Boş kayıt.");
        int Find(string n) => Array.FindIndex(header, h => h.Trim().Equals(n, StringComparison.OrdinalIgnoreCase));
        int frame = Find("MsBetweenPresents");
        if (frame < 0) frame = Find("FrameTime");
        if (frame < 0) throw new InvalidDataException("MsBetweenPresents veya FrameTime sütunu bulunamadı.");
        int app = Find("Application"), pid = Find("ProcessID"), swap = Find("SwapChainAddress");
        var groups = new Dictionary<(string App, string Pid, string Swap), List<double>>();
        int rows = 0;
        while (!csv.EndOfData)
        {
            if (++rows > 2_000_000) throw new InvalidDataException("Kayıt iki milyon satırdan uzun.");
            var fields = csv.ReadFields();
            if (fields == null || fields.Length < header.Length ||
                !double.TryParse(fields[frame], NumberStyles.Float, CultureInfo.InvariantCulture, out var ms) ||
                !double.IsFinite(ms) || ms <= 0 || ms > 86_400_000 || !double.IsFinite(1000 / ms)) continue;
            var key = (app < 0 ? "Kayıt" : fields[app], pid < 0 ? "" : fields[pid], swap < 0 ? "" : fields[swap]);
            if (!groups.TryGetValue(key, out var values))
            {
                if (groups.Count >= 4096) throw new InvalidDataException("Çok fazla görüntü zinciri.");
                groups[key] = values = [];
            }
            values.Add(ms);
        }
        if (groups.Count == 0) throw new InvalidDataException("Geçerli kare aralığı bulunamadı.");
        var main = groups.MaxBy(x => x.Value.Count);
        if (main.Value is not { Count: >= 100 } samples)
            throw new InvalidDataException("Aynı işlem ve görüntü zinciri için en az 100 geçerli kare aralığı gerekli.");
        // Keep a chronological envelope before sorting. One slow frame must survive downsampling.
        var peaks = new double[BucketCount];
        for (int i = 0; i < samples.Count; i++)
        {
            int bucket = i * BucketCount / samples.Count;
            peaks[bucket] = Math.Max(peaks[bucket], samples[i]);
        }
        samples.Sort();
        var twiceMedian = samples[(samples.Count - 1) / 2] + samples[samples.Count / 2];
        var threshold = Math.Max(50, twiceMedian);
        var mean = samples.Average();
        var slow = (int)Math.Ceiling(samples.Count * 0.01);
        var name = Path.GetFileName(main.Key.App.Trim());
        if (string.IsNullOrWhiteSpace(name) || name.Length > 255 || name.Any(char.IsControl)) name = "Kayıt";
        return new(name, samples.Count, 1000 / mean, 1000 / samples.TakeLast(slow).Average(),
            mean, samples[(int)Math.Ceiling(samples.Count * 0.99) - 1])
        {
            Peaks = peaks, Threshold = threshold, Spikes = samples.Count(x => x > threshold)
        };
    }

    private const string FileName = "PresentMon-2.6.1-x64.exe";
    private const string Digest = "809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A";
    private static readonly HttpClient Client = new() { Timeout = TimeSpan.FromSeconds(45) };

    public static async Task<FrameMetrics> CaptureAsync(int pid, DateTime started)
    {
        var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "PresentMon");
        Directory.CreateDirectory(dir);
        var exe = Path.Combine(dir, FileName);
        if (!File.Exists(exe))
        {
            var bytes = await Client.GetByteArrayAsync("https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/" + FileName);
            if (Convert.ToHexString(SHA256.HashData(bytes)) != Digest) throw new InvalidDataException("İndirme doğrulanamadı.");
            using var output = File.Open(exe, FileMode.CreateNew, FileAccess.Write);
            await output.WriteAsync(bytes);
        }
        using var file = File.OpenRead(exe);
        if (Convert.ToHexString(await SHA256.HashDataAsync(file)) != Digest)
            throw new InvalidDataException("PresentMon dosyası doğrulanamadı.");
        using var target = Process.GetProcessById(pid);
        if (target.StartTime != started || target.HasExited) throw new InvalidOperationException("İşlem değişti. Listeyi yenileyin.");
        var info = new ProcessStartInfo(exe)
        {
            UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true, CreateNoWindow = true,
            WorkingDirectory = Environment.SystemDirectory
        };
        foreach (var a in new[] { "--process_id", pid.ToString(), "--timed", "30", "--terminate_after_timed",
            "--session_name", $"WinOpt-{Guid.NewGuid():N}", "--output_stdout", "--no_console_stats", "--v1_metrics" })
            info.ArgumentList.Add(a);
        using var p = Process.Start(info) ?? throw new InvalidOperationException("PresentMon açılamadı.");
        var text = p.StandardOutput.ReadToEndAsync();
        var errors = p.StandardError.ReadToEndAsync();
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(55));
        try { await p.WaitForExitAsync(timeout.Token); }
        catch (OperationCanceledException)
        {
            if (!p.HasExited) p.Kill();
            throw new TimeoutException("Ölçüm zaman aşımına uğradı.");
        }
        if (p.ExitCode != 0) throw new InvalidOperationException("Yakalama başarısız. Yönetici izni gerekebilir.\n" + await errors);
        return Parse(new StringReader(await text));
    }
}
