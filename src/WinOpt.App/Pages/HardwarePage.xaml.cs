using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Windows.ApplicationModel.DataTransfer;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class HardwarePage : Page
{
    private HardwareItem[] _rows = [];
    public HardwarePage() => InitializeComponent();
    protected override async void OnNavigatedTo(NavigationEventArgs e) => await ReadAsync();
    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ReadAsync();

    private async Task ReadAsync()
    {
        Refresh.IsEnabled = Copy.IsEnabled = false;
        Status.Text = "Donanım okunuyor…";
        try
        {
            _rows = await Task.Run(Hardware.Read);
            Rows.ItemsSource = _rows;
            Status.Text = $"Son tarama {DateTime.Now:T} • Seri numaraları ve cihaz kimlikleri toplanmaz.";
            Copy.IsEnabled = true;
        }
        catch (Exception ex) { Status.Text = "Tarama tamamlanamadı. " + ex.Message; }
        finally { Refresh.IsEnabled = true; }
    }

    private void Copy_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var data = new DataPackage();
            data.SetText(string.Join(Environment.NewLine, _rows.Select(x => x.ToString())));
            Clipboard.SetContent(data);
            Status.Text = "Sistem özeti panoya kopyalandı.";
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }
}
