using WinOpt.Core.Platform;

namespace WinOpt.Core.Tests;

public class PortableUpdateTests
{
    const string Data = """
        {"tag_name":"v1.2.3","assets":[{"name":"WinOpt-win-x64.zip","digest":"sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"}]}
        """;

    [Fact]
    public void VerifyExactBytes()
    {
        var update = PortableUpdate.Parse(Data);
        Assert.Equal(new Version(1,2,3), update.Version);
        update.Verify(new MemoryStream());
        Assert.Throws<InvalidDataException>(() => update.Verify(new MemoryStream([1])));
    }

    [Theory]
    [InlineData("v1.2.3","v../3")]
    [InlineData("v1.2.3","v1.2.3-beta")]
    [InlineData("sha256:", "sha1:")]
    [InlineData("e3b0","XXXX")]
    public void RejectMalformedRelease(string field, string value) =>
        Assert.Throws<InvalidDataException>(() => PortableUpdate.Parse(Data.Replace(field,value)));
}
