using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using WinOpt.Core.Network;

namespace WinOpt.Core.Platform;

public static class LinkReport
{
    public static string Summary(double[] samples, int sent)
    {
        if (sent <= 0 || samples.Length > sent) throw new ArgumentException("Örnek sayısı geçersiz.");
        if (samples.Length == 0) return "ICMP yanıtı yok. Hedef veya ağ ping isteklerini filtreliyor olabilir.";
        var jitter = samples.Length > 1 ? $"{Stats.Jitter(samples):N1} ms" : "—";
        return $"Yanıt {samples.Length}/{sent}   •   Kayıp %{100d*(sent-samples.Length)/sent:N1}   •   Jitter {jitter}\nMedyan {Stats.Percentile(samples,50):N1} ms   •   P95 {Stats.Percentile(samples,95):N1} ms";
    }

    internal static NetworkInterface? Route(IPAddress target)
    {
        using var socket = new Socket(target.AddressFamily, SocketType.Dgram, ProtocolType.Udp);
        socket.Connect(target, 53);
        var local = ((IPEndPoint)socket.LocalEndPoint!).Address;
        return NetworkInterface.GetAllNetworkInterfaces().FirstOrDefault(n =>
            n.GetIPProperties().UnicastAddresses.Any(u => u.Address.Equals(local)));
    }

    public static async Task<string> Measure(bool ipv6, CancellationToken token)
    {
        var address = IPAddress.Parse(ipv6 ? "2606:4700:4700::1111" : "1.1.1.1");
        var adapter = Route(address) ?? throw new IOException("Bu hedef için çıkış bağdaştırıcısı bulunamadı.");
        var ip = adapter.GetIPProperties();
        var mtu = ipv6 ? ip.GetIPv6Properties().Mtu : ip.GetIPv4Properties().Mtu;
        var lines = new List<string> { $"{address}   •   UDP için seçilen yol   •   Arayüz MTU {mtu}", adapter.Name, AdapterSnapshot.From(adapter).ToString() };
        var samples = new List<double>();
        using var ping = new Ping();
        for (var i = 0; i < 12; i++)
        {
            token.ThrowIfCancellationRequested();
            var reply = await ping.SendPingAsync(address, 900);
            if (reply.Status == IPStatus.Success) samples.Add(reply.RoundtripTime);
            await Task.Delay(350, token);
        }
        if (Route(address)?.Id != adapter.Id) return "Ölçüm sırasında ağ değişti. Yeniden ölçün.";
        lines.Add(Summary(samples.ToArray(), 12));
        lines.Add("Yanıtlar (ms)   " + string.Join("   ", samples));
        return string.Join("\n", lines);
    }
}
