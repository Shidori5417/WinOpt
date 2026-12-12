using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Storage;

namespace WinOpt.App.Pages;

public sealed partial class StoragePage : Page
{
    private readonly int[] _days = [7, 14, 30];
    private CleanupScan _scan = new([], 0);
    private CleanupFile[] _suggested = [];
    private CancellationTokenSource? _cancel;
    private bool _active;

    public StoragePage()
    {
        InitializeComponent();
        Age.ItemsSource = _days.Select(x => $"{x} günden eski").ToArray();
        Age.SelectedIndex = 1;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        _active = true;
        await ScanAsync();
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        _active = false;
        _cancel?.Cancel();
    }

    private async Task ScanAsync()
    {
        if (!_active || _cancel != null) return;
        using var source = new CancellationTokenSource();
        _cancel = source;
        var days = _days[Age.SelectedIndex];
        var browsers = Browsers.IsChecked == true;
        Browsers.IsEnabled = Age.IsEnabled = Groups.IsEnabled = Refresh.IsEnabled = false;
        Stop.Visibility = Visibility.Visible;
        Suggest.IsEnabled = false;
        Advice.Text = "";
        _suggested = [];
        Files.SelectedItems.Clear();
        Files.ItemsSource = null;
        ScanSummary.Text = "Taranıyor…";
        try
        {
            Drives.ItemsSource = await Task.Run(DiskCleanup.Volumes);
            var scan = await Task.Run(() => new DiskCleanup().Scan(days, source.Token, browsers));
            source.Token.ThrowIfCancellationRequested();
            _scan = scan;
            Groups.ItemsSource = scan.Files.Select(f => f.Group).Distinct().Order().Prepend("Tüm kategoriler").ToArray();
            Groups.SelectedIndex = 0;
            Filter();
        }
        catch (OperationCanceledException) { ScanSummary.Text = "Tarama durduruldu."; }
        catch (Exception ex) { ScanSummary.Text = "Tarama başarısız. " + ex.Message; }
        finally
        {
            _cancel = null;
            Stop.Visibility = Visibility.Collapsed;
            Browsers.IsEnabled = Age.IsEnabled = Refresh.IsEnabled = true;
            Groups.IsEnabled = Files.ItemsSource != null;
        }
    }

    private async void History_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var records = await Task.Run(() => new CleanupHistory().Read());
            await App.Window!.ShowErrorAsync("Temizlik geçmişi", records.Length == 0 ? "Henüz temizlik kaydı yok." :
                string.Join("\n\n", records.Select(x => x.ToString())));
        }
        catch (Exception ex) { Result.Text = "Geçmiş okunamadı. " + ex.Message; }
    }

    private void Filter()
    {
        Files.SelectedItems.Clear();
        var shown = _scan.Files.Where(x => Groups.SelectedIndex <= 0 || x.Group == Groups.SelectedItem as string).ToArray();
        Files.ItemsSource = shown;
        _suggested = CleanupAdvice.Suggest(shown, DateTime.UtcNow);
        Suggest.IsEnabled = _suggested.Length > 0;
        var total = DiskCleanup.Size(_suggested.Sum(file => file.Length));
        Advice.Text = $"Öneri • {_suggested.Length} dosya • {total}\n" +
            $"30 günden eski, en az 1 MiB boyutundaki geçici .tmp dosyalarından en büyük {CleanupAdvice.MaxFiles} tanesi önerilir.";
        ScanSummary.Text = $"{shown.Length} / {_scan.Files.Length} dosya • {DiskCleanup.Size(shown.Sum(x => x.Length))} • Tarama sırasında {_scan.Skipped} öğe atlandı";
    }

    private async void Age_Changed(object sender, SelectionChangedEventArgs e) => await ScanAsync();
    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ScanAsync();
    private void Stop_Click(object sender, RoutedEventArgs e) => _cancel?.Cancel();
    private void Group_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (_cancel == null) Filter();
    }
    private void Select_Click(object sender, RoutedEventArgs e)
    {
        if (Files.Items.Count > 0) Files.SelectAll();
    }
    private void Clear_Click(object sender, RoutedEventArgs e) => Files.SelectedItems.Clear();

    private void Suggest_Click(object sender, RoutedEventArgs e)
    {
        if (_cancel != null || _suggested.Length == 0) return;
        Files.SelectedItems.Clear();
        foreach (var file in _suggested) Files.SelectedItems.Add(file);
    }

    private void Selection_Changed(object sender, SelectionChangedEventArgs e)
    {
        var count = Files.SelectedItems.Count;
        Preview.IsEnabled = count > 0;
        Preview.Content = count == 0 ? "Önizle" :
            $"Önizle • {count} dosya • {DiskCleanup.Size(Files.SelectedItems.Cast<CleanupFile>().Sum(x => x.Length))}";
    }

    private async void Preview_Click(object sender, RoutedEventArgs e)
    {
        var selected = Files.SelectedItems.Cast<CleanupFile>().ToArray();
        if (selected.Length == 0) return;
        if (!await Services.Busy.WaitAsync(0)) { Result.Text = "Başka bir işlem sürüyor."; return; }
        try
        {
            IsEnabled = false;
            var days = _days[Age.SelectedIndex];
            var lines = selected.GroupBy(x => x.Group).Select(g =>
                $"{g.Key} • {g.Count()} dosya • {DiskCleanup.Size(g.Sum(x => x.Length))}")
                .Concat(selected.Take(100).Select(x => x.ToString())).ToList();
            if (selected.Length > 100) lines.Add($"… {selected.Length - 100} dosya daha. Tam listeyi ana ekranda inceleyebilirsiniz.");
            if (selected.Any(f => f.Group.EndsWith(" önbelleği") && f.Group != "DirectX önbelleği"))
                lines.Insert(0, "Açık tarayıcıların önbellekleri atlanır. Temizlemek için önce tarayıcıyı kapatın.");
            if (!await App.Window!.ConfirmAsync("Kalıcı silmeyi onayla",
                $"{selected.Length} dosya ({DiskCleanup.Size(selected.Sum(x => x.Length))}) Geri Dönüşüm Kutusu’na taşınmadan silinecek. Bu işlem geri alınamaz. Çökme dökümleri tanı için gerekli olabilir. DirectX önbelleği yeniden oluşturulurken oyunlar kısa süreli takılabilir.",
                lines, "Kalıcı olarak sil")) return;
            Result.Text = "Temizleniyor…";
            var result = await Task.Run(() => new DiskCleanup().DeleteSelected(selected, days));
            Result.Text = $"{result.Deleted} dosya silindi • {DiskCleanup.Size(result.Bytes)} dosya boyutu • {result.Skipped} dosya atlandı." +
                (result.HistoryFailed ? " Geçmiş kaydedilemedi." : "");
            await ScanAsync();
        }
        catch (Exception ex) { Result.Text = "Temizlik tamamlanamadı. " + ex.Message; }
        finally { IsEnabled = true; Services.Busy.Release(); }
    }
}
