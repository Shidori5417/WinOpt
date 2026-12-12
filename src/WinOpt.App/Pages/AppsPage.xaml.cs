using System.Collections.ObjectModel;
using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Apps;

namespace WinOpt.App.Pages;

public sealed partial class AppsPage : Page
{
    private const string AllCategories = "Tüm kategoriler";
    private readonly List<AppItem> _all;
    private readonly ObservableCollection<AppItem> _view = new();
    private CancellationTokenSource? _cts;

    public AppsPage()
    {
        InitializeComponent();
        _all = Services.Apps.Apps.Select(a => new AppItem(a)).ToList();
        foreach (var a in _all) a.PropertyChanged += Item_PropertyChanged;
        ItemsList.ItemsSource = _view;

        CategoryBox.ItemsSource = new[] { AllCategories }.Concat(_all.Select(a => a.Def.Category).Distinct()).ToList();
        CategoryBox.SelectedIndex = 0;
        PresetBox.ItemsSource = Services.Apps.Presets.Select(p => $"{p.Title} ({p.Apps.Count})").ToList();
        ApplyFilter();
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e) => await LoadInstalledAsync(refresh: false);

    private async Task LoadInstalledAsync(bool refresh)
    {
        LoadRing.IsActive = true;
        RefreshButton.IsEnabled = false;
        try
        {
            var installed = await Services.GetInstalledAsync(refresh);
            foreach (var a in _all)
                a.InstalledVersion = a.Def.Package is { } p && installed.TryGetValue(p.Id, out var inst) ? inst.Version ?? "" : null;
        }
        catch (Exception ex)
        {
            await App.Window!.ShowErrorAsync("Kurulu uygulamalar okunamadı", ex.Message);
        }
        finally
        {
            LoadRing.IsActive = false;
            RefreshButton.IsEnabled = true;
            ApplyFilter();
        }
    }

