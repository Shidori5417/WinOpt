using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Apps;

namespace WinOpt.App.Pages;

public sealed partial class UninstallPage : Page
{
    private readonly InstalledApps _apps = new(Services.Winget);
    private InstalledApp[] _all = [];

    public UninstallPage()
    {
        InitializeComponent();
        Kind.ItemsSource = new[] { "Tümü", "Win32", "MSI", "Store" };
        Kind.SelectedIndex = 0;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e) => await ScanAsync();
    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ScanAsync();
    private void Sort_Click(object sender, RoutedEventArgs e) => Filter();
    private void Search_Changed(object sender, TextChangedEventArgs e) => Filter();
    private void Kind_Changed(object sender, SelectionChangedEventArgs e) => Filter();

    private async Task ScanAsync(string message = "")
    {
        IsEnabled = false;
        Status.Text = "Kurulu uygulamalar taranıyor…";
        try
        {
            _all = await Task.Run(_apps.ReadAsync);
            Filter();
            Status.Text = message + Status.Text;
        }
        catch (Exception ex) { Status.Text = message + ex.Message; }
        finally { IsEnabled = true; }
    }

    private void Filter()
    {
        var results = _all.Where(a => (Kind.SelectedIndex <= 0 || a.Kind == Kind.SelectedItem as string) &&
            $"{a.Name} {a.Publisher}".Contains(Search.Text.Trim(), StringComparison.CurrentCultureIgnoreCase));
        if (BySize.IsChecked == true) results = results.OrderByDescending(a => a.Bytes);
        Rows.SelectedIndex = -1;
        Rows.ItemsSource = results.ToArray();
        Status.Text = $"{Rows.Items.Count} / {_all.Length} uygulama • Boyutlar tahminidir.";
    }

    private void Row_Changed(object sender, SelectionChangedEventArgs e)
    {
        var row = Rows.SelectedItem as InstalledApp;
        Remove.IsEnabled = row?.Removable == true;
        Note.Text = row == null ? "" : row.Removable ? row.ToString() : "Korumalı veya desteklenmeyen uygulama.";
    }

    private async void Remove_Click(object sender, RoutedEventArgs e)
    {
        if (Rows.SelectedItem is not InstalledApp { Removable: true } row) return;
        if (!await Services.Busy.WaitAsync(0)) { Status.Text = "Başka bir işlem sürüyor."; return; }
        try
        {
            if (!await App.Window!.ConfirmAsync("Uygulamayı kaldır", row.Name,
                new[] { row.Details, row.Key, "Uygulama verileri silinebilir. Bu işlem Geri Al ile geri döndürülemez." }, "Kaldır")) return;
            IsEnabled = false;
            Status.Text = "Kaldırma ve doğrulama sürüyor…";
            Services.ClearPackages();
            await Task.Run(() => _apps.RemoveAsync(row));
            await ScanAsync($"{row.Name} kaldırıldı. ");
        }
        catch (Exception ex) { await App.Window!.ShowErrorAsync("Kaldırma tamamlanamadı", ex.Message); await ScanAsync(); }
        finally { IsEnabled = true; Services.Busy.Release(); }
    }
}
