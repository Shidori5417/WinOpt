using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class IntelPciTests
{
    [Fact]
    public void DriverLayoutAndUnknownValues()
    {
        Assert.Equal(36, System.Runtime.InteropServices.Marshal.SizeOf<IntelPci.Init>());
        Assert.Equal(64, System.Runtime.InteropServices.Marshal.SizeOf<IntelPci.Properties>());
        Assert.Equal(56, System.Runtime.InteropServices.Marshal.OffsetOf<IntelPci.Properties>("Supported").ToInt32());
        Assert.Equal("Etkin", IntelPci.State(1, 1));
        Assert.Equal("Bilinmiyor", IntelPci.State(255, 255));
        Assert.Equal("Bilinmiyor", IntelPci.State(0, 1));
    }
}
