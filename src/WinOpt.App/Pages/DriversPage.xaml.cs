using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class DriversPage : Page
{
    private DriverItem[] _all = [];
    public DriversPage() => InitializeComponent();
    private static readonly string Preference = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "scan-drivers");
    public static bool Installing { get; private set; }
    private static string _lastResult = "";
    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        AutoScan.IsChecked = File.Exists(Preference);
        UpdateText.Text = _lastResult;
        await ReadAsync();
        if (AutoScan.IsChecked == true && IsLoaded && !Installing) await FindAsync();
    }

    private void Auto_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(Preference)!);
            if (AutoScan.IsChecked == true) File.WriteAllText(Preference, "1");
            else File.Delete(Preference);
        }
        catch (Exception ex) { AutoScan.IsChecked = File.Exists(Preference); UpdateText.Text = ex.Message; }
    }

    private async void Find_Click(object sender, RoutedEventArgs e) => await FindAsync();
    private async Task FindAsync()
    {
        IsEnabled = false;
        Offers.ItemsSource = null;
        UpdateText.Text = "Windows Update sürücüleri aranıyor…";
        try
        {
            var offers = await Task.Run(() => DriverUpdates.Scan());
            Offers.ItemsSource = offers;
            UpdateText.Text = $"{offers.Length} sürücü teklifi. " + _lastResult;
        }
        catch (Exception ex) { UpdateText.Text = ex.Message; }
        finally { IsEnabled = true; }
    }

    private async void Install_Click(object sender, RoutedEventArgs e)
    {
        if (Offers.SelectedItem is not DriverOffer item) { UpdateText.Text = "Önce bir sürücü seçin."; return; }
        if (!item.Eligible) { UpdateText.Text = "Lisans veya etkileşim için İsteğe bağlı güncellemeler bağlantısını açın."; return; }
        if (!Services.Context.IsElevated) { UpdateText.Text = "Kurulum için WinOpt’u yönetici olarak açın."; return; }
        if (!await Services.Busy.WaitAsync(0)) { UpdateText.Text = "Başka bir işlem sürüyor."; return; }
        try
        {
            if (!await App.Window!.ConfirmAsync("Sürücüyü indir ve kur", item.Title,
                new[] { "Aygıt geçici olarak durabilir. Yeniden başlatma gerekebilir.",
                "Geri Al kapsamı dışındadır. Gerekirse önce mevcut paketi yedekleyin." }, "Kur")) return;
            Installing = true;
            IsEnabled = false;
            UpdateText.Text = _lastResult = "Seçim doğrulanıyor ve kuruluyor…";
            var reboot = await Task.Run(() => DriverUpdates.Install(item));
            Offers.ItemsSource = null;
            UpdateText.Text = _lastResult = item.Title + (reboot ? " kuruldu. Windows’u yeniden başlatın." : " kuruldu.");
            await ReadAsync();
        }
        catch (Exception ex) { UpdateText.Text = _lastResult = ex.Message; }
        finally { Installing = false; IsEnabled = true; Services.Busy.Release(); }
    }
    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ReadAsync();
    private void Only_Click(object sender, RoutedEventArgs e) => Filter();
    private void Search_Changed(object sender, TextChangedEventArgs e) => Filter();
    private async Task ReadAsync()
    {
        IsEnabled = false;
        Status.Text = "Sürücüler taranıyor…";
        try { _all = await Task.Run(Drivers.Read); Filter(); }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { IsEnabled = true; }
    }
    private void Filter()
    {
        Rows.SelectedIndex = -1;
        var visible = _all.Where(x => (Only.IsChecked != true || x.CanExport) &&
            x.ToString().Contains(Search.Text.Trim(), StringComparison.OrdinalIgnoreCase)).ToArray();
        Rows.ItemsSource = visible;
        Status.Text = $"{visible.Length} / {_all.Length} kayıt • {_all.Where(x => x.CanExport).Select(x => x.Inf).Distinct().Count()} farklı OEM paketi yedeklenebilir.";
    }
    private void Row_Changed(object sender, SelectionChangedEventArgs e)
    {
        Backup.IsEnabled = Rows.SelectedItem is DriverItem { CanExport: true };
        Note.Text = Rows.SelectedItem?.ToString() ?? "";
    }
    private async void Backup_Click(object sender, RoutedEventArgs e)
    {
        if (Rows.SelectedItem is not DriverItem { CanExport: true } item) return;
        if (!Services.Context.IsElevated) { Note.Text = "Yedekleme için yönetici olarak yeniden başlatın."; return; }
        if (!await Services.Busy.WaitAsync(0)) { Note.Text = "Başka bir işlem sürüyor."; return; }
        IsEnabled = false;
        try
        {
            var folder = await new Microsoft.Windows.Storage.Pickers.FolderPicker(App.Window!.AppWindow.Id).PickSingleFolderAsync();
            if (folder == null) return;
            Note.Text = "Sürücü dışa aktarılıyor…";
            var path = folder.Path;
            Note.Text = "Yedek doğrulandı • " + await Task.Run(() => Drivers.Export(item, path));
        }
        catch (Exception ex) { Note.Text = ex.Message; }
        finally { IsEnabled = true; Services.Busy.Release(); }
    }
}
