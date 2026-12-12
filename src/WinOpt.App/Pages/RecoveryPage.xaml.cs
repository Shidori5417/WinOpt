using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using System.Diagnostics;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class RecoveryPage : Page
{
    private readonly SettingsBackup _backup = new(Services.Tweaks.AllTweaks, Services.Context);
    public RecoveryPage() => InitializeComponent();
    protected override void OnNavigatedTo(NavigationEventArgs e) => Load();
    private void Load()
    {
        try
        {
            var images = _backup.Read();
            Images.ItemsSource = images;
            Restore.IsEnabled = images.Length > 0;
            if (images.Length > 0) Images.SelectedIndex = 0;
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }

    private async Task UseAsync(Func<Task> action)
    {
        if (!await Services.Busy.WaitAsync(0)) { Status.Text = "Başka bir işlem sürüyor."; return; }
        IsEnabled = false;
        try { await action(); }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { IsEnabled = true; Services.Busy.Release(); Load(); }
    }

    private async void Save_Click(object sender, RoutedEventArgs e) => await UseAsync(async () =>
    {
        var image = await Task.Run(_backup.Save);
        Status.Text = $"Yedek oluşturuldu • {image}";
    });

    private async void Restore_Click(object sender, RoutedEventArgs e)
    {
        if (Images.SelectedItem is not SettingsImage image) return;
        await UseAsync(async () =>
        {
            var diff = await Task.Run(() => _backup.Diff(image));
            if (diff.Length == 0) { Status.Text = "Yedekle mevcut ayarlar aynı."; return; }
            if (!await App.Window!.ConfirmAsync("Ayarları geri yükle",
                $"{diff.Length} değer değişecek. Önce mevcut ayarlar otomatik olarak yedeklenecek.", diff, "Geri yükle")) return;
            await Task.Run(() => _backup.Restore(image, diff));
            Status.Text = "Ayarlar doğrulandı. Tüm değişiklikleri görmek için oturumu kapatıp açmanız gerekebilir.";
        });
    }

    private async void Point_Click(object sender, RoutedEventArgs e) => await UseAsync(async () =>
    {
        if (!Services.Context.IsElevated) { Status.Text = "Yönetici olarak yeniden başlatın."; return; }
        if (!await App.Window!.ConfirmAsync("Windows geri yükleme noktası",
            "Windows sürücüsünde sistem koruması etkinleştirilebilir. İşlem disk alanı kullanır.", null, "Oluştur")) return;
        Status.Text = "Oluşturuluyor…";
        Status.Text = (await Task.Run(() => RestorePoint.Create("WinOpt"))).Message;
    });

    private void Journal_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("journals");
    private void Wizard_Click(object sender, RoutedEventArgs e)
    {
        try { Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "rstrui.exe")) { UseShellExecute = true }); }
        catch (Exception ex) { Status.Text = ex.Message; }
    }
}
