using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.App.Controls;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class MonitorPage : Page
{
    private sealed class Chart
    {
        private readonly TextBlock _title = new() { FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        private readonly Sparkline _area = new() { Height = 86 };
        private readonly string _label;

        public Chart(StackPanel stack, string label, Style style)
        {
            _label = label;
            _title.Text = label + " • Ölçülüyor…";
            _area.Style = style;
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_area, label);
            var content = new StackPanel { Spacing = 6 };
            content.Children.Add(_title);
            content.Children.Add(_area);
            stack.Children.Add(new Border { Style = (Style)Application.Current.Resources["Card"], Child = content });
        }

        public void Add(double? value, string suffix = "")
        {
            _title.Text = value is double n ? $"{_label}   %{n:N1}   {suffix}" : _label + " • Sayaç kullanılamıyor";
            if (value == null) _area.Clear();
            else _area.Add(value.Value);
        }
    }

    private readonly Chart _cpu, _ram, _gpu;
    private CancellationTokenSource? _source;
    private Task<SensorSample>? _sensors;

    public MonitorPage()
    {
        InitializeComponent();
        _cpu = new(Charts, "İşlemci", (Style)Resources["CpuTrend"]);
        _ram = new(Charts, "Bellek", (Style)Resources["MemoryTrend"]);
        _gpu = new(Charts, "Ekran kartı", (Style)Resources["GpuTrend"]);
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

    private static string Temperature(double? t) => t.HasValue ? $"{t:N1} °C" : "Sensör okunamadı";

    private async void Start()
    {
        using var source = new CancellationTokenSource();
        _source = source;
        Toggle.Content = "Duraklat";
        Summary.Text = "İlk ölçüm bekleniyor…";
        int tick = 0;
        try
        {
            _sensors ??= Task.Run(LiveMonitor.Sensors);
            await foreach (var sample in LiveMonitor.Samples(source.Token))
            {
                if (source.IsCancellationRequested) return;
                if (_sensors?.IsCompleted == true)
                {
                    var sensors = _sensors.IsCompletedSuccessfully ? _sensors.Result : null;
                    _gpu.Add(sensors?.Gpu);
                    _sensors = null;
                    Temperatures.Text = $"CPU  {Temperature(sensors?.CpuTemperature)}     GPU  {Temperature(sensors?.GpuTemperature)}";
                    SensorHelp.Visibility = sensors is { CpuTemperature: not null, GpuTemperature: not null }
                        ? Visibility.Collapsed : Visibility.Visible;
                    SensorHelp.Text = "Eksik ölçümler için LibreHardwareMonitor veya OpenHardwareMonitor WMI sensörlerini kontrol edin. GPU sıcaklığı desteklenen sürücülerden de okunur.";
                }
                if (++tick % 3 == 0) _sensors ??= Task.Run(LiveMonitor.Sensors);
                _cpu.Add(sample.Cpu);
                _ram.Add(100 * sample.UsedGiB / sample.TotalGiB, $"{sample.UsedGiB:N1} / {sample.TotalGiB:N1} GiB");
                Summary.Text = $"{sample.TakenAt:T} • Son 60 ölçüm • CPU ve RAM yaklaşık 1 saniyede, GPU yaklaşık 3 saniyede yenilenir.";
            }
        }
        catch (OperationCanceledException) when (source.IsCancellationRequested) { }
        catch (Exception ex) { if (_source == source) { Summary.Text = ex.Message; Stop(); } }
    }
}
