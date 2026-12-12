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
        Profiles.ItemsSource = WinOpt.Core.Engine.OptimizationProfiles.All.Skip(1).Take(2).ToArray();
        Profiles.SelectedIndex = 0;
        Loaded += (_, _) => { GameWatch.Changed += UpdateSession; UpdateSession(); };
        Unloaded += (_, _) => GameWatch.Changed -= UpdateSession;
        Reset();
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
            var choices = WinOpt.Core.Engine.OptimizationProfiles.Resolve(Services.Tweaks.AllTweaks, profile.Ids);
            if (!await App.Window!.ConfirmAsync(profile.Title, file.Path + "\nİlk eşleşen işlem için bu kullanıcı ayarları geçici olarak değişir. Bazı tercihler sonraki açılışta etkili olabilir.",
                choices.Select(t => t.Title + " " + t.Breaks), "İzlemeyi başlat")) return;
            await GameWatch.Watch(file.Path, profile);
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
            });
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }
}
