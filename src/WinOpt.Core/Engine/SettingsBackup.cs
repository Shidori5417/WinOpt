using System.Text.Json;
using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;
using WinOpt.Core.Handlers;

namespace WinOpt.Core.Engine;

public sealed record SettingsImage(DateTimeOffset Time, Dictionary<string, JsonNode> Values)
{
    public override string ToString() => $"{Time.LocalDateTime:dd.MM.yyyy HH:mm:ss} • {Values.Count} kullanıcı ayarı";
}

public sealed class SettingsBackup
{
    private readonly SystemContext _context;
    private readonly string _folder;
    private readonly RegistryHandler _handler = new();
    private readonly Dictionary<string, ActionInstance> _entries = new(StringComparer.OrdinalIgnoreCase);

    public SettingsBackup(IEnumerable<TweakDef> catalog, SystemContext context, string? folder = null)
    {
        _folder = folder ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "Settings");
        _context = context;
        foreach (var tweak in catalog)
        {
            for (var i = 0; i < tweak.Actions.Count; i++)
            {
                var a = tweak.Actions[i];
                if (J.Str(a, "type") != "registry" || a.ContainsKey("forEach") ||
                    J.Str(a, "path")?.StartsWith(@"HKCU\", StringComparison.OrdinalIgnoreCase) != true) continue;
                var instance = _handler.Expand(tweak, i, a, context).Single();
                instance.Action.Remove("removeKeyOnRevert");
                _entries.TryAdd(instance.Label, instance);
            }
        }
    }

    private JsonNode Current(ActionInstance entry) => _handler.Detect(entry, _context).Before ??
        throw new InvalidOperationException("Ayar okunamadı.");

    public SettingsImage Save()
    {
        var snapshot = new SettingsImage(DateTimeOffset.Now, _entries.ToDictionary(x => x.Key, x => Current(x.Value)));
        if (snapshot.Values.Count == 0) throw new InvalidOperationException("Yedeklenecek ayar yok.");
        Directory.CreateDirectory(_folder);
        var file = Path.Combine(_folder, $"{Guid.NewGuid():N}.json");
        File.WriteAllText(file + ".tmp", JsonSerializer.Serialize(snapshot));
        File.Move(file + ".tmp", file);
        return snapshot;
    }

    public SettingsImage[] Read()
    {
        if (!Directory.Exists(_folder)) return [];
        var images = new List<SettingsImage>();
        foreach (var file in Directory.EnumerateFiles(_folder, "*.json"))
        {
            try
            {
                var image = JsonSerializer.Deserialize<SettingsImage>(File.ReadAllText(file));
                if (image is { Values.Count: > 0 } && image.Time != default) images.Add(image);
            }
            catch (JsonException) { }
        }
        return images.OrderByDescending(x => x.Time).ToArray();
    }

    private static bool Same(JsonNode a, JsonNode b) =>
        !J.Bool(a, "exists", false) && !J.Bool(b, "exists", false) || JsonNode.DeepEquals(a, b);

    public string[] Diff(SettingsImage image)
    {
        var changes = new List<string>();
        foreach (var (label, value) in image.Values)
        {
            if (!_entries.TryGetValue(label, out var entry) || value is not JsonObject || value["exists"] == null)
                throw new InvalidDataException("Yedek mevcut katalogla uyumlu değil.");
            if (!Same(Current(entry), value)) changes.Add(label);
        }
        return changes.ToArray();
    }

    public void Restore(SettingsImage image, string[] approved)
    {
        var changes = Diff(image);
        if (!changes.SequenceEqual(approved)) throw new InvalidOperationException("Ayarlar değişti. Yeniden inceleyin.");
        if (changes.Length == 0) return;
        Save();
        foreach (var label in changes)
        {
            var entry = _entries[label];
            var target = image.Values[label].DeepClone();
            target["keyExisted"] = true;
            _handler.Revert(entry.Action, target, _context);
            if (!Same(Current(entry), target)) throw new IOException($"Geri yükleme doğrulanamadı: {label}");
        }
    }
}
