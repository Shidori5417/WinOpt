using System.ComponentModel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;

namespace WinOpt.App.Pages;

public sealed partial class TweaksPage : Page
{
    private CatalogFile? _catalog;
    private readonly List<TweakItem> _items = new();
    private bool _suppressExclusive;

    public TweaksPage() => InitializeComponent();

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        _catalog = Services.Catalog(e.Parameter as string ?? "");
        if (_catalog is null) { PageTitle.Text = "Katalog bulunamadı"; return; }
        PageTitle.Text = _catalog.Title;
        PageSubtitle.Text = _catalog.Description ?? "";
        GamingLinks.Visibility = _catalog.Id == "gaming" ? Visibility.Visible : Visibility.Collapsed;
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
        ((Microsoft.UI.Xaml.Data.CollectionViewSource)Resources["GroupedSource"]).Source =_items.GroupBy(i => i.Def.Category).Select(g => new Group<TweakItem>(g.Key, g)).ToList();
        await AuditAsync();

        if (App.Window?.PendingSelection is { } pending)
        {
            App.Window.PendingSelection = null;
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
        SummaryText.Text = $"{_items.Count} ayar · {applied} uygulanmış · {open} açık · {sel} seçili";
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
                _items.First(i => i.Def.Id == s.Tweak.Id).Status = s;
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
            ShowResult(InfoBarSeverity.Warning, "Plan ve süreleri ayrı uygulayın",
                "Önce güç planını seçip uygulayın. Ardından bu planın ekran ve uyku sürelerini ayarlayın.");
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
            var titles = _items.ToDictionary(i => i.Def.Id, i => i.Title);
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
