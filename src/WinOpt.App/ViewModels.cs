using System.ComponentModel;
using System.Runtime.CompilerServices;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using WinOpt.Core.Apps;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using Windows.UI;

namespace WinOpt.App;

public abstract class Observable : INotifyPropertyChanged
{
    public event PropertyChangedEventHandler? PropertyChanged;
    protected void Raise([CallerMemberName] string? name = null) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
    protected bool Set<T>(ref T field, T value, [CallerMemberName] string? name = null)
    {
        if (EqualityComparer<T>.Default.Equals(field, value)) return false;
        field = value; Raise(name); return true;
    }
}

/// <summary>Gruplu ListView icin: Key = grup basligi.</summary>
public sealed class Group<T> : List<T>
{
    public Group(string key, IEnumerable<T> items) : base(items) => Key = key;
    public string Key { get; }
}

public static class Badges
{
    public static Brush Brush(byte r, byte g, byte b) => new SolidColorBrush(Color.FromArgb(255, r, g, b));
    public static readonly Color Green = Color.FromArgb(255, 15, 123, 15);
    public static readonly Color Amber = Color.FromArgb(255, 157, 93, 0);
    public static readonly Color Red = Color.FromArgb(255, 196, 43, 28);
    public static readonly Color Gray = Color.FromArgb(255, 110, 110, 110);
    public static readonly Color Blue = Color.FromArgb(255, 0, 95, 184);
    public static Brush Of(Color c) => new SolidColorBrush(c);
}

public sealed class TweakItem : Observable
{
    public TweakItem(TweakDef def) => Def = def;
    public TweakDef Def { get; }

    public string Title => Def.Title;
    public string Description => Def.Description ?? "";
    public Visibility DescriptionVisibility => string.IsNullOrWhiteSpace(Def.Description) ? Visibility.Collapsed : Visibility.Visible;
    public bool IsDefault => Def.Default;
    public Visibility DefaultVisibility => Def.Default ? Visibility.Visible : Visibility.Collapsed;
    public string Breaks => Def.Breaks ?? "";
    public Visibility BreaksVisibility => string.IsNullOrEmpty(Def.Breaks) ? Visibility.Collapsed : Visibility.Visible;

    public string RiskText => Def.Risk switch { "caution" => "Dikkat", "moderate" => "Orta", _ => "Güvenli" };
    public Brush RiskBrush => Badges.Of(Def.Risk switch { "caution" => Badges.Red, "moderate" => Badges.Amber, _ => Badges.Green });

    private bool _isSelected;
    public bool IsSelected { get => _isSelected; set => Set(ref _isSelected, value); }

    private TweakStatus? _status;
    public TweakStatus? Status
    {
        get => _status;
        set { if (Set(ref _status, value)) { Raise(nameof(StateText)); Raise(nameof(StateBrush)); Raise(nameof(Detail)); Raise(nameof(CanSelect)); } }
    }

    public bool CanSelect => Status?.State is not TweakState.NotApplicable;

    public string StateText => Status?.State switch
    {
        null => "…",
        TweakState.Applied => "Uygulanmış",
        TweakState.NotApplied => "Uygulanmamış",
        TweakState.Partial => "Kısmen",
        TweakState.NotApplicable => "Uygulanamaz",
        _ => "Hata",
    };

    public Brush StateBrush => Badges.Of(Status?.State switch
    {
        TweakState.Applied => Badges.Green,
        TweakState.NotApplied or TweakState.Partial => Badges.Amber,
        TweakState.Error => Badges.Red,
        _ => Badges.Gray,
    });

    /// <summary>Mevcut degerin kisa ozeti (tek eylemse deger, cok eylemse x/y).</summary>
    public string Detail
    {
        get
        {
            if (Status is null) return "";
            if (Status.State == TweakState.NotApplicable) return Status.Reason ?? "";
            if (Status.State == TweakState.Error) return Status.Reason ?? Status.Actions.FirstOrDefault(a => a.Error is not null)?.Error ?? "";
            var rel = Status.Actions.Where(a => a.Result?.State != DetectState.NotApplicable).ToList();
            if (rel.Count == 1) return $"Şu an: {rel[0].Result!.Current}";
            return $"{rel.Count(a => a.Result!.State == DetectState.Applied)}/{rel.Count} adım uygulanmış";
        }
    }
}

public sealed class AppItem : Observable
{
    public AppItem(AppDef def) => Def = def;
    public AppDef Def { get; }

    public string Name => Def.Name;
    public string Description => Def.Description ?? "";
    public string PackageText => Def.Winget ?? (Def.Msstore is not null ? $"Store: {Def.Msstore}" : "elle kurulum");
    public string Note => Def.Note ?? "";
    public Visibility NoteVisibility => Def.Note is null ? Visibility.Collapsed : Visibility.Visible;
    public Visibility StoreVisibility => Def.Winget is null && Def.Msstore is not null ? Visibility.Visible : Visibility.Collapsed;
    public Visibility ManualVisibility => Def.Package is null ? Visibility.Visible : Visibility.Collapsed;
    public Uri? Homepage => Uri.TryCreate(Def.Homepage, UriKind.Absolute, out var u) ? u : null;
    public Visibility HomepageVisibility => Homepage is null ? Visibility.Collapsed : Visibility.Visible;

    private bool _isSelected;
    public bool IsSelected { get => _isSelected; set => Set(ref _isSelected, value); }

    private string? _installedVersion;
    public string? InstalledVersion
    {
        get => _installedVersion;
        set { if (Set(ref _installedVersion, value)) { Raise(nameof(InstalledVisibility)); Raise(nameof(InstalledText)); } }
    }
    public Visibility InstalledVisibility => InstalledVersion is null ? Visibility.Collapsed : Visibility.Visible;
    public string InstalledText => InstalledVersion is { Length: > 0 } v ? $"Kurulu · {v}" : "Kurulu";
}

public sealed class UpgradeItem : Observable
{
    public UpgradeItem(UpgradeInfo info, AppDef? app) { Info = info; App = app; }
    public UpgradeInfo Info { get; }
    public AppDef? App { get; }
    public string Name => App?.Name ?? Info.Name;
    public string Id => Info.Id;
    public string Versions => $"{Info.Version}  →  {Info.Available}";
    public string Source => Info.Source.Length > 0 ? Info.Source : "kaynak belirsiz";
    public bool CanUpgrade => Info.Source.Length > 0;

    private bool _isSelected;
    public bool IsSelected { get => _isSelected; set => Set(ref _isSelected, value); }
}

public sealed class JournalItem
{
    public required string Path { get; init; }
    public required DateTimeOffset CreatedAt { get; init; }
    public required string Label { get; init; }
    public required int Count { get; init; }
    public required string Build { get; init; }
    public required string Preview { get; init; }
    public string Title => $"{CreatedAt:dd.MM.yyyy HH:mm}  ·  {Label}";
    public string Summary => $"{Count} değişiklik · Windows build {Build}";
}
