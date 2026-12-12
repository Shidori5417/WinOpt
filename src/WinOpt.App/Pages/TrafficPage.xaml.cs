using System.Net.NetworkInformation;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Windows.Foundation;
using WinOpt.Core.Network;
using WinOpt.Core.Storage;

namespace WinOpt.App.Pages;

public sealed partial class TrafficPage : Page
{
    private NetworkInterface[] _adapters = [];
    private AdapterSnapshot? _snapshot;
    private CancellationTokenSource? _source;
    private TrafficHistory? _history;
    public TrafficPage() => InitializeComponent();
    protected override void OnNavigatedTo(NavigationEventArgs e) => Refresh();
    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        _source?.Cancel();
        _history = null;
    }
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
        _snapshot = null;
        _history = null;
        DrawCharts();
        Save.IsEnabled = false;
        Status.Text = Details.Text = Totals.Text = "";
        Down.Text = Up.Text = "—";
        if (_adapters.ElementAtOrDefault(Adapters.SelectedIndex) is not { } adapter) return;
        using var source = new CancellationTokenSource();
        _source = source;
        try
        {
            _snapshot = AdapterSnapshot.From(adapter);
            Details.Text = _snapshot.ToString();
            Save.IsEnabled = true;
            var history = _history = new TrafficHistory(Traffic.Read(adapter));
            using var timer = new PeriodicTimer(TimeSpan.FromSeconds(1));
            while (await timer.WaitForNextTickAsync(source.Token))
            {
                if (source.IsCancellationRequested) break;
                if (history.Add(Traffic.Read(adapter)) is { } rate)
                {
                    Down.Text = $"{rate.Down:N2} Mbit/sn";
                    Up.Text = $"{rate.Up:N2} Mbit/sn";
                }
                else Down.Text = Up.Text = "—";
                DrawCharts();
                Totals.Text = $"İzleme boyunca alınan {DiskCleanup.Size(history.Received)} • Gönderilen {DiskCleanup.Size(history.Sent)}";
            }
        }
        catch (OperationCanceledException) when (source.IsCancellationRequested) { }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { if (_source == source) _source = null; }
    }

    private void Chart_SizeChanged(object sender, SizeChangedEventArgs e) => DrawCharts();

    private void DrawCharts()
    {
        var down = new PointCollection();
        var up = new PointCollection();
        if (_history is { Rates.Count: > 0 } history)
        {
            var scale = history.Scale;
            int count = history.Rates.Count;
            ChartScale.Text = $"Son {count} ölçüm • Ortak ölçek 0–{scale:N2} Mbit/sn";
            DownPeak.Text = $"Oturum zirvesi  {history.Peak.Down:N2} Mbit/sn";
            UpPeak.Text = $"Oturum zirvesi  {history.Peak.Up:N2} Mbit/sn";
            int i = 0;
            foreach (var rate in history.Rates)
            {
                double x = count == 1 ? 1 : (double)i++ / (count - 1);
                Point Plot(Canvas chart, double speed) => new(
                    2 + Math.Max(0, chart.ActualWidth - 4) * x,
                    2 + Math.Max(0, chart.ActualHeight - 4) * (1 - speed / scale));
                down.Add(Plot(DownChart, rate.Down));
                up.Add(Plot(UpChart, rate.Up));
            }
        }
        else ChartScale.Text = DownPeak.Text = UpPeak.Text = "";
        DownLine.Points = down;
        UpLine.Points = up;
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
