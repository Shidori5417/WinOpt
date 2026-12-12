using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Engine;
using WinOpt.Core.Handlers;

namespace WinOpt.App.Pages;

public sealed partial class StartupPage : Page
{
    private readonly StartupManager _manager = new();
    private StartupEntry[] _rows = [];
    private bool _services;
    public StartupPage() => InitializeComponent();

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        _services = e.Parameter as string == "services";
        Heading.Text = _services ? "Servisler" : "Başlangıç uygulamaları";
        Intro.Text = _services
            ? "Seçili servislerin başlangıç türünü yönetici olarak değiştirebilirsiniz. Çalışan servisler durdurulmaz."
            : "Run kayıtları ve başlangıç klasörleri listelenir. Diğer uygulamaları Windows ayarlarından yönetin.";
        SettingsLink.Visibility = _services ? Visibility.Collapsed : Visibility.Visible;
        await ScanAsync();
    }

    private bool _loading;
    private StartupEntry[] Selected => Entries.SelectedItems.Cast<StartupEntry>().ToArray();

    private async Task ScanAsync(string result = "")
    {
        Refresh.IsEnabled = false;
        _loading = true;
        var group = Groups.SelectedItem as string;
        var state = States.SelectedItem as string;
        _rows = [];
        Filter();
        Summary.Text = "Taranıyor…";
        try
        {
            _rows = await Task.Run(() => _services ? _manager.Services() : _manager.Applications());
            var groups = _rows.Select(x => x.Group).Distinct().Order().Prepend("Tüm gruplar").ToArray();
            var states = _rows.SelectMany(x => x.IsService ? new[] { x.ModeLabel, x.Status } : [x.ModeLabel])
                .Distinct().Order().Prepend("Tüm durumlar").ToArray();
            Groups.ItemsSource = groups;
            States.ItemsSource = states;
            Groups.SelectedIndex = Math.Max(0, Array.IndexOf(groups, group));
            States.SelectedIndex = Math.Max(0, Array.IndexOf(states, state));
            Filter();
            Summary.Text = result + Summary.Text;
        }
        catch (Exception ex) { Summary.Text = result + "Tarama başarısız. " + ex.Message; }
        finally { Refresh.IsEnabled = true; _loading = false; }
    }

    private void Filter()
    {
        var shown = StartupSelection.Filter(_rows, Search.Text,
            Groups.SelectedIndex > 0 ? Groups.SelectedItem as string : null,
            States.SelectedIndex > 0 ? States.SelectedItem as string : null, EditableOnly.IsChecked == true);
        Entries.SelectedItems.Clear();
        Entries.ItemsSource = shown;
        Summary.Text = $"{shown.Length} / {_rows.Length} kayıt • {shown.Count(x => x.Editable)} düzenlenebilir";
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ScanAsync();
    private void Filter_Click(object sender, RoutedEventArgs e) => Filter();
    private void Search_Changed(object sender, TextChangedEventArgs e) => Filter();
    private void Option_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_loading) Filter();
    }

    private void Clear_Click(object sender, RoutedEventArgs e) => Entries.SelectedItems.Clear();
    private void Select_Click(object sender, RoutedEventArgs e)
    {
        Entries.SelectedItems.Clear();
        foreach (var row in Entries.Items.Cast<StartupEntry>().Where(r => r.Editable))
            Entries.SelectedItems.Add(row);
    }

    private void Entry_Changed(object sender, SelectionChangedEventArgs e)
    {
        var rows = Selected;
        var editable = rows.Length > 0 && rows.All(x => x.Editable);
        Note.Text = rows.Length switch
        {
            0 => "Bir veya daha fazla kayıt seçin.",
            1 => $"{rows[0].Title} • {rows[0].Note}",
            _ when !editable => "Devam etmek için salt okunur kayıtları seçimden çıkarın.",
            _ => $"{rows.Length} kayıt seçildi. Zaten hedef durumda olanlar atlanır."
        };
        Editor.Visibility = editable ? Visibility.Visible : Visibility.Collapsed;
        Modes.SelectedIndex = -1;
        Preview.IsEnabled = false;
        if (!editable) return;
        Modes.ItemsSource = rows[0].Options.Select(StartupEntry.Display).ToArray();
        Modes.PlaceholderText = "Hedef türü seçin";
        if (rows.All(x => x.Mode == rows[0].Mode))
            Modes.SelectedIndex = Array.IndexOf(rows[0].Options, rows[0].Mode);
    }

    private void Mode_Changed(object sender, SelectionChangedEventArgs e)
    {
        var rows = Selected;
        var target = rows.FirstOrDefault()?.Options.ElementAtOrDefault(Modes.SelectedIndex);
        var count = target == null ? 0 : rows.Count(r => r.Mode != target);
        Preview.IsEnabled = count > 0 && rows.All(r => r.Editable);
        Preview.Content = count > 0 ? $"Önizle ({count})" : "Önizle";
    }

    private async void Preview_Click(object sender, RoutedEventArgs e)
    {
        var rows = Selected;
        if (rows.Length == 0 || Modes.SelectedIndex < 0) return;
        var win = App.Window!;
        if (!await Services.Busy.WaitAsync(0)) { Summary.Text = "Başka bir işlem sürüyor."; return; }
        try
        {
            IsEnabled = false;
            var plan = StartupSelection.Plan(rows, rows[0].Options[Modes.SelectedIndex]);
            if (plan.Length == 0) return;
            var changes = plan.Select(x => x.Change).ToArray();
            var preview = await Task.Run(() => Services.Engine.Apply(changes, new ApplyOptions { DryRun = true }));
            if (preview.Items.Count != changes.Length || preview.Items.Any(i => i.Outcome != ApplyOutcome.Planned))
            {
                var issue = preview.Items.FirstOrDefault(i => i.Outcome != ApplyOutcome.Planned);
                await ScanAsync((issue?.Message ?? "Kayıt değişti. Seçimi yenileyin.") + " • ");
                return;
            }
            var lines = await Task.Run(() => plan.Select(x =>
                $"{x.Change.Title}\n{x.Row.Detail}\n{x.Row.Note}" +
                (x.Row.IsService ? "\n" + StartupManager.Dependencies(x.Row.Name) : "") + "\n").ToArray());
            if (_services && !Services.Context.IsElevated)
            {
                await win.ChooseAsync("Yönetici izni gerekiyor",
                    "Uygulamak için yönetici olarak yeniden başlatın.\n\n" + string.Join("\n", lines), "Tamam", null);
                return;
            }
            var title = _services ? "Servisler" : "Başlangıç uygulamaları";
            if (!await win.ConfirmAsync(title,
                $"{plan.Length} değişiklik yapılacak. Başarılı işlemler tek bir Geri Al kaydında saklanır.",
                lines, "Uygula")) return;
            var label = changes.Length == 1 ? changes[0].Title : $"{title} • {changes.Length} değişiklik";
            var result = await Task.Run(() => Services.Engine.Apply(changes, new ApplyOptions { Label = label }));
            var issues = result.Items.Where(i => i.Outcome != ApplyOutcome.Applied).ToArray();
            await ScanAsync($"{result.Items.Count - issues.Length} / {changes.Length} uygulandı • ");
            if (issues.Length > 0)
                await win.ShowErrorAsync("Uygulanamayan kayıtlar", string.Join("\n",
                    issues.Select(i => $"{i.Label} • {i.Message ?? "Durum değişti."}")));
        }
        catch (Exception ex) { await win.ShowErrorAsync("İşlem tamamlanamadı", ex.Message); }
        finally { IsEnabled = true; Services.Busy.Release(); }
    }
}
