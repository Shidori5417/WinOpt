using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class DriversPage : Page
{
    private DriverItem[] _all = [];
    public DriversPage() => InitializeComponent();
    protected override async void OnNavigatedTo(NavigationEventArgs e) => await ReadAsync();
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
