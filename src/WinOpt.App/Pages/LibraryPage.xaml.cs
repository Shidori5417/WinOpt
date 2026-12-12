using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class LibraryPage : Page
{
    private readonly CancellationTokenSource _cancel = new();
    private LibraryGame[] _found = [];
    private GamePreference[] _saved = [];
    private LibraryGame? _manual;
    private bool _scanning;
    private LibraryGame? Selected => Games.SelectedItem as LibraryGame;
    private GamePreference? Preference(string? path) =>
        _saved.FirstOrDefault(p => p.Executable.Equals(path, StringComparison.OrdinalIgnoreCase));

    public LibraryPage()
    {
        InitializeComponent();
        Profiles.ItemsSource = GamePreferences.Profiles;
        Profiles.SelectedIndex = 0;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        GameWatch.Changed += UpdateButtons;
        await Scan();
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        GameWatch.Changed -= UpdateButtons;
        _cancel.Cancel();
    }

    private async void Scan_Click(object sender, RoutedEventArgs e) => await Scan();

    private async Task Scan()
    {
        if (_scanning) return;
        _scanning = true;
        UpdateButtons();
        Count.Text = "Yerel oyun kayıtları taranıyor…";
        Message.Text = "";
        try
        {
            var found = await Task.Run(() => GameLibrary.Discover(_cancel.Token));
            if (_cancel.IsCancellationRequested) return;
            _found = found;
            Reload(Selected?.Executable);
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { Count.Text = "Tarama tamamlanamadı."; Message.Text = ex.Message; }
        finally { _scanning = false; UpdateButtons(); }
    }

    private void Reload(string? select)
    {
        try { _saved = GamePreferences.Load(); }
        catch (Exception ex) { _saved = []; Message.Text = ex.Message; }
        Filter(select);
    }

    private void Search_Changed(object sender, TextChangedEventArgs e)
    {
        if (!_scanning && Games != null) Filter(Selected?.Executable);
    }

    private void Filter(string? select)
    {
        var list = _found.ToList();
        foreach (var p in _saved)
        {
            if (list.Any(g => string.Equals(g.Executable, p.Executable, StringComparison.OrdinalIgnoreCase))) continue;
            int index = list.FindIndex(g => g.Executable == null && g.Title == p.Title &&
                p.Executable.StartsWith(Path.TrimEndingDirectorySeparator(g.Folder) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase));
            if (index >= 0) list[index] = list[index] with { Executable = p.Executable };
            else list.Add(new(p.Title, "Kayıtlı", Path.GetDirectoryName(p.Executable)!, p.Executable));
        }
        if (_manual != null && !list.Any(g => string.Equals(g.Executable, _manual.Executable, StringComparison.OrdinalIgnoreCase)))
            list.Add(_manual);
        var rows = list.Where(g => g.ToString().Contains(Search.Text.Trim(), StringComparison.CurrentCultureIgnoreCase))
            .OrderByDescending(g => Preference(g.Executable) != null).ThenBy(g => g.Title).ToArray();
        Count.Text = list.Count == 0 ? "Oyun bulunamadı. Oyun ekle ile bir .exe seçin." :
            $"{rows.Length} / {list.Count} oyun • {_saved.Length} kayıtlı profil";
        Games.ItemsSource = rows;
        Games.SelectedItem = rows.FirstOrDefault(g => select != null && select.Equals(g.Executable, StringComparison.OrdinalIgnoreCase)) ?? rows.FirstOrDefault();
        Games.Visibility = rows.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        ShowSelection();
    }

    private void Game_Changed(object sender, SelectionChangedEventArgs e) => ShowSelection();
    private void ShowSelection()
    {
        var game = Selected;
        var saved = Preference(game?.Executable);
        TitleLabel.Text = game == null ? "Oyun seçilmedi" : game.Title + (saved == null ? "" : " • Kayıtlı");
        Location.Text = game == null ? "" : game.Executable ?? $"Oyun dosyasını seçin • {game.Folder}";
        Profiles.SelectedItem = saved?.Profile ?? GamePreferences.Profiles[0];
        UpdateButtons();
    }

    private void UpdateButtons()
    {
        var exe = Selected?.Executable;
        Refresh.IsEnabled = AddGame.IsEnabled = Search.IsEnabled = !_scanning;
        Profiles.IsEnabled = Choose.IsEnabled = !_scanning && Selected != null;
        Save.IsEnabled = !_scanning && exe != null;
        Forget.IsEnabled = !_scanning && Preference(exe) != null;
        Watch.IsEnabled = Save.IsEnabled && !GameWatch.Active;
        Stop.IsEnabled = GameWatch.Active;
        Session.Text = GameWatch.Status;
    }

    private void Profile_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (Profiles.SelectedItem is OptimizationProfile profile) Details.Text = profile.Description;
    }

    private async void Add_Click(object sender, RoutedEventArgs e) => await Pick(null);
    private async void Choose_Click(object sender, RoutedEventArgs e) => await Pick(Selected);
    private async Task Pick(LibraryGame? game)
    {
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FileOpenPicker(App.Window!.AppWindow.Id);
            picker.FileTypeFilter.Add(".exe");
            var file = await picker.PickSingleFileAsync();
            if (file == null || _cancel.IsCancellationRequested) return;
            var path = GamePreferences.ValidateExecutable(file.Path);
            _manual = new(game?.Title ?? Path.GetFileNameWithoutExtension(path), "Elle", Path.GetDirectoryName(path)!, path);
            Search.Text = "";
            Filter(path);
            Message.Text = Preference(path) == null ? "Oyunu listede tutmak için profilini kaydedin." : "Kayıtlı profil seçildi.";
        }
        catch (Exception ex) { Message.Text = ex.Message; }
    }

    private void Save_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is not { Executable: string path } game || Profiles.SelectedItem is not OptimizationProfile profile) return;
        try
        {
            GamePreferences.Save(path, game.Title, profile);
            _manual = null;
            Message.Text = $"{game.Title} • {profile.Title} kaydedildi. Sistem ayarları değişmedi.";
            Reload(path);
        }
        catch (Exception ex) { Message.Text = ex.Message; }
    }

    private async void Forget_Click(object sender, RoutedEventArgs e)
    {
        if (Selected is not { Executable: string path } game) return;
        try
        {
            if (!await App.Window!.ConfirmAsync("Profil kaydını kaldır", game.Title + "\nOyun dosyaları ve mevcut oturum etkilenmez.", null, "Kaydı kaldır")) return;
            GamePreferences.Remove(path);
            _manual = null;
            Message.Text = "Profil kaydı kaldırıldı.";
            Reload(path);
        }
        catch (Exception ex) { Message.Text = ex.Message; }
    }

    private async void Watch_Click(object sender, RoutedEventArgs e)
    {
        if (Selected?.Executable is not string path || Profiles.SelectedItem is not OptimizationProfile profile) return;
        try { await GameWatch.ConfirmAndWatch(path, profile); }
        catch (Exception ex) { Message.Text = ex.Message; }
    }
    private void Stop_Click(object sender, RoutedEventArgs e) => GameWatch.Stop();
    private void Go_Click(object sender, RoutedEventArgs e) => App.Window!.NavigateTo((string)((Button)sender).Tag, ((Button)sender).Tag as string == "lab" ? "game-load" : null);
}
