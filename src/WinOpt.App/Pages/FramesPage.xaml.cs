using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using System.Diagnostics;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class FramesPage : Page
{
    private sealed record Target(int Id, string Name, DateTime Started)
    {
        public override string ToString() => $"{Name} • PID {Id}";
    }
    private readonly FrameReports _store = new();
    private FrameReport[] _reports = [];
    public FramesPage()
    {
        InitializeComponent();
        Profiles.ItemsSource = WinOpt.Core.Engine.OptimizationProfiles.All.Skip(1).Take(2).ToArray();
        Profiles.SelectedIndex = 0;
        Loaded += (_, _) => { GameWatch.Changed += UpdateSession; UpdateSession(); };
        Unloaded += (_, _) => GameWatch.Changed -= UpdateSession;
        try { LoadReports(_store.Read()); }
        catch (Exception ex) { Status.Text = "Geçmiş okunamadı. " + ex.Message; }
        Reload();
    }

    private void UpdateSession()
    {
        Session.Text = GameWatch.Status;
        Profiles.IsEnabled = Arm.IsEnabled = !GameWatch.Active;
        Finish.IsEnabled = GameWatch.Active;
    }
    private void Finish_Click(object sender, RoutedEventArgs e) => GameWatch.Stop();
    private async void Arm_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FileOpenPicker(App.Window!.AppWindow.Id);
            picker.FileTypeFilter.Add(".exe");
            var file = await picker.PickSingleFileAsync();
            if (file == null || Profiles.SelectedItem is not WinOpt.Core.Engine.OptimizationProfile profile) return;
            await GameWatch.ConfirmAndWatch(file.Path, profile);
        }
        catch (Exception ex) { Session.Text = ex.Message; }
    }

    private void Reload_Click(object sender, RoutedEventArgs e) => Reload();
    private void Reload()
    {
        var targets = new List<Target>();
        foreach (var p in Process.GetProcesses())
        {
            using (p)
            {
                try
                {
                    if (p.MainWindowHandle != IntPtr.Zero && p.Id != Environment.ProcessId)
                        targets.Add(new(p.Id, p.ProcessName, p.StartTime));
                }
                catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception) { }
            }
        }
        Targets.ItemsSource = targets.OrderBy(t => t.Name).ToArray();
    }

    private void LoadReports(FrameReport[] reports)
    {
        _reports = reports;
        History.ItemsSource = reports;
        History.IsEnabled = reports.Length > 0;
        History.SelectedIndex = reports.Length > 0 ? 0 : -1;
    }

    private void History_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (History.SelectedItem is not FrameReport current) { Results.Visibility = Visibility.Collapsed; return; }
        Results.Visibility = Visibility.Visible;
        Latest.Text = current.Metrics.Summary;
        Spikes.Text = current.SpikeSummary;
        ChartScale.Text = $"İlk kare → son kare • Dikey ölçek 0–{current.Metrics.Peaks.Max():N2} ms";
        Draw();
        var choices = _reports.Where(r => !ReferenceEquals(r, current) && current.Metrics.Matches(r.Metrics)).ToArray();
        Reference.ItemsSource = choices;
        Reference.IsEnabled = choices.Length > 0;
        Reference.SelectedIndex = choices.Length > 0 ? 0 : -1;
        UpdateComparison();
    }

    private void Reference_Changed(object sender, SelectionChangedEventArgs e) => UpdateComparison();
    private void UpdateComparison()
    {
        if (History.SelectedItem is FrameReport current && Reference.SelectedItem is FrameReport reference)
        {
            Baseline.Text = reference.Metrics.Summary;
            Delta.Text = "Seçili ölçüm − referans • " + current.Metrics.Compare(reference.Metrics);
        }
        else Baseline.Text = Delta.Text = "";
    }

    private void Plot_Changed(object sender, SizeChangedEventArgs e) => Draw();
    private void Draw()
    {
        if (History.SelectedItem is not FrameReport report || Plot.ActualWidth <= 4) return;
        var peaks = report.Metrics.Peaks;
        var max = peaks.Max();
        var points = new PointCollection();
        for (int i = 0; i < peaks.Length; i++)
            points.Add(new Point(2 + (Plot.ActualWidth - 4) * i / (peaks.Length - 1),
                2 + (Plot.Height - 4) * (1 - peaks[i] / max)));
        Curve.Points = points;
    }

    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        if (History.SelectedItem is not FrameReport current) return;
        try
        {
            var text = current.Describe(Reference.SelectedItem as FrameReport);
            var picker = new Microsoft.Windows.Storage.Pickers.FileSavePicker(App.Window!.AppWindow.Id)
                { SuggestedFileName = $"WinOpt-FPS-{current.Time:yyyyMMdd-HHmmss}" };
            picker.FileTypeChoices.Add("Metin", new List<string> { ".txt" });
            var file = await picker.PickSaveFileAsync();
            if (file == null) return;
            await File.WriteAllTextAsync(file.Path, text);
            Status.Text = "Ölçüm raporu kaydedildi.";
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }

    private async Task MeasureAsync(Func<Task<FrameMetrics>> read, bool imported = false)
    {
        IsEnabled = false;
        Status.Text = "Ölçüm hazırlanıyor…";
        try
        {
            var current = await Task.Run(read);
            var report = new FrameReport(DateTimeOffset.Now, imported, current);
            try
            {
                var saved = await Task.Run(() => _store.Add(report));
                LoadReports(saved);
                Status.Text = "Ölçüm tamamlandı.";
            }
            catch (Exception ex)
            {
                LoadReports(_reports.Prepend(report).Take(FrameReports.Capacity).ToArray());
                Status.Text = "Ölçüm tamamlandı ancak geçmiş kaydedilemedi. " + ex.Message;
            }
        }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { IsEnabled = true; }
    }

    private async void Capture_Click(object sender, RoutedEventArgs e)
    {
        if (Targets.SelectedItem is not Target target) { Status.Text = "Önce bir işlem seçin."; return; }
        if (!await App.Window!.ConfirmAsync("Kare sürelerini ölç", target.ToString(),
            new[] { "İlk kullanımda PresentMon 2.6.1 GitHub’dan indirilir ve SHA-256 ile doğrulanır.",
             "İşlem 30 saniye izlenir. Yönetici veya performans günlüğü izni gerekebilir." }, "Başlat")) return;
        await MeasureAsync(() => FrameMetrics.CaptureAsync(target.Id, target.Started));
    }

    private async void Import_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FileOpenPicker(App.Window!.AppWindow.Id);
            picker.FileTypeFilter.Add(".csv");
            var file = await picker.PickSingleFileAsync();
            if (file != null) await MeasureAsync(() =>
            {
                using var reader = File.OpenText(file.Path);
                return Task.FromResult(FrameMetrics.Parse(reader));
            }, imported: true);
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }
}
