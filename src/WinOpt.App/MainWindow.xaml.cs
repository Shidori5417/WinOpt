using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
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
        TitleInfo.Text = $"Windows build {ctx.BuildString}{(ctx.IsElevated ? "  ·  Yönetici" : "")}";
        AdminBar.IsOpen = !ctx.IsElevated;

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
        try
        {
            if (Services.Engine.Journals.ListActive(WinOpt.Core.Platform.GameSession.Prefix).Any())
                DispatcherQueue.TryEnqueue(async () =>
                {
                    if (await ConfirmAsync("Yarım kalan oyun oturumu", "Geri yüklenmemiş oyun ayarları bulundu.", null, "Kayıtları incele"))
                        NavigateTo("journals");
                });
        }
        catch (Exception ex) { Services.Log(ex.Message); }
        Closed += (_, _) => Services.Log("Uygulama kapatıldı");

        if (!Services.Tweaks.Ok || !Services.Apps.Ok)
        {
            var errors = Services.Tweaks.Errors.Concat(Services.Apps.Errors).Take(10);
            DispatcherQueue.TryEnqueue(async () => await ShowErrorAsync("Katalog hatası", string.Join("\n", errors)));
        }
    }

    /// <summary>Bir sonraki ayar sayfasinda secili gelecek ayar (ornegin Ag Testi onerisi).</summary>
    public string? PendingSelection { get; set; }

    public void NavigateTo(string tag, string? select = null)
    {
        PendingSelection = select;
        var item = Nav.MenuItems.Concat(Nav.FooterMenuItems).OfType<NavigationViewItem>().FirstOrDefault(i => (string)i.Tag == tag);
        if (item != null && ReferenceEquals(item, Nav.SelectedItem) && select != null) OpenPage(tag);
        else if (item is not null) Nav.SelectedItem = item;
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

    private void Finder_Changed(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
        var q = sender.Text.Trim();
        if (q.Length == 0) { sender.ItemsSource = null; return; }
        var pages = Nav.MenuItems.Concat(Nav.FooterMenuItems).OfType<NavigationViewItem>()
            .Select(i => new Destination(i.Content.ToString()!, (string)i.Tag));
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
            "frames" => (typeof(FramesPage), null),
            "drivers" => (typeof(DriversPage), null),
            "traffic" => (typeof(TrafficPage), null),
            "lab" => (typeof(LabPage), null),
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
