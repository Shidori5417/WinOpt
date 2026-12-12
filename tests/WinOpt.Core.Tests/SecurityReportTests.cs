using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class SecurityReportTests
{
    [Theory]
    [InlineData(null, "Bilinmiyor")]
    [InlineData(2, "Bilinmiyor")]
    [InlineData(1, "Açık")]
    [InlineData(0, "Kapalı")]
    public void OnlyExplicitValuesAreInterpreted(int? flag, string expected) =>
        Assert.Equal(expected, SecurityReport.SecureBoot(flag));

    [Fact]
    public void UnknownIsNotDisabled() => Assert.NotEqual(SecurityReport.State(null), SecurityReport.State(false));
}
