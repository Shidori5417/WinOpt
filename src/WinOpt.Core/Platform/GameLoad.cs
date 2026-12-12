namespace WinOpt.Core.Platform;

public static class GameLoad
{
    public static async Task<string> Measure(CancellationToken token)
    {
        var samples = new List<(double Cpu, double? Gpu, double Ram)>();
        for (var i = 0; i < 5; i++)
        {
            token.ThrowIfCancellationRequested();
            var usage = PerformanceSample.SampleAsync(3, token);
            var sensors = Task.Run(LiveMonitor.Sensors, token);
            await Task.WhenAll(usage, sensors).WaitAsync(token);
            var sample = await usage;
            samples.Add((sample.Cpu, (await sensors).Gpu, 100 * sample.UsedGiB / sample.TotalGiB));
        }
        return Describe(samples);
    }

    internal static string Describe(IReadOnlyList<(double Cpu, double? Gpu, double Ram)> samples)
    {
        if (samples.Count == 0) throw new ArgumentException("Ölçüm alınamadı.");
        var gpu = samples.Where(s => s.Gpu is >= 0 and <= 100).Select(s => s.Gpu!.Value).ToArray();
        var gpuText = gpu.Length == 0 ? "veri yok" : $"%{gpu.Average():N1} ({gpu.Length}/{samples.Count} örnek)";
        bool cpuHigh = samples.Count(s => s.Cpu >= 90) >= samples.Count * .8;
        bool gpuHigh = gpu.Count(v => v >= 95) >= samples.Count * .8;
        var finding = (cpuHigh, gpuHigh) switch
        {
            (true, true) => "İşlemci ve grafik motoru birlikte yüksek yükte. Aynı sahneyi daha düşük çözünürlükte karşılaştırın.",
            (_, true) => "Grafik motoru sürekli yüksek yükte. Çözünürlüğü azaltıp kare sürelerini karşılaştırın.",
            (true, _) => "Toplam işlemci yükü yüksek. Ölçüm merkezinden arka plan süreçlerini inceleyin.",
            _ => "Sürekli yüksek toplam yük görülmedi. FPS sınırı veya tek çekirdek yükü yine de etkili olabilir."
        };
        if (samples.Count(s => s.Ram >= 90) >= samples.Count * .8)
            finding += "\nBellek kullanımı yüksek. CPU ve RAM raporunda en çok bellek kullanan süreçleri inceleyin.";
        return $"Sistem ortalamaları • CPU %{samples.Average(s => s.Cpu):N1} • En yoğun GPU motoru {gpuText} • RAM %{samples.Average(s => s.Ram):N1}\n" +
               finding + "\nBu değerler tüm sistemi kapsar. Tek başına oyun darboğazını kanıtlamaz.";
    }
}
