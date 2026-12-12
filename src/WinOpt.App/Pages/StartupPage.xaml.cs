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

    private async Task ScanAsync(string result = "")
    {
        Refresh.IsEnabled = false;
        _rows = [];
        Filter();
        Summary.Text = "Taranıyor…";
        try
        {
            _rows = await Task.Run(() => _services ? _manager.Services() : _manager.Applications());
            Filter();
            Summary.Text = result + Summary.Text;
        }
        catch (Exception ex) { Summary.Text = result + "Tarama başarısız. " + ex.Message; }
        finally { Refresh.IsEnabled = true; }
    }

    private void Filter()
    {
        var query = Search.Text.Trim();
        var shown = _rows.Where(x => (EditableOnly.IsChecked != true || x.Editable) &&
            $"{x.Title} {x.Detail} {x.ModeLabel}".Contains(query, StringComparison.CurrentCultureIgnoreCase)).ToArray();
        Entries.SelectedIndex = -1;
        Entries.ItemsSource = shown;
        Summary.Text = $"{shown.Length} / {_rows.Length} kayıt • {shown.Count(x => x.Editable)} düzenlenebilir";
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ScanAsync();
    private void Filter_Click(object sender, RoutedEventArgs e) => Filter();
    private void Search_Changed(object sender, TextChangedEventArgs e) => Filter();

    private void Entry_Changed(object sender, SelectionChangedEventArgs e)
    {
        var row = Entries.SelectedItem as StartupEntry;
        Note.Text = row == null ? "Ayrıntılar için bir kayıt seçin." : $"{row.Title} • {row.Note}";
        Editor.Visibility = row?.Editable == true ? Visibility.Visible : Visibility.Collapsed;
        if (row?.Editable != true) return;
        Modes.ItemsSource = row.Options.Select(StartupEntry.Display).ToArray();
        Modes.SelectedIndex = Array.IndexOf(row.Options, row.Mode);
    }

    private void Mode_Changed(object sender, SelectionChangedEventArgs e) =>
        Preview.IsEnabled = Entries.SelectedItem is StartupEntry row && Modes.SelectedIndex >= 0 &&
            row.Options[Modes.SelectedIndex] != row.Mode;

    private async void Preview_Click(object sender, RoutedEventArgs e)
    {
        if (Entries.SelectedItem is not StartupEntry row || Modes.SelectedIndex < 0) return;
        var win = App.Window!;
        if (!await Services.Busy.WaitAsync(0)) { Summary.Text = "Başka bir işlem sürüyor."; return; }
        try
        {
            IsEnabled = false;
            var change = row.Change(row.Options[Modes.SelectedIndex]);
            var preview = await Task.Run(() => Services.Engine.Apply([change], new ApplyOptions { DryRun = true }));
            var item = preview.Items.Single();
            if (item.Outcome != ApplyOutcome.Planned)
            {
                await ScanAsync((item.Message ?? "Kayıt değişti.") + " • ");
                return;
            }
            if (row.IsService && !Services.Context.IsElevated)
            {
                await win.ShowErrorAsync("Yönetici izni gerekiyor", change.Title + "\n" + row.Note + "\nYönetici olarak yeniden başlatın.");
                return;
            }
            if (!await win.ConfirmAsync("Başlangıç değişikliği", change.Title,
                [row.Detail, row.Note, "Önceki ayar Geri Al bölümüne kaydedilir."], "Uygula")) return;
            var result = await Task.Run(() => Services.Engine.Apply([change], new ApplyOptions { Label = change.Title }));
            var applied = result.Items.Single();
            await ScanAsync(applied.Outcome == ApplyOutcome.Applied ? "Uygulandı • " :
                (applied.Message ?? "Değişiklik yapılmadı.") + " • ");
        }
        catch (Exception ex) { await win.ShowErrorAsync("İşlem tamamlanamadı", ex.Message); }
        finally { IsEnabled = true; Services.Busy.Release(); }
    }
}
