using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace WinOpt.Core.Catalog;

/// <summary>Bir katalog dosyasi (ornegin catalogs/gizlilik.json).</summary>
public sealed class CatalogFile
{
    public string Id { get; set; } = "";
    public string Title { get; set; } = "";
    public int Version { get; set; } = 1;
    public string? Description { get; set; }
    public List<TweakDef> Tweaks { get; set; } = new();

    [JsonIgnore] public string SourcePath { get; set; } = "";
}

/// <summary>
/// Bir ayar (tweak). Bir veya daha fazla eylemden olusur; hepsi uygulandiginda ayar "uygulanmis" sayilir.
/// </summary>
public sealed class TweakDef
{
    public string Id { get; set; } = "";
    public string Category { get; set; } = "";
    public string Title { get; set; } = "";
    public string? Description { get; set; }

    /// <summary>safe | moderate | caution</summary>
    public string Risk { get; set; } = "safe";

    [JsonIgnore]
    public string ReviewLabel => (Risk switch { "safe" => "Düşük risk", "moderate" => "Orta risk", _ => "Dikkat" }) +
        " • Değişiklik Geri Al’a kaydedilir" + (string.IsNullOrWhiteSpace(Breaks) ? "" : $" • {Breaks}");

    /// <summary>Secim yapilmadan "apply" calistirildiginda uygulanir mi?</summary>
    public bool Default { get; set; }

    /// <summary>none | broadcast | explorer | signout | reboot | mouse | adapter</summary>
    public string Refresh { get; set; } = "none";

    /// <summary>Ayni gruptaki ayarlar birlikte secilemez (ornegin numlock.on / numlock.off).</summary>
    public string? ExclusiveGroup { get; set; }

    /// <summary>Kosullar: hasWirelessAdapter | hasPhysicalAdapter</summary>
    public List<string>? Conditions { get; set; }

    public int? MinBuild { get; set; }

    /// <summary>Kullaniciya gosterilecek yan etki / uyari (ornegin "Phone Link calismaz").</summary>
    public string? Breaks { get; set; }

    public List<JsonObject> Actions { get; set; } = new();

    [JsonIgnore] public string CatalogId { get; set; } = "";
}

public static class CatalogJson
{
    public static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        ReadCommentHandling = JsonCommentHandling.Skip,
        AllowTrailingCommas = true,
        WriteIndented = true,
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };
}
