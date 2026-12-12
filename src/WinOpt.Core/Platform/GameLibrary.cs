using Microsoft.Win32;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace WinOpt.Core.Platform;

public sealed record LibraryGame(string Title, string Store, string Folder, string? Executable)
{
    public override string ToString() => $"{Title} • {Store}";
}

/// <summary>Reads local launcher metadata only. Never launches games or crawls a drive.</summary>
public static class GameLibrary
{
    private const int MaxManifest = 1024 * 1024;
    private static readonly Regex Pairs = new(
        """^[ \t]*"(?<key>path|name|installdir|[0-9]+)"[ \t]*"(?<value>(?:[^"\\\r\n]|\\.)*)"[ \t]*""",
        RegexOptions.IgnoreCase | RegexOptions.CultureInvariant | RegexOptions.Multiline | RegexOptions.NonBacktracking);

    public static LibraryGame[] Discover(CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        var roots = new List<string> { Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Steam") };
        try
        {
            if (Registry.GetValue(@"HKEY_CURRENT_USER\Software\Valve\Steam", "SteamPath", null) is string steam)
                roots.Add(steam);
        }
        catch (Exception ex) when (Unreadable(ex)) { }
        var epic = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
            "Epic", "EpicGamesLauncher", "Data", "Manifests");
        var xbox = DriveInfo.GetDrives().Where(d => d.DriveType == DriveType.Fixed)
            .Select(d => Path.Combine(d.Name, "XboxGames"));
        return DiscoverFrom(roots, epic, xbox, token);
    }

    internal static LibraryGame[] DiscoverFrom(IEnumerable<string> steamRoots, string? epic,
        IEnumerable<string> xboxRoots, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        var games = new Dictionary<string, LibraryGame>(StringComparer.OrdinalIgnoreCase);
        var remaining = 4096;
        var libraries = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var root in steamRoots.Take(8))
        {
            token.ThrowIfCancellationRequested();
            if (LocalDirectory(root) is not { } steam) continue;
            libraries.Add(steam);
            TryRead(() =>
            {
                var vdf = Read(Path.Combine(steam, "steamapps", "libraryfolders.vdf"));
                if (vdf == null) return;
                int candidates = 0;
                foreach (Match pair in Pairs.Matches(vdf))
                {
                    token.ThrowIfCancellationRequested();
                    if (libraries.Count >= 32) break;
                    var key = pair.Groups["key"].Value;
                    if (!char.IsDigit(key[0]) && !key.Equals("path", StringComparison.OrdinalIgnoreCase)) continue;
                    var candidate = Value(pair);
                    if (!Path.IsPathFullyQualified(candidate)) continue;
                    if (++candidates > 128) break;
                    if (LocalDirectory(candidate) is { } path) libraries.Add(path);
                }
            });
        }
        foreach (var library in libraries)
        {
            var apps = Path.Combine(library, "steamapps");
            Scan(apps, "appmanifest_*.acf", false, 2048, token, file => Steam(apps, file));
        }
        if (epic != null) Scan(epic, "*.item", false, 2048, token, Epic);
        foreach (var root in xboxRoots.Take(26)) Scan(root, "*", true, 512, token, Xbox);
        return games.Values.OrderBy(g => g.Title, StringComparer.CurrentCultureIgnoreCase).ThenBy(g => g.Store).ToArray();