    private void Item_PropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(AppItem.IsSelected)) UpdateSummary();
    }

    private void Filter_Changed(object sender, object e) => ApplyFilter();

    private void ApplyFilter()
    {
        if (_view is null || CategoryBox is null) return;
        var q = SearchBox.Text?.Trim() ?? "";
        var cat = CategoryBox.SelectedItem as string;
        var installedOnly = InstalledOnly.IsOn;
        var items = _all.Where(a =>
            (cat is null || cat == AllCategories || a.Def.Category == cat) &&
            (!installedOnly || a.InstalledVersion is not null) &&
            (q.Length == 0 || new[] { a.Def.Id, a.Def.Name, a.Def.Winget, a.Def.Msstore, a.Def.Description }
                .Any(s => s?.Contains(q, StringComparison.CurrentCultureIgnoreCase) == true)));
        _view.Clear();
        foreach (var i in items) _view.Add(i);
        UpdateSummary();
    }

    private void UpdateSummary()
    {
        var sel = _all.Count(a => a.IsSelected);
        var inst = _all.Count(a => a.InstalledVersion is not null);
        SummaryText.Text = $"{_view.Count} / {_all.Count} uygulama gösteriliyor · {inst} kurulu · {sel} seçili";
        var busy = _cts is not null;
        InstallButton.IsEnabled = sel > 0 && !busy;
        UninstallButton.IsEnabled = sel > 0 && !busy;
    }

    private void Preset_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (PresetBox.SelectedIndex < 0) return;
        var preset = Services.Apps.Presets[PresetBox.SelectedIndex];
        var ids = preset.Apps.ToHashSet(StringComparer.OrdinalIgnoreCase);
        foreach (var a in _all.Where(a => ids.Contains(a.Def.Id))) a.IsSelected = true;
        PresetBox.SelectedIndex = -1;
    }

    private void Clear_Click(object sender, RoutedEventArgs e)
    {
        foreach (var a in _all) a.IsSelected = false;
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e) => await LoadInstalledAsync(refresh: true);

    private async void Install_Click(object sender, RoutedEventArgs e) => await RunAsync(AppOperation.Install);
    private async void Uninstall_Click(object sender, RoutedEventArgs e) => await RunAsync(AppOperation.Uninstall);

    private void Cancel_Click(object sender, RoutedEventArgs e)
    {
        _cts?.Cancel();
        CancelButton.IsEnabled = false;
        Log("İptal ediliyor... çalışan kurulum durduruluyor, kalanlar başlatılmayacak.");
    }

    private void CloseProgress_Click(object sender, RoutedEventArgs e) => ProgressPanel.Visibility = Visibility.Collapsed;

    private async Task RunAsync(AppOperation op)
    {
        var win = App.Window!;
        var winget = Services.Winget;
        if (winget is null) { await win.ShowErrorAsync("winget bulunamadı", "Microsoft Store'dan 'Uygulama Yükleyicisi'ni (App Installer) kurun veya güncelleyin."); return; }

        var selected = _all.Where(a => a.IsSelected).ToList();
        var conflict = selected.Where(a => a.Def.ExclusiveGroup is not null).GroupBy(a => a.Def.ExclusiveGroup).FirstOrDefault(g => g.Count() > 1);
        if (conflict is not null)
        {
            await win.ShowErrorAsync("Çelişen seçim", $"Şunlar birlikte kurulmamalı: {string.Join(", ", conflict.Select(a => a.Name))}");
            return;
        }
        if (!await Services.Busy.WaitAsync(0)) { await win.ShowErrorAsync("İşlem sürüyor", "Başka bir işlem devam ediyor."); return; }

        try
        {
            var jobs = selected.Select(a => AppJob.From(a.Def)).ToList();
            var installer = new AppInstaller(winget);
            LoadRing.IsActive = true;
            var installed = await Services.GetInstalledAsync(refresh: true);
            var plan = installer.Run(op, jobs, new AppRunOptions { DryRun = true }, installed);
            LoadRing.IsActive = false;

            var todo = plan.Where(r => r.Outcome == AppOutcome.Planned).ToList();
            var verb = op == AppOperation.Install ? "kurulacak" : "kaldırılacak";
            var lines = todo.Select(r => $"• {r.Job.Name}  ({r.Job.Package})")
                .Concat(plan.Where(r => r.Outcome == AppOutcome.Skipped).Select(r => $"  atlanacak: {r.Job.Name} - {r.Message}"))
                .Concat(plan.Where(r => r.Outcome == AppOutcome.Manual).Select(r => $"  elle kurulmalı: {r.Job.Name} - {r.Job.App?.Homepage}"))
                .Concat(todo.Where(r => r.Job.App?.Note is not null).Select(r => $"! {r.Job.Name}: {r.Job.App!.Note}"));
            if (todo.Count == 0)
            {
                await win.ShowErrorAsync("Yapılacak bir şey yok", string.Join("\n", lines));
                return;
            }
            var message = op == AppOperation.Install
                ? $"{todo.Count} uygulama {verb}. Devam ederseniz winget kaynak sözleşmeleri ve paketlerin lisans sözleşmeleri sizin adınıza kabul edilir."
                  + (Services.Context.IsElevated ? "" : " Makine geneline kurulan uygulamalar ayrıca UAC onayı isteyebilir.")
                : $"{todo.Count} uygulama {verb}.";
            if (!await win.ConfirmAsync(op == AppOperation.Install ? "Uygulamaları kur" : "Uygulamaları kaldır", message, lines,
                    op == AppOperation.Install ? "Kur" : "Kaldır"))
                return;

            _cts = new CancellationTokenSource();
            ProgressPanel.Visibility = Visibility.Visible;
            CancelButton.IsEnabled = true;
            CloseProgressButton.IsEnabled = false;
            LogBox.Text = "";
            Progress.Maximum = todo.Count;
            Progress.Value = 0;
            UpdateSummary();

            var dq = DispatcherQueue;
            var ct = _cts.Token;
            var results = await Task.Run(() => installer.Run(op, jobs, new AppRunOptions
            {
                Cancellation = ct,
                OnStart = (j, i, n) => dq.TryEnqueue(() =>
                {
                    ProgressText.Text = $"[{i}/{n}] {j.Name}";
                    Log($"── [{i}/{n}] {j.Name} ({j.Package})");
                }),
                OnOutput = (_, line) => dq.TryEnqueue(() => Log("   " + line.Trim())),
                OnDone = r => dq.TryEnqueue(() =>
                {
                    Progress.Value += 1;
                    Log($"   => {OutcomeText(r.Outcome)}: {r.Message}");
                }),
            }, installed));

            var ok = results.Count(r => r.Outcome is AppOutcome.Done or AppOutcome.DoneRebootRequired);
            var failed = results.Where(r => r.Outcome is AppOutcome.Failed or AppOutcome.Unverified).ToList();
            var cancelled = results.Count(r => r.Outcome == AppOutcome.Cancelled);
            ProgressText.Text = $"Bitti: {ok} başarılı, {failed.Count} başarısız{(cancelled > 0 ? $", {cancelled} iptal" : "")}";
            Log("");
            foreach (var r in failed) Log($"HATA {r.Job.Name}: {r.Message}{(r.LogPath is not null && File.Exists(r.LogPath) ? $"  (günlük: {r.LogPath})" : "")}");
            if (results.Any(r => r.Outcome == AppOutcome.DoneRebootRequired)) Log("Bazı kurulumların tamamlanması için bilgisayarı yeniden başlatın.");
            Log($"Geçmiş: {Path.Combine(installer.LogDirectory, "history.jsonl")}");

            foreach (var a in selected.Where(a => results.Any(r => r.Job.Key == a.Def.Id && r.Outcome is AppOutcome.Done or AppOutcome.DoneRebootRequired or AppOutcome.Skipped)))
                a.IsSelected = false;
        }
        catch (Exception ex)
        {
            Log($"Hata: {ex.Message}");
            await win.ShowErrorAsync("Hata", ex.Message);
        }
        finally
        {
            LoadRing.IsActive = false;
            _cts?.Dispose();
            _cts = null;
            CancelButton.IsEnabled = false;
            CloseProgressButton.IsEnabled = true;
            Services.Busy.Release();
            await LoadInstalledAsync(refresh: true);
        }
    }

    private static string OutcomeText(AppOutcome o) => o switch
    {
        AppOutcome.Done => "TAMAM",
        AppOutcome.DoneRebootRequired => "TAMAM (yeniden başlatma gerekli)",
        AppOutcome.Skipped => "ATLANDI",
        AppOutcome.Manual => "ELLE",
        AppOutcome.Unverified => "DOĞRULANAMADI",
        AppOutcome.Failed => "HATA",
        AppOutcome.Cancelled => "İPTAL",
        _ => o.ToString(),
    };

    private void Log(string line)
    {
        LogBox.Text += line + "\n";
        LogBox.SelectionStart = LogBox.Text.Length;
        Services.Log(line);
    }
}
