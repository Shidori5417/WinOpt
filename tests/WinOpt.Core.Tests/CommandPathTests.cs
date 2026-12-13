using WinOpt.Core.Platform;
namespace WinOpt.Core.Tests;

public class CommandPathTests
{
    [Theory]
    [InlineData(null, false)]
    [InlineData(@"C:\WinOpt-Old", false)]
    [InlineData(@"D:\WinOpt", false)]
    [InlineData(@"c:\winopt", true)]
    [InlineData(@"C:\WinOpt\", true)]
    public void CommandBelongsOnlyToTheRegisteredCopy(string? registered, bool expected) =>
        Assert.Equal(expected, CommandPath.IsOwner(registered, @"C:\WinOpt\"));

    [Fact]
    public void PreservesVariablesAndUnrelatedPaths()
    {
        const string original = @"%LOCALAPPDATA%\Other;C:\Program Files\Test";
        var path = CommandPath.Merge(original, null, @"D:\WinOpt");
        Assert.Equal(path, CommandPath.Merge(path, null, @"d:\winopt\"));
        Assert.Equal(original, CommandPath.Merge(path, @"D:\WinOpt", null));
        Assert.Equal(original + @";D:\Next", CommandPath.Merge(path, @"D:\WinOpt", @"D:\Next"));
    }
}