        void Scan(string folder, string pattern, bool directories, int limit, CancellationToken cancellation,
            Func<string, LibraryGame?> parse)
        {
            TryRead(() =>
            {
                if (remaining <= 0 || LocalDirectory(folder) is not { } path) return;
                var files = directories ? Directory.EnumerateDirectories(path, pattern) : Directory.EnumerateFiles(path, pattern);
                foreach (var file in files.Take(limit))
                {
                    cancellation.ThrowIfCancellationRequested();
                    if (remaining-- <= 0) break;
                    TryRead(() =>
                    {
                        if (parse(file) is { } game) games.TryAdd(game.Folder, game);
                    });
                }
            });
        }
    }

    private static string Value(Match pair) => pair.Groups["value"].Value.Replace(@"\\", @"\").Replace("\\\"", "\"");

    private static LibraryGame? Steam(string apps, string file)
    {
        if (Read(file) is not { } text) return null;
        string? title = null, install = null;
        foreach (Match pair in Pairs.Matches(text))
        {
            switch (pair.Groups["key"].Value.ToLowerInvariant())
            {
                case "name": title ??= Value(pair); break;
                case "installdir": install ??= Value(pair); break;
            }
            if (title != null && install != null) break;
        }
        if (string.IsNullOrWhiteSpace(title) || string.IsNullOrWhiteSpace(install) ||
            install.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0 || install.TrimEnd(' ', '.').Length == 0 ||
            LocalDirectory(Path.Combine(apps, "common", install)) is not { } folder) return null;
        return new(title.Trim(), "Steam", folder, SingleExe(folder));
    }

    private static LibraryGame? Epic(string file)
    {
        if (Read(file) is not { } text) return null;
        using var doc = JsonDocument.Parse(text);
        var root = doc.RootElement;
        if (root.ValueKind != JsonValueKind.Object ||
            (root.TryGetProperty("bIsIncompleteInstall", out var incomplete) && incomplete.ValueKind == JsonValueKind.True) ||
            (root.TryGetProperty("bIsApplication", out var app) && app.ValueKind == JsonValueKind.False)) return null;
        string? Field(string key) => root.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;
        if (LocalDirectory(Field("InstallLocation")) is not { } folder || string.IsNullOrWhiteSpace(Field("DisplayName"))) return null;
        var launch = Field("LaunchExecutable");
        return new(Field("DisplayName")!.Trim(), "Epic Games", folder,
            string.IsNullOrWhiteSpace(launch) ? SingleExe(folder) : Executable(folder, launch));
    }

    private static LibraryGame? Xbox(string directory)
    {
        if (LocalDirectory(Path.Combine(directory, "Content")) is not { } folder) return null;
        var config = Read(Path.Combine(folder, "MicrosoftGame.config"));
        var title = Path.GetFileName(directory);
        if (config == null)
            return SingleExe(folder) is { } exe ? new(title, "Xbox", folder, exe) : null;
        using var reader = XmlReader.Create(new StringReader(config), new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null });
        var xml = XDocument.Load(reader);
        var name = xml.Descendants().FirstOrDefault(x => x.Name.LocalName == "ShellVisuals")?.Attribute("DefaultDisplayName")?.Value;
        if (!string.IsNullOrWhiteSpace(name) && !name.StartsWith("ms-resource:", StringComparison.OrdinalIgnoreCase)) title = name;
        var candidates = xml.Descendants().Where(x => x.Name.LocalName == "Executable").Take(32)
            .Select(x => Executable(folder, x.Attribute("Name")?.Value)).OfType<string>()
            .Distinct(StringComparer.OrdinalIgnoreCase).Take(2).ToArray();
        return new(title, "Xbox", folder, candidates.Length == 1 ? candidates[0] : null);
    }

    private static string? SingleExe(string folder)
    {
        var choices = Directory.EnumerateFiles(folder, "*.exe").Take(65).ToArray();
        if (choices.Length > 64) return null;
        var matches = choices.Where(path => !Path.GetFileName(path).StartsWith("unins", StringComparison.OrdinalIgnoreCase)
            && !Path.GetFileName(path).Equals("setup.exe", StringComparison.OrdinalIgnoreCase)).Take(2).ToArray();
        return matches.Length == 1 ? Executable(folder, Path.GetFileName(matches[0])) : null;
    }

    private static string? Executable(string folder, string? relative)
    {
        if (string.IsNullOrWhiteSpace(relative) || Path.IsPathRooted(relative) || relative.Contains(':') ||
            !relative.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) return null;
        var path = Path.GetFullPath(relative, folder);
        if (!path.StartsWith(Path.TrimEndingDirectorySeparator(folder) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)
            || LocalDirectory(Path.GetDirectoryName(path)) == null || !File.Exists(path) ||
            File.GetAttributes(path).HasFlag(FileAttributes.ReparsePoint)) return null;
        return path;
    }

    private static string? LocalDirectory(string? input)
    {
        if (string.IsNullOrWhiteSpace(input) || !Path.IsPathFullyQualified(input) || input[1] != ':' || input.AsSpan(2).Contains(':')) return null;
        try
        {
            var full = Path.GetFullPath(input);
            var root = Path.GetPathRoot(full)!;
            if (new DriveInfo(root).DriveType != DriveType.Fixed) return null;
            var path = root;
            foreach (var part in full[root.Length..].Split('\\', StringSplitOptions.RemoveEmptyEntries))
            {
                path = Path.Combine(path, part);
                if (!Directory.Exists(path) || File.GetAttributes(path).HasFlag(FileAttributes.ReparsePoint)) return null;
            }
            return path;
        }
        catch (Exception ex) when (Unreadable(ex)) { return null; }
    }

    private static string? Read(string path)
    {
        if (LocalDirectory(Path.GetDirectoryName(path)) == null || !File.Exists(path) ||
            File.GetAttributes(path).HasFlag(FileAttributes.ReparsePoint)) return null;
        using var stream = File.OpenRead(path);
        if (stream.Length > MaxManifest) return null;
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    private static bool Unreadable(Exception ex) => ex is IOException or UnauthorizedAccessException or
        ArgumentException or NotSupportedException or System.Security.SecurityException or JsonException or XmlException;

    private static void TryRead(Action read)
    {
        try { read(); }
        catch (Exception ex) when (Unreadable(ex)) { }
    }
}
