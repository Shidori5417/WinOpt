using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class OverviewPage : Page
{
    public OverviewPage()
    {
        InitializeComponent();
        AddLink("health", "Sistem sağlığı", "\uEB51");
        AddLink("monitor", "Canlı izleme", "\uE9D2");
        AddLink("lab", "Ölçüm merkezi", "\uE9D9");
        AddLink("recovery", "Kurtarma merkezi", "\uE777");
        AddLink("library", "Oyun kütüphanesi", "\uE8F1");
        AddLink("frames", "Oyun ölçümü", "\uE7FC");
        AddLink("quality", "Bağlantı kalitesi", "\uE701");
        AddLink("analysis", "Disk analizi", "\uEDA2");
    }

    private void AddLink(string tag, string label, string glyph)
    {
        var panel = new Grid { ColumnSpacing = 10 };
        panel.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        panel.ColumnDefinitions.Add(new ColumnDefinition());
        panel.Children.Add(new FontIcon { Glyph = glyph, Style = (Style)Resources["QuickIcon"] });
        var title = new TextBlock { Text = label, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center };
        Grid.SetColumn(title, 1);
        panel.Children.Add(title);
        var button = new Button { Content = panel, Tag = tag, Style = (Style)Resources["QuickLink"] };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, label);
        button.Click += Shortcut_Click;
        QuickLinks.Children.Add(button);
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        var ctx = Services.Context;
        OsText.Text = $"{Environment.OSVersion.VersionString}  (build {ctx.BuildString})";
        AdminText.Text = ctx.IsElevated ? "Yönetici" : "Standart kullanıcı (sistem ayarları için yönetici olarak yeniden başlatın)";

        foreach (var (tag, title) in NavigationHistory.Recent())
        {
            var shortcut = new Button
            {
                Content = new TextBlock { Text = title, TextTrimming = TextTrimming.CharacterEllipsis },
                Tag = tag, HorizontalAlignment = HorizontalAlignment.Stretch
            };
            ToolTipService.SetToolTip(shortcut, title);
            shortcut.Click += Shortcut_Click;
            RecentCards.Children.Add(shortcut);
        }
        if (RecentCards.Children.Count > 0) RecentSection.Visibility = Visibility.Visible;
        CPUDetail.Text = $"{Environment.ProcessorCount} mantıksal işlemci";
        _ = ReadMeters();
        try { await Services.CatalogsReady; }
        catch (Exception ex)
        {
            if (_cancel.IsCancellationRequested) return;
            AppsRing.IsActive = AuditRing.IsActive = false;
            InstalledText.Text = UpgradesText.Text = "—";
            CatalogText.Text = AuditError.Text = "Ayar ve uygulama katalogları yüklenemedi.";
            AuditError.Visibility = Visibility.Visible;
            Services.Log(ex.Message);
            return;
        }
        if (_cancel.IsCancellationRequested) return;
        CatalogText.Text = $"{Services.Tweaks.AllTweaks.Count()} ayar, {Services.Apps.Apps.Count} uygulama, {Services.Apps.Presets.Count} hazır paket";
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
            var total = drive.TotalSize;
            var free = drive.TotalFreeSpace;
            DiskBar.Value = (1 - (double)free / total) * 100;
            DiskText.Text = $"%{DiskBar.Value:N0}";
            DiskFree.Text = $"{free / 1073741824d:N1} GiB boş";
            DiskDetail.Text = $"{drive.Name.TrimEnd('\\')}  •  Toplam {total / 1073741824d:N1} GiB";
        }
        catch (Exception ex)
        {
            DiskText.Text = "—";
            DiskDetail.Text = "Disk okunamadı.";
            DiskBar.Visibility = Visibility.Collapsed;
            Services.Log(ex.Message);
        }
        try
        {
            await foreach (var sample in LiveMonitor.Samples(_cancel.Token))
            {
                if (_cancel.IsCancellationRequested) return;
                SampleTime.Text = $"Canlı kullanım  •  {sample.TakenAt:HH:mm:ss}";
                CPUChart.Add(sample.Cpu);
                CPUText.Text = $"%{sample.Cpu:N0}";
                var percent = sample.UsedGiB / sample.TotalGiB * 100;
                RAMChart.Add(percent);
                RAMText.Text = $"%{percent:N0}";
                RAMDetail.Text = $"{sample.UsedGiB:N1} / {sample.TotalGiB:N1} GiB";
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { SampleTime.Text = "Canlı ölçüm durdu."; Services.Log(ex.Message); }
    }

    private void Shortcut_Click(object sender, RoutedEventArgs e) =>
        App.Window!.NavigateTo((string)((Button)sender).Tag);
    private void Heading_Changed(object sender, SizeChangedEventArgs e)
    {
        var stack = e.NewSize.Width < 420;
        Grid.SetColumnSpan(TitlePanel, stack ? 2 : 1);
        Grid.SetRow(Analyze, stack ? 1 : 0);
        Grid.SetColumn(Analyze, stack ? 0 : 1);
        Grid.SetColumnSpan(Analyze, stack ? 2 : 1);
        Analyze.HorizontalAlignment = stack ? HorizontalAlignment.Stretch : HorizontalAlignment.Right;
    }

    private void Cards_Changed(object sender, SizeChangedEventArgs e) => LayoutCards((Grid)sender);
    private void LayoutCards(Grid grid)
    {
        var count = grid.Children.Count;
        if (count == 0) return;
        var width = grid.ActualWidth;
        int columns = grid == QuickLinks ? (width >= 790 ? 4 : width >= 380 ? 2 : 1)
            : grid == Metrics ? (width >= 745 ? 3 : 1)
            : grid == RecentCards && count == 4 ? (width >= 720 ? 4 : width >= 370 ? 2 : 1)
            : grid == CatalogCards ? (width >= 750 ? 3 : width >= 480 ? 2 : 1)
            : count == 2 ? (width >= 450 ? 2 : 1) : (width >= 570 ? 3 : 1);
        columns = Math.Min(columns, count);
        if (grid.ColumnDefinitions.Count == columns && grid.RowDefinitions.Count == (count + columns - 1) / columns) return;
        grid.ColumnDefinitions.Clear();
        grid.RowDefinitions.Clear();
        for (int c = 0; c < columns; c++) grid.ColumnDefinitions.Add(new ColumnDefinition());
        for (int i = 0; i < count; i++)
        {
            if (i % columns == 0) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow((FrameworkElement)grid.Children[i], i / columns);
            Grid.SetColumn((FrameworkElement)grid.Children[i], i % columns);
        }
    }

    private async Task AuditAsync()
    {
        try
        {
            var catalogs = Services.Tweaks.Catalogs;
            var results = await Task.Run(() => catalogs.Select(c => (Catalog: c, Statuses: Services.Engine.Audit(c.Tweaks))).ToList());
            if (_cancel.IsCancellationRequested) return;
            CatalogCards.Children.Clear();
            foreach (var (c, s) in results)
            {
                var groups = s.GroupBy(x => x.Tweak.ExclusiveGroup ?? x.Tweak.Id).ToArray();
                var applied = groups.Count(g => g.Any(x => x.State == TweakState.Applied));
                var errors = s.Count(x => x.State == TweakState.Error);
                var recommendedOpen = s.Count(x => x.Tweak.Default && x.State is TweakState.NotApplied or TweakState.Partial);
                var applicable = groups.Count(g => g.Any(x => x.State != TweakState.NotApplicable));

                var panel = new StackPanel { Spacing = 5 };
                var title = c.Id switch { "gaming" => "Oyun ayarları", "kisisellestirme" => "Kişiselleştirme", "guc" => "Güç yönetimi", _ => c.Title };
                panel.Children.Add(new TextBlock { Text = title, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
                panel.Children.Add(new ProgressBar { Maximum = Math.Max(1, applicable), Value = applied });
                var hint = errors > 0 ? $"{errors} okuma hatası" : recommendedOpen > 0 ? $"{recommendedOpen} öneri" : "İncele →";
                panel.Children.Add(new TextBlock
                {
                    Text = $"{applied}/{applicable} grup eşleşti   •   {hint}",
                    TextWrapping = TextWrapping.Wrap,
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
                btn.Click += Shortcut_Click;
                CatalogCards.Children.Add(btn);
            }
            LayoutCards(CatalogCards);
        }
        catch (Exception ex) { AuditError.Visibility = Visibility.Visible; Services.Log($"Genel bakis denetimi: {ex.Message}"); }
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
        finally
        {
            AppsRing.IsActive = false;
            if (InstalledText.Text == "…") InstalledText.Text = "—";
            if (UpgradesText.Text == "…") UpgradesText.Text = "—";
            if (UpgradesText.Text == "—") AppError.Visibility = Visibility.Visible;
        }
    }

    private void GoApps_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("apps");
    private void GoUpdates_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("updates");
}
