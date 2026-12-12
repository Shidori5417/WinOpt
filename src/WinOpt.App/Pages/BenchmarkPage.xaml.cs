using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using WinOpt.Core.Network;

namespace WinOpt.App.Pages;

public sealed class DnsRow
{
    public required string Name { get; init; }
    public required string Ip { get; init; }
    public required string Median { get; init; }
    public required string Cold { get; init; }
    public required string P90 { get; init; }
    public required string Failures { get; init; }
    public required GridLength BarStar { get; init; }
    public required GridLength RestStar { get; init; }
    public required Brush BarBrush { get; init; }
}

public sealed class PingRow
{
    public required string Name { get; init; }
    public required string Summary { get; init; }
}

public sealed partial class BenchmarkPage : Page
{
    private CancellationTokenSource? _cts;
    private string? _recommendedTweak;

    private readonly DnsHistory _history = new();
    private DnsRun[] _runs = [];

    public BenchmarkPage()
    {
        InitializeComponent();
        Unloaded += (_, _) => _cts?.Cancel();
        try { SetHistory(_history.Read()); }
        catch (Exception ex) { WarnHistory("DNS geçmişi okunamadı. " + ex.Message); }
    }

    private void SetHistory(DnsRun[] runs)
    {
        HistoryWarning.Visibility = Visibility.Collapsed;
        _runs = runs;
        History.ItemsSource = runs;
        History.SelectedIndex = runs.Length == 0 ? -1 : 0;
        History.IsEnabled = ClearHistory.IsEnabled = runs.Length > 0;
        if (runs.Length == 0) HistorySummary.Text = "";
    }

    private void WarnHistory(string message)
    {
        HistoryWarning.Text = message;
        HistoryWarning.Visibility = Visibility.Visible;
        ClearHistory.IsEnabled = true;
    }

