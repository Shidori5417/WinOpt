using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System.Diagnostics;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class FramesPage : Page
{
    private sealed record Target(int Id, string Name, DateTime Started)
    {
        public override string ToString() => $"{Name} • PID {Id}";
    }
    private FrameMetrics? _first;
    public FramesPage()
    {
        InitializeComponent();
        Reset();
        Reload();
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

    private void Reset_Click(object sender, RoutedEventArgs e) => Reset();
    private void Reset()
    {
        _first = null;
        Baseline.Text = "İlk ölçüm bekleniyor.";
        Latest.Text = "İkinci ölçüm bekleniyor.";
        Delta.Text = Status.Text = "";
    }

    private async Task MeasureAsync(Func<Task<FrameMetrics>> read)
    {
        IsEnabled = false;
        Status.Text = "Ölçüm hazırlanıyor…";
        try
        {
            var current = await Task.Run(read);
            if (_first == null) { _first = current; Baseline.Text = "İlk ölçüm\n" + current.Summary; }
            else
            {
                Latest.Text = "Son ölçüm\n" + current.Summary;
                Delta.Text = current.Source == _first.Source ? current.Compare(_first) : "Farklı uygulamalar karşılaştırılmadı.";
            }
            Status.Text = "Ölçüm tamamlandı.";
        }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { IsEnabled = true; }
    }

    private async void Capture_Click(object sender, RoutedEventArgs e)
    {
        if (Targets.SelectedItem is not Target target) { Status.Text = "Önce bir işlem seçin."; return; }
        if (!await App.Window!.ConfirmAsync("Kare sürelerini ölç", target.ToString(),
            ["İlk kullanımda PresentMon 2.6.1 GitHub’dan indirilir ve SHA-256 ile doğrulanır.",
             "İşlem 30 saniye izlenir. Yönetici veya performans günlüğü izni gerekebilir."], "Başlat")) return;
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
            });
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }
}
