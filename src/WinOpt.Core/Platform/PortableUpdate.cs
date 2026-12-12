using System.Diagnostics;
using System.IO.Compression;
using System.Security.Cryptography;
using System.Text.Json;

namespace WinOpt.Core.Platform;

public sealed record PortableUpdate(Version Version, string Digest)
{
    const string Repo = "Shidori5417/WinOpt";
    const string Asset = "WinOpt-win-x64.zip";

    public static PortableUpdate Parse(string json)
    {
        using var doc = JsonDocument.Parse(json);
        var tag = doc.RootElement.GetProperty("tag_name").GetString();
        if (tag is not ['v', ..] || !Version.TryParse(tag[1..], out var version)
            || version.Build < 0 || version.Revision != -1 || tag != $"v{version}")
            throw new InvalidDataException("Sürüm etiketi geçersiz.");
        var asset = doc.RootElement.GetProperty("assets").EnumerateArray()
            .Single(a => a.GetProperty("name").GetString() == Asset);
        var digest = asset.GetProperty("digest").GetString();
        if (digest?.Length != 71 || !digest.StartsWith("sha256:", StringComparison.Ordinal)
            || !digest[7..].All(Uri.IsHexDigit)) throw new InvalidDataException("SHA-256 bilgisi eksik.");
        return new(version, digest[7..]);
    }

    static async Task<string> GitHub(params string[] args)
    {
        var gh = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "GitHub CLI", "gh.exe");
        if (!File.Exists(gh)) throw new FileNotFoundException("GitHub CLI bulunamadı. Sürümler bağlantısından elle indirebilirsiniz.");
        var info = new ProcessStartInfo(gh) { UseShellExecute = false, RedirectStandardOutput = true,
            RedirectStandardError = true, CreateNoWindow = true, WorkingDirectory = Environment.SystemDirectory };
        info.Environment["GH_PROMPT_DISABLED"] = "1";
        info.Environment["GH_HOST"] = "github.com";
        foreach (var arg in args) info.ArgumentList.Add(arg);
        using var p = Process.Start(info)!;
        var output = p.StandardOutput.ReadToEndAsync();
        var errors = p.StandardError.ReadToEndAsync();
        using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(4));
        try { await p.WaitForExitAsync(timeout.Token); }
        catch (OperationCanceledException) { p.Kill(true); throw new TimeoutException("GitHub zaman aşımı."); }
        await errors;
        if (p.ExitCode != 0) throw new IOException("GitHub sürümüne erişilemedi. Bağlantıyı, gh oturumunu ve depo iznini kontrol edin.");
        return await output;
    }

    public static async Task<PortableUpdate> Latest() =>
        Parse(await GitHub("api", $"repos/{Repo}/releases/latest"));

    public void Verify(Stream stream)
    {
        if (!Convert.ToHexString(SHA256.HashData(stream)).Equals(Digest, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("İndirilen paketin SHA-256 özeti eşleşmedi.");
    }

    public async Task<string> Prepare()
    {
        var temp = Directory.CreateTempSubdirectory("WinOpt-");
        try
        {
            await GitHub("release", "download", $"v{Version}", "--repo", Repo, "--pattern", Asset, "--dir", temp.FullName);
            using var stream = File.OpenRead(Path.Combine(temp.FullName, Asset));
            Verify(stream);
            stream.Position = 0;
            using var zip = new ZipArchive(stream, ZipArchiveMode.Read);
            if (zip.GetEntry("WinOpt.exe") == null || zip.GetEntry("WinOpt.dll") == null)
                throw new InvalidDataException("Paket eksik.");
            var folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "WinOpt", "Versions", $"{Version}-{Guid.NewGuid():N}");
            zip.ExtractToDirectory(folder);
            var exe = Path.Combine(folder, "WinOpt.exe");
            var v = FileVersionInfo.GetVersionInfo(exe);
            if (new Version(v.FileMajorPart, v.FileMinorPart, v.FileBuildPart) != Version)
                throw new InvalidDataException("Paket sürümü eşleşmedi.");
            return exe;
        }
        finally { temp.Delete(true); }
    }
}
