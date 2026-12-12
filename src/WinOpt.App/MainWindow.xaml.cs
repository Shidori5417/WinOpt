using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using WinOpt.App.Pages;

namespace WinOpt.App;

public sealed partial class MainWindow : Window
{
    public MainWindow()
    {
        InitializeComponent();
        try
        {
            if (File.Exists(ThemePath) && Enum.TryParse<ElementTheme>(File.ReadAllText(ThemePath), out var theme) && Enum.IsDefined(theme))
                Shell.RequestedTheme = theme;
        }
        catch (Exception ex) { Services.Log(ex.Message); }
        Title = "WinOpt";
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "WinOpt.ico"));
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBar);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1280, 860));
        AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;

        var ctx = Services.Context;
        TitleInfo.Text = $"{typeof(App).Assembly.GetName().Version!.ToString(3)}   ·   Windows {ctx.BuildString}{(ctx.IsElevated ? "  ·  Yönetici" : "")}";
        AdminBar.IsOpen = !ctx.IsElevated;

        Nav.DisplayModeChanged += (_, _) => UpdatePageInset();
        Nav.Loaded += (_, _) => UpdatePageInset();
        // NavigationHistory already stores the four recent destinations by tag.
        // The shell has no back button and must not retain a second, unbounded stack.
        ContentFrame.IsNavigationStackEnabled = false;
        ContentFrame.CacheSize = 0;
        LoadNavigation();
        Nav.SelectedItem = Nav.MenuItems[0];
        AppWindow.Closing += (sender, args) =>
        {
            if (DriversPage.Installing)
            {
                args.Cancel = true;
                _ = ShowErrorAsync("Kurulum sürüyor", "Sürücü kurulumu tamamlanınca kapatabilirsiniz.");
                return;
            }
            if (!GameWatch.Active) return;
            args.Cancel = true;
            GameWatch.Stop();
            NavigateTo("frames");
            _ = ShowErrorAsync("Oturum sonlandırılıyor", "İzleme durunca geri alma sonucunu kontrol edip pencereyi tekrar kapatın.");
        };
        Shell.Loaded += CheckStartupAsync;
        Closed += (_, _) => Services.Log("Uygulama kapatıldı");
    }

    private async void CheckStartupAsync(object sender, RoutedEventArgs args)
    {
        Shell.Loaded -= CheckStartupAsync;
        try
        {
            var interrupted = await Task.Run(() =>
                Services.Engine.Journals.ListActive(WinOpt.Core.Platform.GameSession.Prefix).Any());
            if (interrupted && Shell.IsLoaded && !GameWatch.Active &&
                await ConfirmAsync("Yarım kalan oyun oturumu", "Geri yüklenmemiş oyun ayarları bulundu.", null, "Kayıtları incele"))
                NavigateTo("journals");
        }
        catch (Exception ex) { Services.Log(ex.Message); }

        await Services.CatalogsReady;
        if (Shell.IsLoaded && (!Services.Tweaks.Ok || !Services.Apps.Ok))
        {
            var errors = Services.Tweaks.Errors.Concat(Services.Apps.Errors).Take(10);
            await ShowErrorAsync("Katalog hatası", string.Join("\n", errors));
        }
    }

    /// <summary>Bir sonraki ayar sayfasinda secili gelecek ayar (ornegin Ag Testi onerisi).</summary>
    public string? PendingSelection { get; set; }

    private readonly Dictionary<string, (NavigationViewItem Item, NavigationViewItem? Group)> _destinations = new();
    private readonly List<string> _favorites = new();
    private static readonly string FavoritesPath = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "favorite-pages.txt");

    // In minimal mode the hamburger button floats over the frame.
    private void UpdatePageInset() =>
        ContentFrame.Margin = new Thickness(0, Nav.DisplayMode == NavigationViewDisplayMode.Minimal ? 44 : 0, 0, 0);

    private void LoadNavigation()
    {
        foreach (var item in Nav.MenuItems.Concat(Nav.FooterMenuItems).OfType<NavigationViewItem>())
        {
            if (item.Tag is string tag) _destinations.Add(tag, (item, null));
            foreach (var child in item.MenuItems.OfType<NavigationViewItem>())
                if (child.Tag is string key) _destinations.Add(key, (child, item));
        }
        try
        {
            if (File.Exists(FavoritesPath))
                _favorites.AddRange(File.ReadLines(FavoritesPath).Where(_destinations.ContainsKey).Distinct());
        }
        catch (Exception ex) { Services.Log(ex.Message); }
        RefreshFavorites();
    }

    private void RefreshFavorites()
    {
        FavoriteMenu.Items.Clear();
        if (_favorites.Count == 0)
            FavoriteMenu.Items.Add(new MenuFlyoutItem { Text = "Yıldızla bir sayfa ekleyin", IsEnabled = false });
        foreach (var tag in _favorites)
        {
            var entry = new MenuFlyoutItem { Text = _destinations[tag].Item.Content.ToString() };
            entry.Click += (_, _) => NavigateTo(tag);
            FavoriteMenu.Items.Add(entry);
        }
        UpdateFavoriteButton();
    }

    private void UpdateFavoriteButton()
    {
        var selected = Nav.SelectedItem as NavigationViewItem;
        var favorite = selected?.Tag is string tag && _favorites.Contains(tag);
        var label = $"{selected?.Content} • {(favorite ? "Favorilerden çıkar" : "Favorilere ekle")}";
        FavoriteIcon.Glyph = favorite ? "\uE735" : "\uE734";
        AutomationProperties.SetName(FavoriteButton, label);
        ToolTipService.SetToolTip(FavoriteButton, label);
    }

    private async void Favorite_Click(object sender, RoutedEventArgs e)
    {
        if (Nav.SelectedItem is not NavigationViewItem { Tag: string tag }) return;
        var updated = _favorites.ToList();
        if (!updated.Remove(tag)) updated.Add(tag);
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(FavoritesPath)!);
            File.WriteAllLines(FavoritesPath, updated);
            _favorites.Clear();
            _favorites.AddRange(updated);
            RefreshFavorites();
        }
        catch (Exception ex) { await ShowErrorAsync("Favoriler kaydedilemedi", ex.Message); }
    }

    public void NavigateTo(string tag, string? select = null)
    {
        if (!_destinations.TryGetValue(tag, out var destination)) return;
        PendingSelection = select;
        if (destination.Group != null && Nav.IsPaneOpen) destination.Group.IsExpanded = true;
        if (ReferenceEquals(destination.Item, Nav.SelectedItem))
        {
            if (select != null) OpenPage(tag);
        }
        else Nav.SelectedItem = destination.Item;
    }

    private static readonly string ThemePath = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "theme.txt");
    public ElementTheme Theme
    {
        get => Shell.RequestedTheme;
        set
        {
            Directory.CreateDirectory(Path.GetDirectoryName(ThemePath)!);
            File.WriteAllText(ThemePath, value.ToString());
            Shell.RequestedTheme = value;
        }
    }

    private sealed record Destination(string Title, string Tag, string? Selection = null)
    {
        public override string ToString() => Title;
    }

    private void Search_Invoked(Microsoft.UI.Xaml.Input.KeyboardAccelerator sender,
        Microsoft.UI.Xaml.Input.KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        Nav.IsPaneOpen = true;
        DispatcherQueue.TryEnqueue(() => Finder.Focus(FocusState.Keyboard));
    }

    private void Finder_Changed(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        var q = sender.Text.Trim();
        if (q.Length == 0) { sender.ItemsSource = null; return; }
        var pages = _destinations.Select(pair => new Destination(pair.Value.Item.Content.ToString()!, pair.Key));
        var tweaks = Services.Tweaks.AllTweaks.Select(t => new Destination(t.Title, "tweaks:" + t.CatalogId, t.Id));
        sender.ItemsSource = pages.Concat(tweaks).Where(x => x.Title.Contains(q, StringComparison.CurrentCultureIgnoreCase)
            || x.Title.Contains(q, StringComparison.OrdinalIgnoreCase) || (x.Selection ?? x.Tag).Contains(q, StringComparison.OrdinalIgnoreCase))
            .Take(12).ToArray();
    }

    private void Finder_Submitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        var target = args.ChosenSuggestion as Destination ?? (sender.ItemsSource as Destination[])?.FirstOrDefault();
        if (target == null) return;
        sender.Text = "";
        sender.ItemsSource = null;
        NavigateTo(target.Tag, target.Selection);
        if (Nav.DisplayMode != NavigationViewDisplayMode.Expanded) Nav.IsPaneOpen = false;
    }

    private void Nav_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is not NavigationViewItem { Tag: string tag }) return;
        UpdateFavoriteButton();
        OpenPage(tag);
    }

    private void OpenPage(string tag)
    {
        var (page, param) = tag switch
        {
            "overview" => (typeof(OverviewPage), (object?)null),
            "appearance" => (typeof(AppearancePage), null),
            "hardware" => (typeof(HardwarePage), null),
            "monitor" => (typeof(MonitorPage), null),
            "health" => (typeof(HealthPage), null),
            "security" => (typeof(SecurityPage), null),
            "uninstall" => (typeof(UninstallPage), null),
            "library" => (typeof(LibraryPage), null),
            "frames" => (typeof(FramesPage), null),
            "drivers" => (typeof(DriversPage), null),
            "traffic" => (typeof(TrafficPage), null),
            "quality" => (typeof(LabPage), tag),
            "lab" => (typeof(LabPage), PendingSelection),
            "smart" => (typeof(ProfilesPage), tag),
            "profiles" => (typeof(ProfilesPage), null),
            "recovery" => (typeof(RecoveryPage), null),
            "apps" => (typeof(AppsPage), null),
            "debloat" => (typeof(DebloatPage), null),
            "storage" => (typeof(StoragePage), null),
            "analysis" => (typeof(AnalysisPage), null),
            "startup" or "services" => (typeof(StartupPage), tag),
            "updates" => (typeof(UpdatesPage), null),
            "journals" => (typeof(JournalsPage), null),
            "bench" => (typeof(BenchmarkPage), null),
            _ when tag.StartsWith("tweaks:") => (typeof(TweaksPage), tag["tweaks:".Length..]),
            _ => (typeof(OverviewPage), null),
        };
        if (tag != "overview" && _destinations.TryGetValue(tag, out var destination))
            NavigationHistory.Record(tag, destination.Item.Content.ToString()!);
        ContentFrame.Navigate(page, param, new EntranceNavigationTransitionInfo());
    }

    private async void RestartElevated_Click(object sender, RoutedEventArgs e)
    {
        if (Services.Busy.CurrentCount == 0)
        {
            await ShowErrorAsync("İşlem sürüyor", "Devam eden işlem bitmeden yeniden başlatılamaz.");
            return;
        }
        if (Services.RestartElevated()) Close();
    }

    // ---------------------------------------------------------------- diyaloglar

    public XamlRoot Root => Content.XamlRoot;

    public async Task ShowErrorAsync(string title, string message)
    {
        if (Content?.XamlRoot is null) return;
        var d = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Title = title,
            Content = new ScrollViewer { Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true }, MaxHeight = 420 },
            CloseButtonText = "Tamam",
        };
        await ShowGuardedAsync(d);
    }

    private readonly SemaphoreSlim _dialogGate = new(1, 1);

    /// <summary>WinUI ayni anda tek ContentDialog'a izin verir; ikincisi istisna atar ve sureci dusurebilir.
    /// Acik bir diyalog varken gelen istek "Vazgec" (None) sayilir.</summary>
    private async Task<ContentDialogResult> ShowGuardedAsync(ContentDialog d)
    {
        if (!await _dialogGate.WaitAsync(0)) { Services.Log($"Diyalog atlandı (başka diyalog açık): {d.Title}"); return ContentDialogResult.None; }
        try { return await d.ShowAsync(); }
        catch (Exception ex) { Services.Log($"Diyalog gosterilemedi: {ex.Message}"); return ContentDialogResult.None; }
        finally { _dialogGate.Release(); }
    }

    /// <summary>Uc secenekli diyalog. Donus: Primary / Secondary / None (vazgec).</summary>
    public async Task<ContentDialogResult> ChooseAsync(string title, string message, string primary, string? secondary)
    {
        var d = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Title = title,
            Content = new ScrollViewer { MaxHeight = 360, Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap } },
            PrimaryButtonText = primary,
            SecondaryButtonText = secondary ?? "",
            CloseButtonText = "Vazgeç",
            DefaultButton = ContentDialogButton.Close,
        };
        return await ShowGuardedAsync(d);
    }

    /// <summary>Onay diyalogu: baslik, aciklama ve (istege bagli) madde listesi.</summary>
    public async Task<bool> ConfirmAsync(string title, string message, IEnumerable<string>? lines, string primary)
    {
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap });
        if (lines is not null)
        {
            var text = string.Join("\n", lines);
            panel.Children.Add(new ScrollViewer
            {
                MaxHeight = 320,
                Content = new TextBlock { Text = text, TextWrapping = TextWrapping.Wrap, FontFamily = new FontFamily("Cascadia Mono, Consolas"), FontSize = 12, IsTextSelectionEnabled = true },
            });
        }
        var d = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Title = title,
            Content = panel,
            PrimaryButtonText = primary,
            CloseButtonText = "Vazgeç",
            DefaultButton = ContentDialogButton.Close,
        };
        return await ShowGuardedAsync(d) == ContentDialogResult.Primary;
    }
}
