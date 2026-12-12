using System.Net;
using System.Net.NetworkInformation;
using WinOpt.Core.Network;

namespace WinOpt.Core.Platform;

public static class Bufferbloat
{
    public record Sample(string Interface, DateTimeOffset Time, double Down, double Up, double[] Times);
    private static Sample? _idle;
    private static readonly IPAddress Target = IPAddress.Parse("1.1.1.1");
    private const int Attempts = 20;

    internal static bool CanCompare(Sample idle, string adapter, DateTimeOffset now) =>
        idle.Interface == adapter && now >= idle.Time && now - idle.Time <= TimeSpan.FromMinutes(10);

    public static string Compare(Sample idle, Sample load, bool upload)
    {
        if (!CanCompare(idle, load.Interface, load.Time))
            return "Ağ değişti veya 10 dakika geçti. Boşta testi yenileyin.";
        if (idle.Times.Length < 12 || load.Times.Length < 12) return "Yeterli ping yanıtı alınamadı.";
        double rate = upload ? load.Up : load.Down;
        double baseline = upload ? idle.Up : idle.Down;
        if (rate < Math.Max(0.5, baseline * 2)) return "Yeterli trafik artışı ölçülmedi. Aktarım sürerken yeniden deneyin.";
        var median = Stats.Percentile(load.Times, 50) - Stats.Percentile(idle.Times, 50);
        var tail = Stats.Percentile(load.Times, 95) - Stats.Percentile(idle.Times, 95);
        double lossChange = (idle.Times.Length - load.Times.Length) * 100d / Attempts;
        return $"{(upload ? "Yükleme" : "İndirme")} sırasında boşta ölçüme göre değişim\n" +
            $"Medyan farkı {median:+0.0;-0.0;0} ms   •   P95 farkı {tail:+0.0;-0.0;0} ms   •   Kayıp farkı {lossChange:+0;-0;0} yüzde puan\n" +
            $"Boşta   {baseline:N2} Mbit/sn\n{LinkReport.Summary(idle.Times, Attempts)}\n" +
            $"Yükte   {rate:N2} Mbit/sn\n{LinkReport.Summary(load.Times, Attempts)}\n" +
            "Hat kapasitesine yakın yükte tekrarlanan gecikme artışı kuyruklanmaya işaret edebilir. VPN ve Wi-Fi da sonucu etkileyebilir.";
    }

    public static async Task<string> Measure(bool? upload, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        // A failed or cancelled new baseline must never leave an older reading active.
        var idle = upload == null ? Interlocked.Exchange(ref _idle, null) : Volatile.Read(ref _idle);
        if (upload != null && idle == null) return "Önce boşta testi çalıştırın.";
        var adapter = LinkReport.Route(Target) ?? throw new IOException("Çıkış bağdaştırıcısı bulunamadı.");
        if (upload != null && !CanCompare(idle!, adapter.Id, DateTimeOffset.UtcNow))
            return "Ağ değişti veya 10 dakika geçti. Boşta testi yenileyin.";
        var start = Traffic.Read(adapter);
        using var ping = new Ping();
        var times = new List<double>();
        for (var i = 0; i < Attempts; i++)
        {
            token.ThrowIfCancellationRequested();
            var reply = await ping.SendPingAsync(Target, TimeSpan.FromMilliseconds(800), cancellationToken: token);
            if (reply.Status == IPStatus.Success) times.Add(reply.RoundtripTime);
            await Task.Delay(400, token);
        }
        var speed = Traffic.Read(adapter).Rate(start);
        if (speed == null || LinkReport.Route(Target)?.Id != adapter.Id) return "Bağlantı değişti. Tekrar deneyin.";
        var sample = new Sample(adapter.Id, DateTimeOffset.UtcNow, speed.Value.Down, speed.Value.Up, times.ToArray());
        if (upload != null) return Compare(idle!, sample, upload.Value);
        token.ThrowIfCancellationRequested();
        Volatile.Write(ref _idle, times.Count >= 12 ? sample : null);
        return $"{adapter.Name}   •   ↓ {sample.Down:N2} Mbit/sn   ↑ {sample.Up:N2} Mbit/sn\n" +
            LinkReport.Summary(sample.Times, Attempts) + (times.Count < 12 ? "\nTekrar deneyin." : $"\n{sample.Time.ToLocalTime().AddMinutes(10):HH:mm:ss} saatine kadar indirme veya yükleme testini tamamlayın.");
    }
}
