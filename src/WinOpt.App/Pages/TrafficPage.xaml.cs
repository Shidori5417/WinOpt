using System.Net.NetworkInformation;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Network;
using WinOpt.Core.Storage;

namespace WinOpt.App.Pages;

public sealed partial class TrafficPage : Page
{
    private NetworkInterface[] _adapters = [];
    private AdapterSnapshot? _snapshot;
    private CancellationTokenSource? _source;
    public TrafficPage() => InitializeComponent();
    protected override void OnNavigatedTo(NavigationEventArgs e) => Refresh();
    protected override void OnNavigatedFrom(NavigationEventArgs e) => _source?.Cancel();
    private void Refresh_Click(object sender, RoutedEventArgs e) => Refresh();
    private void Benchmark_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("bench");
    private void Network_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("tweaks:ag");

    private void Refresh()
    {
        try
        {
            var id = _adapters.ElementAtOrDefault(Adapters.SelectedIndex)?.Id;
            Adapters.SelectedIndex = -1;
            _adapters = NetworkInterface.GetAllNetworkInterfaces().Where(x => x.NetworkInterfaceType != NetworkInterfaceType.Loopback)
                .OrderByDescending(x => x.OperationalStatus == OperationalStatus.Up).ThenBy(x => x.Name).ToArray();
            Adapters.ItemsSource = _adapters.Select(x => x.Name).ToArray();
            if (_adapters.Length > 0) Adapters.SelectedIndex = Math.Max(0, Array.FindIndex(_adapters, x => x.Id == id));
            else { Status.Text = "Bağdaştırıcı bulunamadı."; Save.IsEnabled = false; }
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }

    private async void Adapter_Changed(object sender, SelectionChangedEventArgs e)
    {
        _source?.Cancel();
        Save.IsEnabled = false;
        Status.Text = Down.Text = Up.Text = Details.Text = Totals.Text = "";
        if (_adapters.ElementAtOrDefault(Adapters.SelectedIndex) is not { } adapter) return;
        using var source = new CancellationTokenSource();
        _source = source;
        try
        {
            _snapshot = AdapterSnapshot.From(adapter);
            Details.Text = _snapshot.ToString();
            Save.IsEnabled = true;
            var first = Traffic.Read(adapter);
            var last = first;
            using var timer = new PeriodicTimer(TimeSpan.FromSeconds(1));
            while (await timer.WaitForNextTickAsync(source.Token))
            {
                if (source.IsCancellationRequested) break;
                var now = Traffic.Read(adapter);
                if (now.Rate(last) is { } rate)
                {
                    Down.Text = $"{rate.Down:N2} Mbit/sn";
                    Up.Text = $"{rate.Up:N2} Mbit/sn";
                }
                else { first = now; Down.Text = Up.Text = "—"; }
                Totals.Text = $"İzleme boyunca alınan {DiskCleanup.Size(now.Received - first.Received)} • Gönderilen {DiskCleanup.Size(now.Sent - first.Sent)}";
                last = now;
            }
        }
        catch (OperationCanceledException) when (source.IsCancellationRequested) { }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { if (_source == source) _source = null; }
    }

    private async void Save_Click(object sender, RoutedEventArgs e)
    {
        if (_snapshot is not { } current) return;
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FileSavePicker(App.Window!.AppWindow.Id) { SuggestedFileName = "WinOpt-network" };
            picker.FileTypeChoices.Add("JSON", new List<string> { ".json" });
            var target = await picker.PickSaveFileAsync();
            if (target == null) return;
            await File.WriteAllTextAsync(target.Path, JsonSerializer.Serialize(current, new JsonSerializerOptions { WriteIndented = true }));
            Status.Text = "Yapılandırma kaydedildi.";
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }
}
