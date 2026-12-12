using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Engine;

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

        var audit = AuditAsync();
        var apps = AppsAsync();
        await Task.WhenAll(audit, apps);
    }

    private async Task AuditAsync()
    {
        try
        {
            var catalogs = Services.Tweaks.Catalogs;
            var results = await Task.Run(() => catalogs.Select(c => (Catalog: c, Statuses: Services.Engine.Audit(c.Tweaks))).ToList());
            CatalogCards.Items.Clear();
            foreach (var (c, s) in results)
            {
                var applied = s.Count(x => x.State == TweakState.Applied);
                var open = s.Count(x => x.State is TweakState.NotApplied or TweakState.Partial);
                var recommendedOpen = s.Count(x => x.Tweak.Default && x.State is TweakState.NotApplied or TweakState.Partial);
                var applicable = s.Count(x => x.State != TweakState.NotApplicable);

                var panel = new StackPanel { Spacing = 6 };
                panel.Children.Add(new TextBlock { Text = c.Title, TextTrimming = TextTrimming.CharacterEllipsis, Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] });
                panel.Children.Add(new ProgressBar { Maximum = Math.Max(1, applicable), Value = applied, Width = 260 });
                panel.Children.Add(new TextBlock { Text = $"{applied}/{applicable} uygulanmış", Opacity = 0.8 });
                panel.Children.Add(new TextBlock
                {
                    Text = recommendedOpen > 0 ? $"{recommendedOpen} önerilen ayar açık" : "Önerilen ayarların hepsi uygulanmış",
                    FontSize = 12,
                    Opacity = 0.7,
                });
                var btn = new Button
                {
                    Content = panel,
                    Padding = new Thickness(16, 12, 16, 12),
                    Width = 300,
                    VerticalAlignment = VerticalAlignment.Stretch,
                    HorizontalContentAlignment = HorizontalAlignment.Left,
                    Tag = "tweaks:" + c.Id,
                };
                btn.Click += (_, _) => App.Window!.NavigateTo((string)btn.Tag);
                CatalogCards.Items.Add(btn);
            }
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
            WingetText.Text = await Task.Run(() => winget.Version()) ?? "sürüm okunamadı";
            var installed = await Services.GetInstalledAsync();
            InstalledText.Text = Services.Apps.Apps.Count(a => a.Package is { } p && installed.ContainsKey(p.Id)).ToString();
            var ups = await Task.Run(() => winget.GetUpgrades());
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
