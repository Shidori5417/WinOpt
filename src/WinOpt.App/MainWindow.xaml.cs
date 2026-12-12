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
        Title = "WinOpt";
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBar);
        SystemBackdrop = new MicaBackdrop();
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1280, 860));
        AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;

        var ctx = Services.Context;
        TitleInfo.Text = $"Windows build {ctx.BuildString}{(ctx.IsElevated ? "  ·  Yönetici" : "")}";
        AdminBar.IsOpen = !ctx.IsElevated;

        Nav.SelectedItem = Nav.MenuItems[0];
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
        if (item is not null) Nav.SelectedItem = item;
    }

    private void Nav_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is not NavigationViewItem { Tag: string tag }) return;
        var (page, param) = tag switch
        {
            "overview" => (typeof(OverviewPage), (object?)null),
            "hardware" => (typeof(HardwarePage), null),
            "monitor" => (typeof(MonitorPage), null),
            "health" => (typeof(HealthPage), null),
            "security" => (typeof(SecurityPage), null),
            "uninstall" => (typeof(UninstallPage), null),
            "frames" => (typeof(FramesPage), null),
            "drivers" => (typeof(DriversPage), null),
            "traffic" => (typeof(TrafficPage), null),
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
