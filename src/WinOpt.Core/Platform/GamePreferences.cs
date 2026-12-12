using System.Text.Json;
using WinOpt.Core.Engine;

namespace WinOpt.Core.Platform;

public sealed record GamePreference(string Executable, string Title, OptimizationProfile Profile);

public static class GamePreferences
{
    private static readonly GamePreferenceStore Store = new(Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "game-profiles.json"));

    // Persist stable keys, never actions supplied by a local preferences file.
    internal static readonly Dictionary<string, OptimizationProfile> Allowed = new()
    {
        ["gaming"] = OptimizationProfiles.All[1],
        ["competitive"] = OptimizationProfiles.All[2]
    };

    public static OptimizationProfile[] Profiles => Allowed.Values.ToArray();
    public static string ValidateExecutable(string executable)
    {
        var path = GamePreferenceStore.Normalize(executable);
        if (!File.Exists(path)) throw new FileNotFoundException("Oyun dosyası bulunamadı.", path);
        if (path.Equals(Environment.ProcessPath, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("WinOpt yerine oyun dosyasını seçin.");
        return path;
    }

    public static GamePreference[] Load() => Store.Load();
    public static void Save(string executable, string title, OptimizationProfile profile) =>
        Store.Save(executable, title, profile);
    public static void Remove(string executable) => Store.Remove(executable);
}

internal sealed class GamePreferenceStore(string file)
{
    private sealed record Entry(string Executable, string Title, string Profile);
    private const int ByteLimit = 1024 * 1024;

    internal static string Normalize(string path)
    {
        if (string.IsNullOrWhiteSpace(path) || !Path.IsPathFullyQualified(path) ||
            !char.IsAsciiLetter(path[0]) || path[1] != ':' || path.AsSpan(2).Contains(':') ||
            path.IndexOfAny(Path.GetInvalidPathChars()) >= 0 ||
            !path.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ||
            string.IsNullOrWhiteSpace(Path.GetFileNameWithoutExtension(path)))
            throw new InvalidDataException("Yerel bir oyun .exe dosyası seçin.");
        return Path.GetFullPath(path);
    }

    private static string Name(string title)
    {
        if (string.IsNullOrWhiteSpace(title) || title.Length > 256 || title.Any(char.IsControl))
            throw new InvalidDataException("Geçerli bir oyun adı gerekli.");
        return title.Trim();
    }

    private Dictionary<string, Entry> Read()
    {
        var rows = new Dictionary<string, Entry>(StringComparer.OrdinalIgnoreCase);
        if (!File.Exists(file)) return rows;
        using var stream = File.OpenRead(file);
        if (stream.Length > ByteLimit) throw new InvalidDataException("Oyun profilleri dosyası çok büyük.");
        Entry?[]? entries;
        try { entries = JsonSerializer.Deserialize<Entry?[]>(stream); }
        catch (JsonException ex) { throw new InvalidDataException("Oyun profilleri okunamadı.", ex); }
        foreach (var entry in entries ?? throw new InvalidDataException("Oyun profilleri boş."))
        {
            if (entry?.Profile == null || !GamePreferences.Allowed.ContainsKey(entry.Profile))
                throw new InvalidDataException("Bilinmeyen oyun profili.");
            var path = Normalize(entry.Executable);
            rows[path] = new(path, Name(entry.Title), entry.Profile);
        }
        return rows;
    }

    public GamePreference[] Load() => Read().Values
        .Select(e => new GamePreference(e.Executable, e.Title, GamePreferences.Allowed[e.Profile]))
        .OrderBy(e => e.Title, StringComparer.CurrentCultureIgnoreCase).ToArray();

    public void Save(string executable, string title, OptimizationProfile profile)
    {
        var key = GamePreferences.Allowed.FirstOrDefault(p => p.Value == profile).Key
            ?? throw new InvalidDataException("Yalnızca oyun profilleri kaydedilebilir.");
        var path = GamePreferences.ValidateExecutable(executable);
        var entry = new Entry(path, Name(title), key);
        var rows = Read();
        rows[path] = entry;
        Write(rows.Values);
    }

    public void Remove(string executable)
    {
        var rows = Read();
        if (rows.Remove(Normalize(executable))) Write(rows.Values);
    }

    private void Write(IEnumerable<Entry> entries)
    {
        var bytes = JsonSerializer.SerializeToUtf8Bytes(entries);
        if (bytes.Length > ByteLimit) throw new InvalidDataException("Oyun profilleri dosyası çok büyük.");
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        var temp = file + "." + Guid.NewGuid().ToString("N");
        try
        {
            File.WriteAllBytes(temp, bytes);
            File.Move(temp, file, true);
        }
        finally { File.Delete(temp); }
    }
}
