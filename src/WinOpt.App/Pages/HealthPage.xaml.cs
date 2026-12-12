using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class HealthPage : Page
{
    private static string _last = "Tarama ve onarım araçları yönetici izni gerektirir.";
    private readonly MaintenanceTask[] _tasks = Enum.GetValues<MaintenanceTask>();
    private readonly int[] _days = [1, 7, 30];
    private CancellationTokenSource? _reading;
    private HealthEvent[] _events = [], _matches = [];
    private const int PageSize = 8;
    private int _start;

    public HealthPage()
    {
        InitializeComponent();
        Tools.ItemsSource = _tasks.Select(t => SystemHealth.Command(t).Title).ToArray();
        Tools.SelectedIndex = 0;
        Period.ItemsSource = new[] { "Son 24 saat", "Son 7 gün", "Son 30 gün" };
        Period.SelectedIndex = 1;
        Filter.ItemsSource = new[] { "Tüm olaylar", "Kritik sistem olayları", "Tüm sistem hataları", "Uygulama çökmeleri", "Uygulama donmaları" };
        Filter.SelectedIndex = 0;
        Period.SelectionChanged += async (_, _) => await ReadAsync();
        Filter.SelectionChanged += (_, _) => ApplyFilter();
        Search.TextChanged += (_, _) => ApplyFilter();
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e) => await ReadAsync();
    protected override void OnNavigatedFrom(NavigationEventArgs e) => _reading?.Cancel();
    private void Drivers_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("drivers");
    private void Lab_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo("lab");
    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ReadAsync();
    private async Task ReadAsync()
    {
        if (Period.SelectedIndex < 0) return;
        _reading?.Cancel();
        using var source = new CancellationTokenSource();
        _reading = source;
        var token = source.Token;
        int days = _days[Period.SelectedIndex];
        Refresh.IsEnabled = false;
        Report.Visibility = Visibility.Collapsed;
        Status.Text = "Windows günlükleri okunuyor…";
        Summary.Text = "Bakım durumu okunuyor…";
        Output.Text = _last;
        try
        {
            var system = Task.Run(() => HealthLogs.Read(false, days, token), token);
            var apps = Task.Run(() => HealthLogs.Read(true, days, token), token);
            var overview = Task.Run(() =>
            {
                try { return string.Join("\n", SystemHealth.Read()); }
                catch (Exception ex) { return "Bakım durumu okunamadı. " + ex.Message; }
            }, token);
            await Task.WhenAll(system, apps, overview);
            token.ThrowIfCancellationRequested();
            Summary.Text = await overview;
            ShowReport(await system, await apps, days);
        }
        catch (OperationCanceledException) when (token.IsCancellationRequested) { }
        catch (Exception ex)
        {
            if (!token.IsCancellationRequested)
            {
                Status.Text = "Sağlık raporu alınamadı. " + ex.Message;
                Summary.Text = "Yeniden deneyin.";
            }
        }
        finally
        {
            if (_reading == source) { _reading = null; Refresh.IsEnabled = true; }
        }
    }

    private void ShowReport(HealthLog system, HealthLog apps, int days)
    {
        var notices = new List<string> { $"Son okuma {DateTime.Now:HH:mm:ss} • Windows olay günlükleri" };
        string Count(string name, HealthLog log)
        {
            if (log.Error != null) notices.Add(name + " • " + log.Error);
            if (log.Truncated) notices.Add($"{name} • Yalnızca en yeni {HealthLogs.Limit:N0} kayıt gösteriliyor.");
            if (log.Error != null && log.Events.Length == 0) return "—";
            return log.Events.Length.ToString("N0") + (log.Truncated || log.Error != null ? "+" : "");
        }
        SystemCount.Text = Count("Sistem", system);
        AppCount.Text = Count("Uygulama", apps);
        Status.Text = string.Join("\n", notices);
        CriticalCount.Text = SystemCount.Text == "—" ? "Veri yok" : $"{system.Events.Count(e => e.Critical):N0} kritik";
        AppDetail.Text = AppCount.Text == "—" ? "Veri yok" :
            $"{apps.Events.Count(e => e.Id == 1000):N0} çökme • {apps.Events.Count(e => e.Id == 1002):N0} donma";
        var score = Stability.Score(system, apps, days);
        Rating.Text = score.HasValue ? $"{score} / 100" : "—";
        Meter.Visibility = score.HasValue ? Visibility.Visible : Visibility.Collapsed;
        Meter.Value = score ?? 0;
        Formula.Text = Stability.Explain(system, apps, days);
        var tips = HealthAdvice.Suggest(system, apps);
        Tips.Text = tips.Length == 0 ? "Okunan olaylarda belirli bir öneriyle eşleşen kayıt yok." : string.Join("\n\n", tips);
        _events = [.. system.Events, .. apps.Events];
        ApplyFilter();
        Report.Visibility = Visibility.Visible;
    }

    private void ApplyFilter()
    {
        _matches = HealthHistory.Filter(_events, (HealthFilter)Filter.SelectedIndex, Search.Text);
        var recurring = HealthHistory.Recurring(_matches);
        Repeats.Visibility = recurring.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        Repeats.Text = "En sık tekrarlananlar   " + string.Join("   •   ", recurring);
        ShowPage(0);
    }

    private void Previous_Click(object sender, RoutedEventArgs e) => ShowPage(_start - PageSize);
    private void Next_Click(object sender, RoutedEventArgs e) => ShowPage(_start + PageSize);
    private void ShowPage(int start)
    {
        _start = start;
        int end = Math.Min(start + PageSize, _matches.Length);
        Previous.IsEnabled = start > 0;
        Next.IsEnabled = end < _matches.Length;
        PageNumber.Text = end == 0 ? "0 kayıt" : $"{start + 1:N0}–{end:N0} / {_matches.Length:N0}";
        History.Text = end == 0 ? "Bu görünümde gösterilecek kayıt yok." :
            string.Join("\n", _matches[start..end].Select(HealthHistory.Describe));
    }

    private async void Run_Click(object sender, RoutedEventArgs e)
    {
        if (!await Services.Busy.WaitAsync(0)) { Output.Text = "Başka bir işlem sürüyor."; return; }
        try
        {
            var task = _tasks[Tools.SelectedIndex];
            var command = SystemHealth.Command(task);
            var message = command.Repairs
                ? "Windows sistem dosyaları değişebilir. İnternet ve yeniden başlatma gerekebilir. WinOpt bu onarımı geri alamaz."
                : "Bu işlem sistem bütünlüğünü kontrol eder. Dosya onarımı yapmaz.";
            var line = command.Executable + " " + command.Arguments;
            if (!Services.Context.IsElevated)
            {
                await App.Window!.ShowErrorAsync("Yönetici izni gerekiyor", $"{message}\n{line}\nWindows bakım araçlarını kullanmak için WinOpt’u yönetici olarak başlatın.");
                return;
            }
            if (!await App.Window!.ConfirmAsync(command.Title, message, new[] { line, "İşlem uzun sürebilir. Tamamlanana kadar uygulamayı kapatmayın." },
                command.Repairs ? "Onarımı başlat" : "Kontrol et")) return;
            Tools.IsEnabled = Run.IsEnabled = false;
            Progress.IsActive = true;
            Output.Text = _last = line + " çalışıyor…";
            try
            {
                var result = await SystemHealth.RunAsync(task);
                _last = $"{line} • Çıkış kodu {result.Code}\n{result.Output}";
            }
            catch (Exception ex) { _last = ex.Message; }
            Output.Text = _last;
        }
        finally
        {
            Tools.IsEnabled = Run.IsEnabled = true;
            Progress.IsActive = false;
            Services.Busy.Release();
        }
    }
}
