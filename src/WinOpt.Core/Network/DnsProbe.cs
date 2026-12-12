using System.Buffers.Binary;
using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;

namespace WinOpt.Core.Network;

public enum DnsProbeStatus { Ok, Timeout, ServerFailure, BadResponse, NetworkError }

public sealed record DnsProbeResult(DnsProbeStatus Status, double Milliseconds, int RCode = -1, int Answers = 0, string? Error = null)
{
    public bool Ok => Status == DnsProbeStatus.Ok;
}

/// <summary>
/// Ham UDP DNS sorgusu (RFC 1035). Windows DNS istemcisini, onbellegini ve hosts dosyasini atlar;
/// olculen sure dogrudan "paket gitti -> yanit geldi" suresidir.
/// </summary>
public static class DnsProbe
{
    public const ushort TypeA = 1;

    /// <summary>Standart A sorgusu paketi: 12 bayt baslik + soru bolumu. RD (recursion desired) acik.</summary>
    public static byte[] BuildQuery(ushort id, string name, ushort qtype = TypeA)
    {
        var labels = name.TrimEnd('.').Split('.');
        if (labels.Any(l => l.Length is 0 or > 63)) throw new ArgumentException($"Geçersiz alan adı: {name}");
        var qnameLen = labels.Sum(l => Encoding.ASCII.GetByteCount(l) + 1) + 1;
        var buf = new byte[12 + qnameLen + 4];
        BinaryPrimitives.WriteUInt16BigEndian(buf.AsSpan(0), id);
        BinaryPrimitives.WriteUInt16BigEndian(buf.AsSpan(2), 0x0100); // RD
        BinaryPrimitives.WriteUInt16BigEndian(buf.AsSpan(4), 1);      // QDCOUNT
        var o = 12;
        foreach (var l in labels)
        {
            var b = Encoding.ASCII.GetBytes(l);
            buf[o++] = (byte)b.Length;
            b.CopyTo(buf, o); o += b.Length;
        }
        buf[o++] = 0;
        BinaryPrimitives.WriteUInt16BigEndian(buf.AsSpan(o), qtype); o += 2;
        BinaryPrimitives.WriteUInt16BigEndian(buf.AsSpan(o), 1);     // IN
        return buf;
    }

    /// <summary>Yanit basligini dogrular: ayni ID, QR=1, RCODE ve cevap sayisi.</summary>
    public static (bool Valid, int RCode, int Answers) ParseHeader(ReadOnlySpan<byte> resp, ushort expectedId)
    {
        if (resp.Length < 12) return (false, -1, 0);
        var id = BinaryPrimitives.ReadUInt16BigEndian(resp);
        var flags = BinaryPrimitives.ReadUInt16BigEndian(resp[2..]);
        var isResponse = (flags & 0x8000) != 0;
        if (id != expectedId || !isResponse) return (false, -1, 0);
        return (true, flags & 0x000F, BinaryPrimitives.ReadUInt16BigEndian(resp[6..]));
    }

    public static DnsProbeResult Query(IPAddress server, string name, TimeSpan timeout, ushort qtype = TypeA) =>
        Query(new IPEndPoint(server, 53), name, timeout, qtype);

    public static DnsProbeResult Query(IPEndPoint server, string name, TimeSpan timeout, ushort qtype = TypeA)
    {
        var id = (ushort)RandomNumberGenerator.GetInt32(0, 65536);
        var query = BuildQuery(id, name, qtype);
        try
        {
            using var udp = new UdpClient(server.AddressFamily);
            udp.Client.ReceiveTimeout = (int)timeout.TotalMilliseconds;
            udp.Connect(server);
            var sw = Stopwatch.StartNew();
            udp.Send(query, query.Length);
            var deadline = sw.Elapsed + timeout;
            while (true)
            {
                IPEndPoint? from = null;
                byte[] resp;
                try { resp = udp.Receive(ref from); }
                catch (SocketException ex) when (ex.SocketErrorCode == SocketError.TimedOut)
                {
                    return new DnsProbeResult(DnsProbeStatus.Timeout, sw.Elapsed.TotalMilliseconds);
                }
                var ms = sw.Elapsed.TotalMilliseconds;
                var (valid, rcode, answers) = ParseHeader(resp, id);
                if (!valid)
                {
                    // baska bir pakete ait (gec gelen) yanit: sureyi asmadikca beklemeye devam
                    if (sw.Elapsed >= deadline) return new DnsProbeResult(DnsProbeStatus.Timeout, ms);
                    continue;
                }
                return rcode is 0 or 3 // NOERROR / NXDOMAIN: sunucu cevap verdi
                    ? new DnsProbeResult(DnsProbeStatus.Ok, ms, rcode, answers)
                    : new DnsProbeResult(DnsProbeStatus.ServerFailure, ms, rcode, answers);
            }
        }
        catch (SocketException ex)
        {
            return new DnsProbeResult(DnsProbeStatus.NetworkError, 0, Error: ex.Message);
        }
    }
}
