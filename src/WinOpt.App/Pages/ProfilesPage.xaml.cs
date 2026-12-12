using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Microsoft.Windows.Storage.Pickers;
using System.Text.Json;
using WinOpt.Core.Engine;
using WinOpt.Core.Catalog;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class ProfilesPage : Page
{
    private readonly TweakDef[] _catalog = Services.Tweaks.AllTweaks.ToArray();
    public ProfilesPage()
    {
        InitializeComponent();
        Choices.ItemsSource = OptimizationProfiles.All;
        Choices.SelectedIndex = 0;
    }

    private Advice? _advice;
    private bool _smart;
    private readonly CancellationTokenSource _cancel = new();
    protected override void OnNavigatedFrom(NavigationEventArgs e) => _cancel.Cancel();
    private void Shortcut_Click(object sender, RoutedEventArgs e) =>
        App.Window!.NavigateTo((string)((Button)sender).Tag);

    private void ResetScan()
    {
        Rows.SelectedItems.Clear();
        Rows.ItemsSource = null;
        Preview.IsEnabled = false;
        Status.Text = "";
        Tip.Text = "Kullanım amacını seçin ve Analiz et’e basın.";
    }
    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        _smart = e.Parameter as string == "smart";
        if (_smart)
        {
            Heading.Text = "Akıllı optimizasyon";
            Links.Visibility = Visibility.Visible;
            Manual.Visibility = Inspect.Visibility = Visibility.Collapsed;
            Purpose.SelectionChanged += (_, _) => ResetScan();
        }
        else Purpose.SelectionChanged += (_, _) => Inspect.IsEnabled = false;
        Analyze_Click(Analyze, new RoutedEventArgs());
    }

    private void Inspect_Click(object sender, RoutedEventArgs e) => Choices.SelectedItem = _advice?.Profile;

    private async void Analyze_Click(object sender, RoutedEventArgs e)
    {
        Analyze.IsEnabled = Purpose.IsEnabled = Inspect.IsEnabled = false;
        if (_smart) ResetScan();
        Tip.Text = "Donanım inceleniyor…";
        try
        {
            var purpose = (string)Purpose.SelectedItem;
            _advice = await Task.Run(() => Advice.Read(Services.Context.CheckCondition("hasBattery"), purpose));
            if (_cancel.IsCancellationRequested) return;
            if (_smart)
            {
                Tip.Text = "Ayarlar, başlangıç kayıtları ve kaynak kullanımı inceleniyor…";
                var scan = await Task.Run(() => OptimizationScan.Read(_advice, _catalog, Services.Engine, Services.Context.IsElevated, _cancel.Token));
                if (_cancel.IsCancellationRequested) return;
                Tip.Text = $"{_advice.Summary}\n{scan.Summary}";
                Rows.ItemsSource = scan.Pending;
                Preview.IsEnabled = scan.Pending.Length > 0;
                Status.Text = Preview.IsEnabled ? "Uygulamak istediğiniz önerileri seçin. Henüz hiçbir ayar değişmedi." : "Bu profil için uygulanabilir yeni öneri yok.";
                return;
            }
            Tip.Text = _advice.Summary;
            Inspect.IsEnabled = true;
        }
        catch (Exception ex) { Tip.Text = ex.Message; }
        finally { Analyze.IsEnabled = Purpose.IsEnabled = true; }
    }

    private void Choice_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (Choices.SelectedItem is not OptimizationProfile p) return;
        Rows.SelectedItems.Clear();
        DescriptionText.Text = p.Description;
        Rows.ItemsSource = p.Ids.Length == 0 ? _catalog : _catalog.Where(t => p.Ids.Contains(t.Id)).ToArray();
        if (p.Ids.Length > 0 && Rows.Items.Count > 0) Rows.SelectAll();
        Status.Text = "";
    }

    private TweakDef[] Selection() => OptimizationProfiles.Resolve(_catalog, Rows.SelectedItems.Cast<TweakDef>().Select(x => x.Id));
    private async void Export_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var ids = Selection().Select(t => t.Id).ToArray();
            var picker = new FileSavePicker(App.Window!.AppWindow.Id) { SuggestedFileName = "WinOpt-profile" };
            picker.FileTypeChoices.Add("JSON", new List<string> { ".json" });
            var file = await picker.PickSaveFileAsync();
            if (file == null) return;
            await File.WriteAllTextAsync(file.Path, JsonSerializer.Serialize(ids));
            Status.Text = "Ayar kimlikleri kaydedildi.";
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }

    private async void Import_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var picker = new FileOpenPicker(App.Window!.AppWindow.Id);
            picker.FileTypeFilter.Add(".json");
            var file = await picker.PickSingleFileAsync();
            if (file == null) return;
            var selected = OptimizationProfiles.Import(_catalog, await File.ReadAllTextAsync(file.Path));
            Choices.SelectedIndex = OptimizationProfiles.All.Length - 1;
            Rows.SelectedItems.Clear();
            Rows.ItemsSource = selected;
            Rows.SelectAll();
            Status.Text = $"{selected.Length} ayar yüklendi. Henüz uygulanmadı.";
        }
        catch (Exception ex) { Status.Text = ex.Message; }
    }

    private async void Preview_Click(object sender, RoutedEventArgs e)
    {
        if (!await Services.Busy.WaitAsync(0)) { Status.Text = "Başka bir işlem sürüyor."; return; }
        IsEnabled = false;
        try
        {
            var selected = Selection();
            Status.Text = "Mevcut ayarlar denetleniyor…";
            var audit = await Task.Run(() => Services.Engine.Audit(selected));
            var pending = audit.Where(x => x.State is TweakState.NotApplied or TweakState.Partial).ToArray();
            var admin = pending.Any(x => x.RequiresAdmin);
            var details = audit.Select(x =>
            {
                var state = x.State switch { TweakState.Applied => "Zaten etkin", TweakState.NotApplicable => "Uyumsuz",
                    TweakState.Error => "Okunamadı", _ => "Uygulanacak" };
                var risk = x.Tweak.Risk switch { "safe" => "Düşük", "moderate" => "Orta", _ => "Dikkat" };
                var changes = string.Join("\n", x.Actions.Select(a => $"{a.Instance.Label} • {a.Result?.Current ?? a.Error}"));
                return $"{x.Tweak.Title} • {state} • {risk} risk{(x.RequiresAdmin ? " • Yönetici" : "")}\n{x.Tweak.Description}\n{x.Tweak.Breaks ?? x.Reason}\n{changes}\n";
            }).ToArray();
            Status.Text = $"{pending.Length} değişiklik • {audit.Count - pending.Length} atlanacak.";
            if (pending.Length == 0 || (admin && !Services.Context.IsElevated))
            {
                await App.Window!.ShowErrorAsync(pending.Length == 0 ? "Değişiklik gerekmiyor" : "Yönetici olarak yeniden başlatın", string.Join("\n", details));
                return;
            }
            var apply = pending.Select(x => x.Tweak).ToArray();
            var preview = await Task.Run(() => Services.Engine.Apply(apply, new() { DryRun = true }));
            if (preview.Items.Any(i => i.Outcome != ApplyOutcome.Planned)) throw new InvalidOperationException("Durum değişti. Yeniden denetleyin.");
            var label = _smart ? $"Akıllı optimizasyon • {_advice?.Profile.Title}" : $"Profil • {Choices.SelectedItem}";
            if (!await App.Window!.ConfirmAsync(label, Status.Text + " Değiştirilen ayarlar Geri Al bölümüne kaydedilir." +
                (admin ? " Sistem geri yükleme noktası oluşturulmaya çalışılır." : ""), details, "Uygula")) return;
            var result = await Task.Run(() => Services.Engine.Apply(apply, new() { Label = label,
                CreateRestorePoint = admin, ExpectedPowerScheme = preview.PowerScheme }));
            if (_smart)
            {
                Rows.SelectedItems.Clear();
                Rows.ItemsSource = null;
                Preview.IsEnabled = false;
                Tip.Text = "Güncel önerileri görmek için tekrar analiz edin.";
            }
            Status.Text = $"{result.Items.Count(x => x.Outcome == ApplyOutcome.Applied)} adım doğrulandı. " +
                string.Join(" ", result.Notes.Concat(result.Items.Where(x => x.Outcome is ApplyOutcome.Failed or ApplyOutcome.Unverified)
                    .Select(x => x.Label + " • " + x.Message)));
        }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { IsEnabled = true; Services.Busy.Release(); }
    }
}
