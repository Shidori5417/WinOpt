using System.Text.Json.Serialization;

namespace WinOpt.Core.Apps;

/// <summary>catalogs/apps/*.json dosyasi.</summary>
public sealed class AppCatalogFile
{
    public string Id { get; set; } = "";
    public string Title { get; set; } = "";
    public int Version { get; set; } = 1;
    public List<AppPreset> Presets { get; set; } = new();
    public List<AppDef> Apps { get; set; } = new();
}

public sealed class AppDef
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string Category { get; set; } = "";
    /// <summary>winget kaynagindaki paket kimligi (tercih edilen).</summary>
    public string? Winget { get; set; }
    /// <summary>Microsoft Store kimligi (12 karakter); winget yoksa kullanilir.</summary>
    public string? Msstore { get; set; }
    public string? Description { get; set; }
    public string? Homepage { get; set; }
    /// <summary>any (varsayilan) | machine | user</summary>
    public string? Scope { get; set; }
    /// <summary>Ayni gruptan yalnizca biri secilebilir (ornegin firefox / firefox-tr).</summary>
    public string? ExclusiveGroup { get; set; }
    /// <summary>Kullaniciya gosterilecek uyari (ticari lisans, yeniden baslatma vb.).</summary>
    public string? Note { get; set; }

    /// <summary>Kurulacak paket: once winget, yoksa msstore. Hicbiri yoksa elle kurulum gerekir.</summary>
    [JsonIgnore]
    public PackageRef? Package =>
        !string.IsNullOrWhiteSpace(Winget) ? new PackageRef(Winget!, PackageRef.WingetSource) :
        !string.IsNullOrWhiteSpace(Msstore) ? new PackageRef(Msstore!, PackageRef.StoreSource) : null;
}

public sealed class AppPreset
{
    public string Id { get; set; } = "";
    public string Title { get; set; } = "";
    public string? Description { get; set; }
    public List<string> Apps { get; set; } = new();
}

/// <summary>Bir winget paketi: kimlik + kaynak.</summary>
public sealed record PackageRef(string Id, string Source)
{
    public const string WingetSource = "winget";
    public const string StoreSource = "msstore";
    public override string ToString() => $"{Id} ({Source})";
}

/// <summary>Kurulu paket bilgisi (winget export'tan).</summary>
public sealed record InstalledPackage(string Id, string? Version, string? Source);

/// <summary>Guncellenebilir paket (winget list --upgrade-available tablosundan).</summary>
public sealed record UpgradeInfo(string Name, string Id, string Version, string Available, string Source);

/// <summary>Disa/ice aktarilan uygulama listesi. Katalog kimlikleri + katalogda olmayan winget paketleri.</summary>
public sealed class AppSetFile
{
    public const string CurrentFormat = "winopt-appset/1";
    public string Format { get; set; } = CurrentFormat;
    public DateTimeOffset CreatedAt { get; set; } = DateTimeOffset.Now;
    public List<string> Apps { get; set; } = new();
    public List<PackageRef> Packages { get; set; } = new();
}
