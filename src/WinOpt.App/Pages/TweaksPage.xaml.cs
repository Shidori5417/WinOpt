using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Handlers;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class TweaksPage : Page
{
    private CatalogFile? _catalog;
    private readonly List<TweakItem> _items = new();
    private bool _suppressExclusive;
    private static PerformanceSample? _first, _last;
    private CancellationTokenSource? _measurement;

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        _measurement?.Cancel();
        base.OnNavigatedFrom(e);
    }

    private void ShowSamples()
    {
        ResetSample.IsEnabled = _first != null;
        Reading.Text = _first == null ? "İlk ölçüm bu oturum için saklanır." : $"İlk      {_first.Summary}" +
            (_last == null ? "" : $"\nSon    {_last.Summary}     •     {_last.Compare(_first)}");
    }

    private async void Measure_Click(object sender, RoutedEventArgs e)
    {
        using var cts = new CancellationTokenSource();
        _measurement = cts;
        MeasureButton.IsEnabled = ResetSample.IsEnabled = false;
        Reading.Text = "Ölçülüyor…";
        try
        {
            var sample = await PerformanceSample.MeasureAsync(cts.Token);
            if (_first == null) _first = sample;
            else _last = sample;
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { ShowResult(InfoBarSeverity.Error, "Ölçüm alınamadı", ex.Message); }
        finally { _measurement = null; MeasureButton.IsEnabled = true; ShowSamples(); }
    }

    private void ResetSample_Click(object sender, RoutedEventArgs e)
    {
        _first = _last = null;
        ShowSamples();
    }

    private async void ChooseGame_Click(object sender, RoutedEventArgs e)
    {
        ChooseGame.IsEnabled = false;
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FileOpenPicker(App.Window!.AppWindow.Id);
            picker.FileTypeFilter.Add(".exe");
            var file = await picker.PickSingleFileAsync();
            if (file == null) return;
            var choices = GpuPreferenceHandler.ForGame(file.Path).Select(t => new TweakItem(t)).ToList();
            _items.RemoveAll(i => i.Def.ExclusiveGroup == "gaming.gpu");
            foreach (var item in choices) item.PropertyChanged += Item_PropertyChanged;
            _items.InsertRange(0, choices);
            BindGroups();
            await AuditAsync();
            ItemsList.ScrollIntoView(choices[0], ScrollIntoViewAlignment.Leading);
        }
        catch (Exception ex) { ShowResult(InfoBarSeverity.Error, "Oyun seçilemedi", ex.Message); }
        finally { ChooseGame.IsEnabled = true; }
    }

    private void BindGroups() =>
        ((Microsoft.UI.Xaml.Data.CollectionViewSource)Resources["GroupedSource"]).Source =
            _items.GroupBy(i => i.Def.Category).Select(g => new Group<TweakItem>(g.Key, g)).ToList();

    public TweaksPage() => InitializeComponent();

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        var request = (NavigationTarget)e.Parameter;
        _catalog = Services.Catalog(request.Tag["tweaks:".Length..]);
        if (_catalog is null) { PageTitle.Text = "Katalog bulunamadı"; return; }
        PageTitle.Text = _catalog.Title;
        PageSubtitle.Text = _catalog.Description ?? "";
        GamingLinks.Visibility = _catalog.Id == "gaming" ? Visibility.Visible : Visibility.Collapsed;
        Measurement.Visibility = _catalog.Id == "performans" ? Visibility.Visible : Visibility.Collapsed;
        ShowSamples();
        DefaultsButton.IsEnabled = _catalog.Tweaks.Any(t => t.Default);
        RestorePointBox.IsEnabled = Services.Context.IsElevated;
        if (!Services.Context.IsElevated) RestorePointBox.IsChecked = false;

        _items.Clear();
        foreach (var t in _catalog.Tweaks)
        {
            var item = new TweakItem(t);
            item.PropertyChanged += Item_PropertyChanged;
            _items.Add(item);
        }
        BindGroups();
        await AuditAsync();

        if (request.Selection is { } pending && ReferenceEquals(Frame?.Content, this))
        {
            if (_items.FirstOrDefault(i => i.Def.Id == pending) is { } target)
            {
                if (target.CanSelect)
                {
                    foreach (var i in _items) i.IsSelected = false;
                    target.IsSelected = true;
                }
                ItemsList.ScrollIntoView(target, ScrollIntoViewAlignment.Leading);
            }
        }
    }

    /// <summary>Ayni exclusiveGroup'tan yalnizca biri secili kalir (ornegin DNS saglayicilari, tema).</summary>
    private void Item_PropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (_suppressExclusive || e.PropertyName != nameof(TweakItem.IsSelected) || sender is not TweakItem { IsSelected: true } item) { UpdateSummary(); return; }
        if (item.Def.ExclusiveGroup is { } g)
        {
            _suppressExclusive = true;
            foreach (var other in _items.Where(o => o != item && o.Def.ExclusiveGroup == g)) other.IsSelected = false;
            _suppressExclusive = false;
        }
        UpdateSummary();
    }

    private void UpdateSummary()
    {
        var applied = _items.Count(i => i.Status?.State == TweakState.Applied);
        var open = _items.Count(i => i.Status?.State is TweakState.NotApplied or TweakState.Partial);
        var sel = _items.Count(i => i.IsSelected);
        SummaryText.Text = $"{_items.Count} ayar · {applied} uygulanmış · {open} farklı veya kısmi · {sel} seçili";
        ApplyButton.IsEnabled = sel > 0;
    }

    private async Task AuditAsync()
    {
        Busy.IsActive = true;
        try
        {
            var defs = _items.Select(i => i.Def).ToList();
            var statuses = await Task.Run(() => Services.Engine.Audit(defs));
            foreach (var s in statuses)
                if (_items.FirstOrDefault(i => i.Def == s.Tweak) is { } item) item.Status = s;
            foreach (var i in _items.Where(i => !i.CanSelect)) i.IsSelected = false;
        }
        catch (Exception ex) { Log($"Denetim hatası: {ex.Message}"); }
        finally { Busy.IsActive = false; UpdateSummary(); }
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e) => await AuditAsync();

    private void SelectDefaults_Click(object sender, RoutedEventArgs e)
    {
        _suppressExclusive = true;
        foreach (var i in _items)
            i.IsSelected = i.Def.Default && i.CanSelect && i.Status?.State != TweakState.Applied;
        _suppressExclusive = false;
        UpdateSummary();
    }

    private void ClearSelection_Click(object sender, RoutedEventArgs e)
    {
        foreach (var i in _items) i.IsSelected = false;
    }

    private async void Apply_Click(object sender, RoutedEventArgs e)
    {
        var win = App.Window!;
        var selected = _items.Where(i => i.IsSelected).ToList();
        if (selected.Count == 0) return;
        if (selected.Any(i => i.Def.ExclusiveGroup == "power.plan") && selected.Any(i => i.Def.ExclusiveGroup != "power.plan"))
        {
            ShowResult(InfoBarSeverity.Warning, "Planı ayrı uygulayın",
                "Önce güç planını seçip uygulayın. Ardından işlemci sınırını ve süreleri ayarlayın.");
            return;
        }

        // Yonetici gerektirenler: ya yukselt, ya da sadece digerlerini uygula
        var needAdmin = selected.Where(i => i.Status is { RequiresAdmin: true, State: TweakState.NotApplied or TweakState.Partial }).ToList();
        if (needAdmin.Count > 0 && !Services.Context.IsElevated)
        {
            var rest = selected.Except(needAdmin).ToList();
            var choice = await win.ChooseAsync("Yönetici yetkisi gerekli",
                "Şu ayarlar sistem genelini değiştirdiği için yönetici yetkisi ister:\n• " + string.Join("\n• ", needAdmin.Select(i => i.Title)) +
                (rest.Count > 0 ? $"\n\nYönetici gerektirmeyen {rest.Count} ayarı şimdi uygulayabilirsiniz." : ""),
                "Yönetici olarak aç", rest.Count > 0 ? "Diğerlerini uygula" : null);
            if (choice == ContentDialogResult.Primary)
            {
                if (Services.Busy.CurrentCount > 0 && Services.RestartElevated()) win.Close();
                return;
            }
            if (choice != ContentDialogResult.Secondary) return;
            foreach (var i in needAdmin) i.IsSelected = false;
            selected = rest;
        }

        if (!await Services.Busy.WaitAsync(0)) { await win.ShowErrorAsync("İşlem sürüyor", "Başka bir işlem devam ediyor."); return; }
        try
        {
            var defs = selected.Select(i => i.Def).ToList();
            Busy.IsActive = true;
            var plan = await Task.Run(() => Services.Engine.Apply(defs, new ApplyOptions { DryRun = true }));
            Busy.IsActive = false;
            var planned = plan.Items.Where(i => i.Outcome == ApplyOutcome.Planned).ToList();
            if (planned.Count == 0)
            {
                ShowResult(InfoBarSeverity.Success, "Değişecek bir şey yok", "Seçilen ayarlar zaten uygulanmış.");
                return;
            }

            var warnings = selected.Where(i => i.Def.Breaks is not null).Select(i => $"! {i.Title}: {i.Def.Breaks}");
            var titles = selected.ToDictionary(i => i.Def.Id, i => i.Def.ExclusiveGroup == "gaming.gpu"
                ? $"{i.Title} • {i.Description}" : i.Title);
            var lines = planned.GroupBy(p => p.TweakId)
                .Select(g => $"• {titles.GetValueOrDefault(g.Key, g.Key)}{(g.Count() > 1 ? $"  ({g.Count()} adım)" : "")}")
                .Concat(warnings);
            var rp = RestorePointBox.IsChecked == true;
            if (!await win.ConfirmAsync("Değişiklikleri uygula",
                    $"{planned.Select(p => p.TweakId).Distinct().Count()} ayar, {planned.Count} adımda uygulanacak.{(rp ? " Önce geri yükleme noktası oluşturulacak." : "")} Her değişikliğin önceki değeri kaydedilir; 'Geri Al' sayfasından tek tıkla geri alabilirsiniz.",
                    lines, "Uygula"))
                return;

            LogExpander.IsExpanded = true;
            Busy.IsActive = true;
            var explorer = ExplorerBox.IsChecked == true;
            var dq = DispatcherQueue;
            var result = await Task.Run(() => Services.Engine.Apply(defs, new ApplyOptions
            {
                ExpectedPowerScheme = plan.PowerScheme,
                CreateRestorePoint = rp && Services.Context.IsElevated,
                RestartExplorer = explorer,
                Label = _catalog!.Id,
                Log = m => dq.TryEnqueue(() => Log(m)),
            }));

            foreach (var i in result.Items.Where(i => i.Outcome is not ApplyOutcome.AlreadyApplied))
                Log($"{Outcome(i.Outcome),-14} {i.Label}{(i.Message is null ? "" : "  - " + i.Message)}");
            // motor notlari CLI icin yazilmis; GUI'deki karsiligina cevir
            var notes = result.Notes.Select(n => n.Replace("(--restart-explorer)", "('Gerekirse Gezgin'i yeniden başlat' seçeneği)")).ToList();
            result.Notes.Clear(); result.Notes.AddRange(notes);
            foreach (var n in result.Notes) Log(n);
            var ok = result.Items.Count(i => i.Outcome == ApplyOutcome.Applied);
            if (result.HasFailures)
                ShowResult(InfoBarSeverity.Warning, "Bazı adımlar başarısız", $"{ok} adım uygulandı, {result.Items.Count(i => i.Outcome is ApplyOutcome.Failed or ApplyOutcome.Unverified)} adım başarısız. Ayrıntılar işlem günlüğünde.");
            else
                ShowResult(InfoBarSeverity.Success, "Uygulandı", $"{ok} adım uygulandı ve doğrulandı.{(result.Notes.Count > 0 ? " " + string.Join(" ", result.Notes) : "")}");
            foreach (var i in _items) i.IsSelected = false;
            await AuditAsync();
        }
        catch (Exception ex)
        {
            Log($"Hata: {ex}");
            ShowResult(InfoBarSeverity.Error, "Hata", ex.Message);
        }
        finally
        {
            Busy.IsActive = false;
            Services.Busy.Release();
        }
    }

    private static string Outcome(ApplyOutcome o) => o switch
    {
        ApplyOutcome.Applied => "UYGULANDI",
        ApplyOutcome.NotApplicable => "UYGULANAMAZ",
        ApplyOutcome.Unverified => "DOĞRULANAMADI",
        ApplyOutcome.Failed => "HATA",
        _ => o.ToString(),
    };

    private void ShowResult(InfoBarSeverity severity, string title, string message)
    {
        ResultBar.Severity = severity;
        ResultBar.Title = title;
        ResultBar.Message = message;
        ResultBar.IsOpen = true;
    }

    private void Log(string line)
    {
        LogBox.Text += $"{DateTime.Now:HH:mm:ss}  {line}\n";
        LogBox.SelectionStart = LogBox.Text.Length;
        Services.Log(line);
    }
}
