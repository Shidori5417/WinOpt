using System.Buffers.Binary;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using WinOpt.Core.Network;

namespace WinOpt.Core.Platform;

public static class ConnectionQuality
{
    private static readonly IPAddress Internet = IPAddress.Parse("1.1.1.1");
    private const int Rounds = 20;

    public static async Task<string> Measure(CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        var route = Route();
        using var remote = new Ping();
        using var local = new Ping();
        var internet = new long?[Rounds];
        var gateway = route.Gateway == null ? null : new long?[Rounds];
        for (int i = 0; i < Rounds; i++)
        {
            token.ThrowIfCancellationRequested();
            var delay = i == Rounds - 1 ? Task.CompletedTask : Task.Delay(350, token);
            var outside = Probe(remote, Internet, token);
            var inside = route.Gateway == null ? Task.FromResult<long?>(null) : Probe(local, route.Gateway, token);
            await Task.WhenAll(outside, inside, delay);
            internet[i] = await outside;
            if (gateway != null) gateway[i] = await inside;
        }
        token.ThrowIfCancellationRequested();
        if (Route() != route) return "Ölçüm sırasında ağ değişti. Yeniden ölçün.";
        var localReport = gateway == null ? "Tek bir yerel IPv4 ağ geçidi doğrulanamadı. Yerel test atlandı."
            : $"Ağ geçidi • {route.Gateway}\n{Summary(gateway)}";
        return $"{localReport}\n\nİnternet • {Internet}\n{Summary(internet)}\n\n{Interpret(gateway, internet)}\n" +
            "VPN, farklı yönlendirme yolları ve ICMP sınırlamaları sonuçları etkileyebilir.";
    }

    private static (string? Adapter, IPAddress? Gateway) Route()
    {
        try
        {
            var adapter = LinkReport.Route(Internet);
            if (adapter == null) return default;
            var properties = adapter.GetIPProperties();
            var gateway = SelectGateway(properties.GatewayAddresses.Select(g => g.Address),
                properties.UnicastAddresses.Where(u => u.Address.AddressFamily == AddressFamily.InterNetwork)
                    .Select(u => (u.Address, u.PrefixLength)));
            return (adapter.Id, gateway);
        }
        catch (Exception ex) when (ex is NetworkInformationException or SocketException) { return default; }
    }

    internal static IPAddress? SelectGateway(IEnumerable<IPAddress> addresses, IEnumerable<(IPAddress Ip, int Prefix)> locals)
    {
        var candidates = addresses.Where(a => a.AddressFamily == AddressFamily.InterNetwork).Distinct().ToArray();
        if (candidates.Length != 1) return null;
        var gateway = candidates[0];
        if (gateway.GetAddressBytes() is not ([10, ..] or [172, >= 16 and <= 31, ..] or [192, 168, ..])) return null;
        uint target = BinaryPrimitives.ReadUInt32BigEndian(gateway.GetAddressBytes());
        foreach (var (ip, prefix) in locals)
        {
            if (gateway.Equals(ip) || prefix is < 1 or > 30 || ip.AddressFamily != AddressFamily.InterNetwork) continue;
            uint mask = uint.MaxValue << (32 - prefix);
            uint network = BinaryPrimitives.ReadUInt32BigEndian(ip.GetAddressBytes()) & mask;
            if ((target & mask) == network && target != network && target != (network | ~mask))
                return gateway;
        }
        return null;
    }

    private static async Task<long?> Probe(Ping ping, IPAddress address, CancellationToken token)
    {
        try
        {
            var reply = await ping.SendPingAsync(address, TimeSpan.FromMilliseconds(800), cancellationToken: token);
            return reply.Status == IPStatus.Success ? reply.RoundtripTime : null;
        }
        catch (PingException) { return null; }
    }

    internal static string Summary(long?[] samples)
    {
        var replies = samples.OfType<long>().Select(t => (double)t).ToArray();
        if (replies.Length == 0) return $"Yanıt 0/{samples.Length} • Kayıp %100 • ICMP yanıtı alınamadı.";
        var deltas = samples.Zip(samples.Skip(1), (a, b) => a - b).OfType<long>().Select(d => Math.Abs((double)d)).ToArray();
        var jitter = deltas.Length == 0 ? "—" : $"{deltas.Average():N1} ms";
        return $"Yanıt {replies.Length}/{samples.Length} • Kayıp %{100d * (samples.Length - replies.Length) / samples.Length:N1} • Jitter {jitter}\n" +
            $"Medyan {Stats.Percentile(replies, 50):N1} ms • P95 {Stats.Percentile(replies, 95):N1} ms";
    }

    internal static string Interpret(long?[]? gateway, long?[] internet)
    {
        if (internet.All(t => t == null)) return "İnternet hedefi yanıt vermedi. Başka bir hizmetle bağlantıyı kontrol edin.";
        if (gateway == null || gateway.All(t => t == null)) return "Yerel bağlantı ile internet yolu karşılaştırılamadı.";
        if (gateway.Contains(null)) return "Ağ geçidinde yanıtsız istekler var. Yerel bağlantıyı kontrol edip ölçümü tekrarlayın.";
        if (internet.Contains(null)) return "Yalnızca internet hedefinde yanıtsız istekler var. Farklı bir zamanda yeniden ölçün.";
        return "Bu kısa ölçümde iki hedef de tüm isteklere yanıt verdi.";
    }
}
