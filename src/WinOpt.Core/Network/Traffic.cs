using System.Diagnostics;
using System.Net.NetworkInformation;

namespace WinOpt.Core.Network;

public sealed record AdapterSnapshot(string Name, string Model, string Type, bool Connected, long LinkMbps,
    string[] Addresses, string[] Gateways, string[] Dns)
{
    public static AdapterSnapshot From(NetworkInterface adapter)
    {
        var ip = adapter.GetIPProperties();
        return new(adapter.Name, adapter.Description, adapter.NetworkInterfaceType.ToString(),
            adapter.OperationalStatus == OperationalStatus.Up, Math.Max(0, adapter.Speed / 1_000_000),
            ip.UnicastAddresses.Select(x => $"{x.Address}/{x.PrefixLength}").ToArray(),
            ip.GatewayAddresses.Select(x => x.Address.ToString()).ToArray(),
            ip.DnsAddresses.Select(x => x.ToString()).ToArray());
    }

    private static string Join(string[] values) => values.Length == 0 ? "Yok" : string.Join(", ", values);
    public override string ToString() =>
        $"{Model}\n{Type} • {(Connected ? "Bağlı" : "Bağlı değil")} • Bağlantı hızı {LinkMbps:N0} Mbit/sn\nIP   {Join(Addresses)}\nAğ geçidi   {Join(Gateways)}\nDNS   {Join(Dns)}";
}

public sealed record Traffic(long Received, long Sent, long Ticks)
{
    public static Traffic Read(NetworkInterface adapter)
    {
        var stats = adapter.GetIPStatistics();
        return new(stats.BytesReceived, stats.BytesSent, Stopwatch.GetTimestamp());
    }

    public (double Down, double Up)? Rate(Traffic previous)
    {
        double seconds = Stopwatch.GetElapsedTime(previous.Ticks, Ticks).TotalSeconds;
        if (seconds <= 0 || previous.Received > Received || previous.Sent > Sent) return null;
        return ((Received - previous.Received) * 8d / seconds / 1e6, (Sent - previous.Sent) * 8d / seconds / 1e6);
    }
}
