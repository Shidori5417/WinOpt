using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Apps;

namespace WinOpt.App.Pages;

public sealed class DebloatRow(DebloatItem item) : Observable
{
    public DebloatItem Item { get; } = item;
    public string Detail => $"{Item.App.Group} • {Item.App.Name}";
    private bool _selected;
    public bool Selected { get => _selected; set => Set(ref _selected, value && Item.CanRemove); }
}

public sealed partial class DebloatPage : Page
{
    private readonly Debloat _service = new();
    private readonly List<DebloatRow> _rows = [];
    private bool _busy, _stop;

    public DebloatPage() => InitializeComponent();

    protected override async void OnNavigatedTo(NavigationEventArgs e) => await ScanAsync();
    protected override void OnNavigatedFrom(NavigationEventArgs e) => _stop = true;

    private void SetBusy(bool value)
    {
        _busy = Ring.IsActive = value;
        foreach (var control in Filters.Children.OfType<Control>()) control.IsEnabled = !value;
        Rows.IsEnabled = !value;
        SelectionSummary();
    }

    private void SelectionSummary()
    {
        var count = _rows.Count(r => r.Selected);
        var hidden = count - Rows.Items.OfType<DebloatRow>().Count(r => r.Selected);
        SelectedCount.Text = $"{count} uygulama seçili" + (hidden > 0 ? $" • {hidden} filtre dışında" : "");
        Clear.IsEnabled = Review.IsEnabled = !_busy && count > 0;
    }

    private void Filter()
    {
        if (_busy || Rows == null) return;
        var query = Search.Text.Trim();
        var visible = _rows.Where(r =>
            (InstalledOnly.IsChecked != true || r.Item.Package != null) &&
            (Groups.SelectedIndex <= 0 || r.Item.App.Group == Groups.SelectedItem as string) &&
            (r.Item.App.Title.Contains(query, StringComparison.CurrentCultureIgnoreCase) ||
             r.Item.App.Name.Contains(query, StringComparison.OrdinalIgnoreCase))).ToList();
        Rows.ItemsSource = visible;
        Empty.Visibility = visible.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        Summary.Text = $"{_rows.Count} tanımlı  ·  {_rows.Count(r => r.Item.Package != null)} kurulu  ·  {visible.Count} gösteriliyor";
        SelectionSummary();
    }

    private void Search_Changed(object sender, TextChangedEventArgs e) => Filter();
    private void Group_Changed(object sender, SelectionChangedEventArgs e) => Filter();
    private void Filter_Click(object sender, RoutedEventArgs e) => Filter();
    private async void Scan_Click(object sender, RoutedEventArgs e) => await ScanAsync();
    private void Clear_Click(object sender, RoutedEventArgs e)
    {
        foreach (var row in _rows) row.Selected = false;
    }

    private async Task ScanAsync(bool keepResult = false)
    {
        SetBusy(true);
        if (!keepResult) Result.IsOpen = false;
        Summary.Text = "Bu hesabın uygulamaları taranıyor…";
        Empty.Visibility = Visibility.Collapsed;
        _rows.Clear();
        Rows.ItemsSource = null;
        try
        {
            var items = await _service.ScanAsync();
            foreach (var item in items)
            {
                var row = new DebloatRow(item);
                row.PropertyChanged += (_, _) => SelectionSummary();
                _rows.Add(row);
            }
            var group = Groups.SelectedItem as string;
            var names = items.Select(i => i.App.Group).Distinct().Order().Prepend("Tüm kategoriler").ToList();
            Groups.ItemsSource = names;
            Groups.SelectedIndex = Math.Max(0, names.IndexOf(group ?? ""));
        }
        catch (Exception ex)
        {
            Result.Severity = InfoBarSeverity.Error;
            Result.Title = "Tarama başarısız";
            Result.Message = (keepResult ? Result.Message + "\n" : "") + ex.Message;
            Result.IsOpen = true;
        }
        finally { SetBusy(false); Filter(); }
    }

    private void Stop_Click(object sender, RoutedEventArgs e)
    {
        _stop = true;
        Stop.IsEnabled = false;
    }

    private async void Review_Click(object sender, RoutedEventArgs e)
    {
        var selected = _rows.Where(r => r.Selected).Select(r => r.Item).ToArray();
        if (_busy || selected.Length == 0) return;
        if (!await Services.Busy.WaitAsync(0))
        {
            await App.Window!.ShowErrorAsync("İşlem sürüyor", "Başka bir işlem tamamlanana kadar bekleyin.");
            return;
        }
        _stop = false;
        SetBusy(true);
        try
        {
            var lines = selected.Select(i => $"• {i.App.Title} ({i.App.Name})\n  {i.App.Effect}");
            if (!await App.Window!.ConfirmAsync($"{selected.Length} uygulama kaldırılsın mı?", Debloat.Warning, lines, "Kaldır") || _stop)
                return;
            Stop.Visibility = Visibility.Visible;
            Stop.IsEnabled = true;
            var failures = new List<string>();
            var completed = 0;
            foreach (var item in selected)
            {
                if (_stop) break;
                Summary.Text = $"{completed + failures.Count + 1}/{selected.Length} • {item.App.Title} kaldırılıyor…";
                try
                {
                    await _service.RemoveAsync(item);
                    completed++;
                    Services.Log($"Debloat kaldırıldı: {item.App.Name}");
                }
                catch (Exception ex)
                {
                    failures.Add($"{item.App.Title}: {ex.Message}");
                    Services.Log($"Debloat hatası: {item.App.Name} {ex.Message}");
                }
            }
            Services.InstalledCache = null;
            var skipped = selected.Length - completed - failures.Count;
            Result.Severity = failures.Count == 0 && skipped == 0 ? InfoBarSeverity.Success : InfoBarSeverity.Warning;
            Result.Title = $"{completed} kaldırıldı • {failures.Count} hata • {skipped} atlandı";
            Result.Message = failures.Count == 0
                ? "Yeniden kurmak için “Yalnızca kurulu” işaretini kaldırıp Store bağlantısını kullanın."
                : string.Join("\n", failures);
            Result.IsOpen = true;
            Stop.Visibility = Visibility.Collapsed;
            await ScanAsync(keepResult: true);
        }
        catch (Exception ex) { await App.Window!.ShowErrorAsync("Debloat işlemi tamamlanamadı", ex.Message); }
        finally
        {
            SetBusy(false);
            Stop.Visibility = Visibility.Collapsed;
            Services.Busy.Release();
        }
    }
}
