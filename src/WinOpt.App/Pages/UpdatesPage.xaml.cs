using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Apps;

namespace WinOpt.App.Pages;

public sealed partial class UpdatesPage : Page
{
    private List<UpgradeItem> _items = new();
    private CancellationTokenSource? _cts;

    public UpdatesPage() => InitializeComponent();

    protected override async void OnNavigatedTo(NavigationEventArgs e) => await LoadAsync(false);

    private async Task LoadAsync(bool refresh = true)
    {
        var winget = Services.Winget;
        if (winget is null) { SummaryText.Text = "winget bulunamadı."; return; }
        LoadRing.IsActive = true;
        RefreshButton.IsEnabled = false;
        SummaryText.Text = "Güncellemeler denetleniyor...";
        try
        {
            var ups = await Services.Upgrades.Get(refresh);
            _items = ups.Select(u => new UpgradeItem(u, Services.Apps.FindByPackage(u.Id))).ToList();
            foreach (var i in _items) i.PropertyChanged += Item_PropertyChanged;
            ItemsList.ItemsSource = _items;
            EmptyText.Visibility = _items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        }
        catch (Exception ex)
        {
            SummaryText.Text = "Denetlenemedi.";
            await App.Window!.ShowErrorAsync("Güncellemeler okunamadı", ex.Message);
        }
        finally
        {
            LoadRing.IsActive = false;
            RefreshButton.IsEnabled = true;
            UpdateSummary();
        }
    }

    private void Item_PropertyChanged(object? sender, PropertyChangedEventArgs e) => UpdateSummary();

    private void UpdateSummary()
    {
        var sel = _items.Count(i => i.IsSelected);
        SummaryText.Text = $"{_items.Count} güncelleme · {sel} seçili";
        UpgradeButton.IsEnabled = sel > 0 && _cts is null;
        SelectAllButton.IsEnabled = _items.Any(i => i.CanUpgrade) && _cts is null;
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e) => await LoadAsync();

    private void SelectAll_Click(object sender, RoutedEventArgs e)
    {
        foreach (var i in _items.Where(i => i.CanUpgrade)) i.IsSelected = true;
    }

    private void Cancel_Click(object sender, RoutedEventArgs e)
    {
        _cts?.Cancel();
        CancelButton.IsEnabled = false;
    }

    private async void Upgrade_Click(object sender, RoutedEventArgs e)
    {
        var win = App.Window!;
        var winget = Services.Winget!;
        var selected = _items.Where(i => i.IsSelected && i.CanUpgrade).ToList();
        if (selected.Count == 0) return;
        if (!await win.ConfirmAsync("Güncelle", $"{selected.Count} uygulama güncellenecek. Paket lisans sözleşmeleri sizin adınıza kabul edilir. Güncellenen uygulama açıksa kapatmanız gerekebilir.",
                selected.Select(i => $"• {i.Name}  {i.Versions}"), "Güncelle"))
            return;
        if (!await Services.Busy.WaitAsync(0)) { await win.ShowErrorAsync("İşlem sürüyor", "Başka bir işlem devam ediyor."); return; }

        try
        {
            _cts = new CancellationTokenSource();
            UpdateSummary();
            ProgressPanel.Visibility = Visibility.Visible;
            CancelButton.IsEnabled = true;
            LogBox.Text = "";
            Progress.Maximum = selected.Count;
            Progress.Value = 0;

            var jobs = selected.Select(i => AppJob.ForUpgrade(Services.Apps, i.Info)).ToList();
            var installer = new AppInstaller(winget);
            var dq = DispatcherQueue;
            var ct = _cts.Token;
            var results = await Task.Run(() => installer.Run(AppOperation.Upgrade, jobs, new AppRunOptions
            {
                Cancellation = ct,
                OnStart = (j, i, n) => dq.TryEnqueue(() => { ProgressText.Text = $"[{i}/{n}] {j.Name}"; Log($"── [{i}/{n}] {j.Name}"); }),
                OnOutput = (_, line) => dq.TryEnqueue(() => Log("   " + line.Trim())),
                OnDone = r => dq.TryEnqueue(() => { Progress.Value += 1; Log($"   => {r.Outcome}: {r.Message}"); }),
            }));

            var ok = results.Count(r => r.Outcome is AppOutcome.Done or AppOutcome.DoneRebootRequired);
            var bad = results.Where(r => r.Outcome is AppOutcome.Failed or AppOutcome.Unverified).ToList();
            ProgressText.Text = $"Bitti: {ok} güncellendi, {bad.Count} başarısız";
            Log("");
            foreach (var r in results) Log($"{r.Job.Name}: {r.Message}");
            if (results.Any(r => r.Outcome == AppOutcome.DoneRebootRequired)) Log("Bazı güncellemeler yeniden başlatmadan sonra tamamlanacak.");
        }
        catch (Exception ex)
        {
            Log($"Hata: {ex.Message}");
            await win.ShowErrorAsync("Hata", ex.Message);
        }
        finally
        {
            _cts?.Dispose();
            _cts = null;
            CancelButton.IsEnabled = false;
            Services.Busy.Release();
            Services.ClearPackages();
            await LoadAsync();
        }
    }

    private void Log(string line)
    {
        LogBox.Text += line + "\n";
        LogBox.SelectionStart = LogBox.Text.Length;
        Services.Log(line);
    }
}
