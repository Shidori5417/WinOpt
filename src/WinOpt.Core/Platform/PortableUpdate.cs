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
        if (doc.RootElement.TryGetProperty("prerelease", out var pre) && pre.GetBoolean() ||
            doc.RootElement.TryGetProperty("draft", out var draft) && draft.GetBoolean())
            throw new InvalidDataException("Yalnızca kararlı sürümler desteklenir.");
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

    static readonly HttpClient Client = new() { Timeout = TimeSpan.FromMinutes(4) };
    const int MaxBytes = 256 * 1024 * 1024;

    static PortableUpdate()
    {
        Client.DefaultRequestHeaders.UserAgent.ParseAdd("WinOpt-Updater/1.0");
        Client.MaxResponseContentBufferSize = 1024 * 1024;
    }

    public static async Task<PortableUpdate> Latest(Version? target = null)
    {
        var endpoint = target == null ? "latest" : $"tags/v{target}";
        var release = Parse(await Client.GetStringAsync($"https://api.github.com/repos/{Repo}/releases/{endpoint}"));
        if (target != null && release.Version != target) throw new InvalidDataException("Sürüm etiketi eşleşmedi.");
        return release;
    }

    internal static async Task CopyLimited(Stream source, Stream output, long limit, CancellationToken token)
    {
        var buffer = new byte[81920];
        int count;
        while ((count = await source.ReadAsync(buffer, token)) > 0)
        {
            limit -= count;
            if (limit < 0) throw new InvalidDataException("Paket boyut sınırını aştı.");
            await output.WriteAsync(buffer.AsMemory(0, count), token);
        }
    }

    public void Verify(Stream stream)
    {
        if (!Convert.ToHexString(SHA256.HashData(stream)).Equals(Digest, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("İndirilen paketin SHA-256 özeti eşleşmedi.");
    }

    public async Task<string> Prepare(Version current)
    {
        var root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt");
        var cache = Path.Combine(root, "Updates");
        Directory.CreateDirectory(cache);
        var package = Path.Combine(cache, Digest + ".zip");
        var temp = package + "." + Guid.NewGuid().ToString("N");
        try
        {
            if (!File.Exists(package))
            {
                using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(4));
                using var response = await Client.GetAsync($"https://github.com/{Repo}/releases/download/v{Version}/{Asset}",
                    HttpCompletionOption.ResponseHeadersRead, timeout.Token);
                response.EnsureSuccessStatusCode();
                if (response.Content.Headers.ContentLength > MaxBytes) throw new InvalidDataException("Paket çok büyük.");
                await using (var output = File.Open(temp, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
                {
                    await CopyLimited(await response.Content.ReadAsStreamAsync(timeout.Token), output, MaxBytes, timeout.Token);
                    output.Position = 0;
                    Verify(output);
                }
                File.Move(temp, package, true);
            }
            using var stream = File.OpenRead(package);
            Verify(stream);
            stream.Position = 0;
            using var zip = new ZipArchive(stream, ZipArchiveMode.Read);
            return ExtractVersion(zip, Path.Combine(root, "Versions"), current);
        }
        catch (InvalidDataException)
        {
            File.Delete(package);
            throw;
        }
        finally { File.Delete(temp); }
    }

    internal string ExtractVersion(ZipArchive zip, string versions, Version current)
    {
        Validate(zip);
        var folder = Path.Combine(versions, $"{Version}-{Guid.NewGuid():N}");
        Directory.CreateDirectory(folder);
        try
        {
            zip.ExtractToDirectory(folder);
            var exe = Path.Combine(folder, "WinOpt.exe");
            var v = FileVersionInfo.GetVersionInfo(exe);
            if (new Version(v.FileMajorPart, v.FileMinorPart, v.FileBuildPart) != Version)
                throw new InvalidDataException("Paket sürümü eşleşmedi.");
            if (current < Version) File.WriteAllText(Path.Combine(folder, "previous-version"), current.ToString());
            return exe;
        }
        catch
        {
            // Only remove this attempt. Preserve the original error if files are locked.
            try { Directory.Delete(folder, recursive: true); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            throw;
        }
    }

    internal static void Validate(ZipArchive zip)
    {
        if (zip.Entries.Count > 4096 || zip.Entries.Sum(e => e.Length) > 1024L * 1024 * 1024)
            throw new InvalidDataException("Arşiv çok büyük.");
        foreach (var entry in zip.Entries)
            if (entry.FullName.Contains(':') || entry.FullName.Split('/', '\\').Contains("..") || Path.IsPathRooted(entry.FullName))
                throw new InvalidDataException("Geçersiz paket yolu.");
        foreach (var name in new[] { "WinOpt.exe", "WinOpt.dll", "WinOpt.Core.dll", "WinOpt.pri", "register-command" })
            if (zip.GetEntry(name) == null) throw new InvalidDataException($"Paket eksik • {name}");
    }
}
