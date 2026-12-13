using System.IO.Compression;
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

    [Fact]
    public async Task EnforceLimitEvenWithoutContentLength()
    {
        using var output = new MemoryStream();
        await PortableUpdate.CopyLimited(new MemoryStream([1,2]), output, 2, default);
        Assert.Equal(2, output.Length);
        await Assert.ThrowsAsync<InvalidDataException>(() => PortableUpdate.CopyLimited(new MemoryStream([1,2]), output, 1, default));
    }

    [Theory]
    [InlineData("draft")]
    [InlineData("prerelease")]
    public void IgnoreUnstable(string field) =>
        Assert.Throws<InvalidDataException>(() => PortableUpdate.Parse(Data.Insert(1, $"\"{field}\":true,")));

    [Fact]
    public void RejectTraversalBeforeExtraction()
    {
        using var data = new MemoryStream();
        using var zip = new System.IO.Compression.ZipArchive(data, System.IO.Compression.ZipArchiveMode.Update);
        Assert.Throws<InvalidDataException>(() => PortableUpdate.Validate(zip));
        foreach (var name in new[] { "WinOpt.exe", "WinOpt.dll", "WinOpt.Core.dll", "WinOpt.pri", "register-command" })
            zip.CreateEntry(name);
        PortableUpdate.Validate(zip);
        zip.CreateEntry("../outside");
        Assert.Throws<InvalidDataException>(() => PortableUpdate.Validate(zip));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void FailedExtractionRemovesOnlyTheIncompleteVersion(bool duplicateFile)
    {
        var versions = Directory.CreateTempSubdirectory();
        try
        {
            var installed = versions.CreateSubdirectory("installed");
            var existing = Path.Combine(installed.FullName, "WinOpt.exe");
            File.WriteAllText(existing, "previous");
            using var data = new MemoryStream();
            using (var writer = new ZipArchive(data, ZipArchiveMode.Create, leaveOpen: true))
            {
                writer.CreateEntryFromFile(typeof(PortableUpdate).Assembly.Location, "WinOpt.exe");
                foreach (var name in new[] { "WinOpt.dll", "WinOpt.Core.dll", "WinOpt.pri", "register-command" })
                    writer.CreateEntry(name);
                if (duplicateFile) writer.CreateEntry("WinOpt.dll");
            }
            using var zip = new ZipArchive(data, ZipArchiveMode.Read);
            var update = PortableUpdate.Parse(Data) with { Version = new Version(999, 0, 0) };
            string Extract() => update.ExtractVersion(zip, versions.FullName, new Version(1, 0, 0));
            if (duplicateFile) Assert.Throws<IOException>(() => Extract());
            else Assert.Throws<InvalidDataException>(() => Extract());
            Assert.Equal(installed.FullName, Assert.Single(versions.GetDirectories()).FullName);
            Assert.Equal("previous", File.ReadAllText(existing));
        }
        finally { versions.Delete(recursive: true); }
    }
}
