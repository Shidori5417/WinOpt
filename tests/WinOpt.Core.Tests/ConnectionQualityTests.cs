using System.Net;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class ConnectionQualityTests
{
    [Fact]
    public void OnlyAnUnambiguousLocalGatewayIsUsed()
    {
        var router = IPAddress.Parse("192.168.1.1");
        var host = IPAddress.Parse("192.168.1.2");
        Assert.Equal(router, ConnectionQuality.SelectGateway([IPAddress.IPv6Loopback, router], [(host, 24)]));
        Assert.Null(ConnectionQuality.SelectGateway([router, IPAddress.Parse("192.168.1.3")], [(host, 24)]));
        Assert.Null(ConnectionQuality.SelectGateway([], [(host, 24)]));
    }

    [Theory]
    [InlineData("192.168.1.0")]
    [InlineData("192.168.1.127")]
    [InlineData("192.168.1.128")]
    [InlineData("192.168.1.2")]
    [InlineData("192.168.2.1")]
    public void SkipsSubnetEdgesSelfAndOtherNetworks(string address) =>
        Assert.Null(ConnectionQuality.SelectGateway([IPAddress.Parse(address)], [(IPAddress.Parse("192.168.1.2"), 25)]));

    [Fact]
    public void PublicGatewayIsNotProbed() =>
        Assert.Null(ConnectionQuality.SelectGateway([IPAddress.Parse("1.1.1.1")], [(IPAddress.Parse("1.1.1.2"), 24)]));

    [Fact]
    public void JitterUsesAdjacentRepliesOnly()
    {
        var text = ConnectionQuality.Summary([10, 14, null, 60, 58]);
        Assert.Contains("Yanıt 4/5", text);
        Assert.Contains($"Kayıp %{20:N1}", text);
        Assert.Contains($"Jitter {3:N1} ms", text);
        Assert.Contains($"Medyan {36:N1} ms", text);
        Assert.Contains($"P95 {59.7:N1} ms", text);
        Assert.Contains("Jitter —", ConnectionQuality.Summary([10, null, 90]));
        Assert.Contains("Kayıp %100", ConnectionQuality.Summary([null, null]));
    }

    [Fact]
    public void DoesNotBlameTheInternetWhenGatewayIsUnavailable()
    {
        Assert.Contains("karşılaştırılamadı", ConnectionQuality.Interpret(null, [30, null]));
        Assert.Contains("karşılaştırılamadı", ConnectionQuality.Interpret([null, null], [30, null]));
        Assert.Contains("Yalnızca internet", ConnectionQuality.Interpret([1, 2], [30, null]));
        Assert.Contains("Ağ geçidinde", ConnectionQuality.Interpret([1, null], [30, 31]));
        Assert.Contains("İnternet hedefi yanıt vermedi", ConnectionQuality.Interpret([1, 2], [null, null]));
    }

    [Fact]
    public async Task CancellationPrecedesNetworkAccess() =>
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => ConnectionQuality.Measure(new CancellationToken(true)));
}
