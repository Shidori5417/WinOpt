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
        Temperatures.Text = "İlk ölçüm bekleniyor…";
        SensorHelp.Visibility = Visibility.Collapsed;
        var reader = new CpuSensors();
        Task<(SensorSample Sample, string? CpuHint)>? pending = Task.Run(reader.Read);
        int tick = 0;
        try
        {
            await foreach (var sample in LiveMonitor.Samples(source.Token))
            {
                if (source.IsCancellationRequested) return;
                if (pending?.IsCompleted == true)
                {
                    var (sensors, hint) = await pending;
                    pending = null;
                    _gpu.Add(sensors.Gpu);
                    Temperatures.Text = $"CPU  {Temperature(sensors.CpuTemperature)}     GPU  {Temperature(sensors.GpuTemperature)}";
                    if (sensors.GpuTemperature == null)
                        hint = (hint + " GPU sıcaklığı için sürücü veya WMI sensörü gerekiyor.").Trim();
                    SensorHelp.Visibility = hint == null ? Visibility.Collapsed : Visibility.Visible;
                    SensorHelp.Text = hint ?? "";
                }
                if (++tick % 3 == 0) pending ??= Task.Run(reader.Read);
                _cpu.Add(sample.Cpu);
                _ram.Add(100 * sample.UsedGiB / sample.TotalGiB, $"{sample.UsedGiB:N1} / {sample.TotalGiB:N1} GiB");
                Summary.Text = $"{sample.TakenAt:T} • Son 60 ölçüm • CPU ve RAM yaklaşık 1 saniyede, GPU yaklaşık 3 saniyede yenilenir.";
            }
        }
        catch (OperationCanceledException) when (source.IsCancellationRequested) { }
        catch (Exception ex) { if (_source == source) { Summary.Text = ex.Message; Stop(); } }
        finally
        {
            if (pending != null)
            {
                try { await pending.ConfigureAwait(false); }
                catch (Exception ex) { Services.Log(ex.Message); }
            }
            await Task.Run(reader.Dispose);
        }
    }
}
