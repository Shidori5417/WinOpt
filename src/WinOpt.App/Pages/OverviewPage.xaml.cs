using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class OverviewPage : Page
{
    public OverviewPage() => InitializeComponent();

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        var ctx = Services.Context;
        OsText.Text = $"{Environment.OSVersion.VersionString}  (build {ctx.BuildString})";
        AdminText.Text = ctx.IsElevated ? "Yönetici" : "Standart kullanıcı (sistem ayarları için yönetici olarak yeniden başlatın)";
        CatalogText.Text = $"{Services.Tweaks.AllTweaks.Count()} ayar, {Services.Apps.Apps.Count} uygulama, {Services.Apps.Presets.Count} hazır paket";

        _ = ReadMeters();
        var audit = AuditAsync();
        var apps = AppsAsync();
        await Task.WhenAll(audit, apps);
    }

    private readonly CancellationTokenSource _cancel = new();
    protected override void OnNavigatedFrom(NavigationEventArgs e) => _cancel.Cancel();

    private async Task ReadMeters()
    {
        try
        {
            var drive = new DriveInfo(Path.GetPathRoot(Environment.SystemDirectory)!);
            DiskBar.Value = (1 - (double)drive.TotalFreeSpace / drive.TotalSize) * 100;
            DiskText.Text = $"%{DiskBar.Value:N0}";
            await foreach (var sample in LiveMonitor.Samples(_cancel.Token))
            {
                CPUBar.Value = sample.Cpu;
                CPUText.Text = $"%{sample.Cpu:N0}";
                RAMBar.Value = sample.UsedGiB / sample.TotalGiB * 100;
                RAMText.Text = $"%{RAMBar.Value:N0}";
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { Services.Log(ex.Message); }
    }

    private void Shortcut_Click(object sender, RoutedEventArgs e) =>
        App.Window!.NavigateTo((string)((Button)sender).Tag);
    private void Cards_Changed(object sender, SizeChangedEventArgs e) => LayoutCards();
    private void LayoutCards()
    {
        var columns = CatalogCards.ActualWidth >= 790 ? 3 : CatalogCards.ActualWidth >= 500 ? 2 : 1;
        CatalogCards.ColumnDefinitions.Clear();
        CatalogCards.RowDefinitions.Clear();
        for (int c = 0; c < columns; c++) CatalogCards.ColumnDefinitions.Add(new ColumnDefinition());
        for (int i = 0; i < CatalogCards.Children.Count; i++)
        {
            if (i % columns == 0) CatalogCards.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow((FrameworkElement)CatalogCards.Children[i], i / columns);
            Grid.SetColumn((FrameworkElement)CatalogCards.Children[i], i % columns);
        }
    }

    private async Task AuditAsync()
    {
        try
        {
            var catalogs = Services.Tweaks.Catalogs;
            var results = await Task.Run(() => catalogs.Select(c => (Catalog: c, Statuses: Services.Engine.Audit(c.Tweaks))).ToList());
            CatalogCards.Children.Clear();
            foreach (var (c, s) in results)
            {
                var groups = s.GroupBy(x => x.Tweak.ExclusiveGroup ?? x.Tweak.Id).ToArray();
                var applied = groups.Count(g => g.Any(x => x.State == TweakState.Applied));
                var errors = s.Count(x => x.State == TweakState.Error);
                var recommendedOpen = s.Count(x => x.Tweak.Default && x.State is TweakState.NotApplied or TweakState.Partial);
                var applicable = groups.Count(g => g.Any(x => x.State != TweakState.NotApplicable));

                var panel = new StackPanel { Spacing = 6 };
                panel.Children.Add(new TextBlock { Text = c.Title, TextTrimming = TextTrimming.CharacterEllipsis, Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] });
                panel.Children.Add(new ProgressBar { Maximum = Math.Max(1, applicable), Value = applied });
                panel.Children.Add(new TextBlock { Text = $"{applied}/{applicable} grup eşleşti", Opacity = 0.8 });
                panel.Children.Add(new TextBlock
                {
                    Text = errors > 0 ? $"{errors} ayar okunamadı" : recommendedOpen > 0 ? $"{recommendedOpen} öneri bekliyor" : "İncele →",
                    FontSize = 12,
                    Opacity = 0.7,
                });
                var btn = new Button
                {
                    Content = panel,
                    Padding = new Thickness(16, 12, 16, 12),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    VerticalAlignment = VerticalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Stretch,
                    Tag = "tweaks:" + c.Id,
                };
                btn.Click += (_, _) => App.Window!.NavigateTo((string)btn.Tag);
                CatalogCards.Children.Add(btn);
            }
            LayoutCards();
        }
        catch (Exception ex) { Services.Log($"Genel bakis denetimi: {ex.Message}"); }
        finally { AuditRing.IsActive = false; }
    }

    private async Task AppsAsync()
    {
        try
        {
            var winget = Services.Winget;
            if (winget is null) { WingetText.Text = "bulunamadı - Microsoft Store'dan 'Uygulama Yükleyicisi'ni kurun"; return; }
            WingetText.Text = "WinGet " + (await Services.WingetVersion.Get() ?? "sürüm okunamadı");
            if (_cancel.IsCancellationRequested) return;
            var installed = await Services.GetInstalledAsync();
            InstalledText.Text = Services.Apps.Apps.Count(a => a.Package is { } p && installed.ContainsKey(p.Id)).ToString();
            if (_cancel.IsCancellationRequested) return;
            var ups = await Services.Upgrades.Get();
            UpgradesText.Text = ups.Count.ToString();
        }
        catch (Exception ex)
        {
            WingetText.Text = $"hata: {ex.Message}";
        }
        finally { AppsRing.IsActive = false; }
    }

    private void GoApps_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("apps");
    private void GoUpdates_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("updates");
}