    private void History_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (History.SelectedItem is DnsRun selected)
            HistorySummary.Text = selected.Describe(_runs.ElementAtOrDefault(History.SelectedIndex + 1));
    }

    private async void ClearHistory_Click(object sender, RoutedEventArgs e)
    {
        if (!await App.Window!.ConfirmAsync("DNS geçmişini temizle", "Kaydedilen tüm DNS ölçümleri kalıcı olarak silinecek.", null, "Sil")) return;
        try { _history.Clear(); SetHistory([]); }
        catch (Exception ex) { WarnHistory("DNS geçmişi silinemedi. " + ex.Message); }
    }

    private async void Start_Click(object sender, RoutedEventArgs e)
    {
        var rounds = RoundsBox.SelectedIndex switch { 0 => 1, 2 => 5, _ => 3 };
        var ping = PingBox.IsChecked == true;
        _cts = new CancellationTokenSource();
        StartButton.IsEnabled = false;
        CancelButton.IsEnabled = true;
        Ring.IsActive = true;
        InterceptBar.IsOpen = VpnBar.IsOpen = RecommendBar.IsOpen = false;
        DnsCard.Visibility = PingCard.Visibility = Visibility.Collapsed;

        var dq = DispatcherQueue;
        var ct = _cts.Token;
        try
        {
            var candidates = NetworkBenchmark.Candidates(Services.Tweaks.AllTweaks);
            var report = await Task.Run(() => NetworkBenchmark.Run(candidates, new BenchmarkOptions
            {
                Rounds = rounds,
                Ping = ping,
                Cancellation = ct,
                Progress = m => dq.TryEnqueue(() => { if (_cts?.Token == ct) ProgressText.Text = m; }),
            }));
            ct.ThrowIfCancellationRequested();
            Show(report);
            ProgressText.Text = $"Bitti · {report.StartedAt:HH:mm}";
            try { SetHistory(_history.Add(report)); }
            catch (Exception ex) { WarnHistory("Ölçüm tamamlandı ancak DNS geçmişi kaydedilemedi. " + ex.Message); }
        }
        catch (OperationCanceledException) { ProgressText.Text = "İptal edildi."; }
        catch (Exception ex)
        {
            ProgressText.Text = "Hata.";
            await App.Window!.ShowErrorAsync("Test yapılamadı", ex.Message);
        }
        finally
        {
            _cts.Dispose(); _cts = null;
            StartButton.IsEnabled = true;
            CancelButton.IsEnabled = false;
            Ring.IsActive = false;
        }
    }

    private void Cancel_Click(object sender, RoutedEventArgs e)
    {
        _cts?.Cancel();
        CancelButton.IsEnabled = false;
    }

    private void Show(BenchmarkReport r)
    {
        if (r.Interception is { } ic)
        {
            InterceptBar.Severity = ic.Intercepted ? InfoBarSeverity.Error : InfoBarSeverity.Success;
            InterceptBar.Title = ic.Intercepted ? "DNS ele geçiriliyor" : "DNS ele geçirilmiyor";
            InterceptBar.Message = ic.Detail;
            InterceptBar.IsOpen = true;
        }
        if (r.VpnAdapters.Count > 0)
        {
            VpnBar.Message = string.Join(", ", r.VpnAdapters) + ". Ölçümler VPN tüneli üzerinden yapıldı.";
            VpnBar.IsOpen = true;
        }

        var rows = r.Dns.OrderBy(s => s.Median ?? double.MaxValue).ToList();
        var max = Math.Max(1, rows.Where(s => s.Median is not null).Select(s => s.Median!.Value).DefaultIfEmpty(1).Max());
        var best = rows.FirstOrDefault(s => s.Median is not null && s.FailureRate < 0.10);
        DnsRows.ItemsSource = rows.Select(s =>
        {
            var frac = s.Median is null ? 0 : Math.Max(0.02, s.Median.Value / max);
            var color = s.Median is null || s.FailureRate >= 0.10 ? Badges.Red : s == best ? Badges.Green : Badges.Blue;
            return new DnsRow
            {
                Name = s.Server.Name,
                Ip = s.Server.Address.ToString() + (s.Server.IsCurrent ? " · şu an kullanılan" : "")
                     + (s.Unreachable ? $" · yanıt yok, {s.Attempts} denemeden sonra testten çıkarıldı" : ""),
                Median = Ms(s.Median),
                Cold = Ms(s.ColdMedian),
                P90 = Ms(s.P90),
                Failures = $"{s.Failures}/{s.Attempts}",
                BarStar = new GridLength(frac, GridUnitType.Star),
                RestStar = new GridLength(1 - frac + 0.0001, GridUnitType.Star),
                BarBrush = Badges.Of(color),
            };
        }).ToList();
        DnsCard.Visibility = Visibility.Visible;

        if (r.Pings.Count > 0)
        {
            PingRows.ItemsSource = r.Pings.Select(p => new PingRow
            {
                Name = p.Name,
                Summary = p.Unreachable ? $"yanıt yok ({p.Sent} paketten sonra bırakıldı; ping engellenmiş olabilir)" : $"ort {Ms(p.Average),6}   min {Ms(p.Min),5}   max {Ms(p.Max),5}   jitter {p.Jitter,5:0.0}   kayıp %{p.LossPercent:0}",
            }).ToList();
            PingCard.Visibility = Visibility.Visible;
        }

        if (r.Recommendation is { } rec)
        {
            _recommendedTweak = rec.SpeedMatters ? rec.TweakId : null;
            RecommendBar.Severity = _recommendedTweak is not null ? InfoBarSeverity.Success : InfoBarSeverity.Informational;
            RecommendBar.Title = _recommendedTweak is not null ? "Öneri" : "Sonuç";
            RecommendBar.Message = rec.Message;
            ApplyDnsButton.Visibility = _recommendedTweak is not null ? Visibility.Visible : Visibility.Collapsed;
            RecommendBar.IsOpen = true;
        }
    }

    private void ApplyDns_Click(object sender, RoutedEventArgs e)
    {
        if (_recommendedTweak is not null) App.Window!.NavigateTo("tweaks:ag", select: _recommendedTweak);
    }

    private static string Ms(double? v) => v is null ? "-" : v.Value.ToString("0.0");
}
