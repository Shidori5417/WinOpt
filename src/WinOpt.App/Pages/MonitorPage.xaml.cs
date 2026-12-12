using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.UI;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class MonitorPage : Page
{
    private sealed class Chart
    {
        private readonly Queue<double> _points = new();
        private readonly TextBlock _title = new() { FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        private readonly Canvas _area = new() { Height = 86 };
        private readonly Polyline _line = new() { StrokeThickness = 2 };
        private readonly string _label;

        public Chart(StackPanel stack, string label, Color color)
        {
            _label = label;
            _title.Text = label + " • Ölçülüyor…";
            _line.Stroke = new SolidColorBrush(color);
            _area.Children.Add(_line);
            _area.SizeChanged += (_, _) => Draw();
            var content = new StackPanel { Spacing = 6 };
            content.Children.Add(_title);
            content.Children.Add(_area);
            stack.Children.Add(new Border { Style = (Style)Application.Current.Resources["Card"], Child = content });
        }

        public void Add(double? value, string suffix = "")
        {
            _title.Text = value is double n ? $"{_label}   %{n:N1}   {suffix}" : _label + " • Sayaç kullanılamıyor";
            if (value == null) _points.Clear();
            else _points.Enqueue(value.Value);
            if (_points.Count > 60) _points.Dequeue();
            Draw();
        }

        private void Draw()
        {
            var points = new PointCollection();
            int i = 60 - _points.Count;
            foreach (var v in _points)
                points.Add(new Point(i++ * _area.ActualWidth / 59, 84 - Math.Clamp(v, 0, 100) * .82));
            _line.Points = points;
        }
    }

    private readonly Chart _cpu, _ram, _gpu;
    private CancellationTokenSource? _source;
    private Task<SensorSample>? _sensors;

    public MonitorPage()
    {
        InitializeComponent();
        _cpu = new(Charts, "İşlemci", Color.FromArgb(255, 48, 150, 245));
        _ram = new(Charts, "Bellek", Color.FromArgb(255, 17, 167, 131));
        _gpu = new(Charts, "Ekran kartı", Color.FromArgb(255, 168, 109, 232));
    }

    protected override void OnNavigatedTo(NavigationEventArgs e) => Start();
    protected override void OnNavigatedFrom(NavigationEventArgs e) => Stop();
    private void Stop()
    {
        _source?.Cancel();
        _source = null;
        Toggle.Content = "Devam et";
    }

    private void Toggle_Click(object sender, RoutedEventArgs e)
    {
        if (_source == null) Start();
        else { Stop(); Summary.Text = "İzleme duraklatıldı."; }
    }

    private static string Temperature(double? t) => t.HasValue ? $"{t:N1} °C" : "Veri yok";

    private async void Start()
    {
        using var source = new CancellationTokenSource();
        _source = source;
        Toggle.Content = "Duraklat";
        Summary.Text = "İlk ölçüm bekleniyor…";
        SensorSample? sensors = null;
        int tick = 0;
        try
        {
            _sensors ??= Task.Run(LiveMonitor.Sensors);
            await foreach (var sample in LiveMonitor.Samples(source.Token))
            {
                if (source.IsCancellationRequested) return;
                if (_sensors?.IsCompleted == true)
                {
                    sensors = _sensors.IsCompletedSuccessfully ? _sensors.Result : null;
                    _sensors = null;
                    Temperatures.Text = $"En yüksek sensör sıcaklığı     CPU  {Temperature(sensors?.CpuTemperature)}     GPU  {Temperature(sensors?.GpuTemperature)}";
                }
                if (++tick % 3 == 0) _sensors ??= Task.Run(LiveMonitor.Sensors);
                _cpu.Add(sample.Cpu);
                _ram.Add(100 * sample.UsedGiB / sample.TotalGiB, $"{sample.UsedGiB:N1} / {sample.TotalGiB:N1} GiB");
                if (sensors != null || _sensors == null) _gpu.Add(sensors?.Gpu);
                Summary.Text = $"{sample.TakenAt:T} • Son 60 ölçüm • CPU ve RAM yaklaşık 1 saniyede, GPU yaklaşık 3 saniyede yenilenir.";
            }
        }
        catch (OperationCanceledException) when (source.IsCancellationRequested) { }
        catch (Exception ex) { if (_source == source) { Summary.Text = ex.Message; Stop(); } }
    }
}
