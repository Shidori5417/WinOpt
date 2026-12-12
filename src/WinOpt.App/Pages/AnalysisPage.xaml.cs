using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Storage;

namespace WinOpt.App.Pages;

public sealed partial class AnalysisPage : Page
{
    private readonly long[] _limits = [0, 1L << 20, 100L << 20, 500L << 20, 1L << 30];
    private CancellationTokenSource? _cancel;
    private StorageAnalysis? _analysis;
    private string _folder = "";
    private FolderShare[] _shares = [];
    private bool _list;
    private long _total;

    public AnalysisPage()
    {
        InitializeComponent();
        Limit.ItemsSource = new[] { "Tümü", "1 MiB", "100 MiB", "500 MiB", "1 GiB" };
        Limit.SelectedIndex = 2;
        ViewMode.ItemsSource = new[] { "Klasör boyutu haritası", "Büyük dosyalar", "Yinelenen dosyalar" };
        ViewMode.SelectedIndex = 0;
        Reset();
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e) => _cancel?.Cancel();

    private void Reset()
    {
        _analysis = null;
        _shares = [];
        Tiles.Children.Clear();
        ContentArea.Visibility = Visibility.Collapsed;
        FolderList.ItemsSource = null;
        LargeFiles.SetFiles([]);
        Copies.SetGroups([]);
        StatusText.Text = "Boyut sınırı büyük dosyalara ve kopyalara uygulanır. Harita tüm taranan dosyaları kapsar.";
    }

    private void Input_Changed(object sender, TextChangedEventArgs e) => Reset();
    private void Limit_Changed(object sender, SelectionChangedEventArgs e) => Reset();
    private void Compare_Click(object sender, RoutedEventArgs e) => Reset();
    private void View_Changed(object sender, SelectionChangedEventArgs e) => Render();

    private async void Browse_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FolderPicker(App.Window!.AppWindow.Id);
            var item = await picker.PickSingleFolderAsync();
            if (item != null) Location.Text = item.Path;
        }
        catch (Exception ex) { StatusText.Text = "Klasör yolunu elle girebilirsiniz. " + ex.Message; }
    }

    private async void Run_Click(object sender, RoutedEventArgs e)
    {
        if (_cancel != null) { _cancel.Cancel(); return; }
        Reset();
        var path = Location.Text.Trim().Trim('"');
        if (!Path.IsPathFullyQualified(path)) { StatusText.Text = "Tam klasör yolunu girin."; return; }
        var limit = _limits[Limit.SelectedIndex];
        var compare = Compare.IsChecked == true;
        using var source = new CancellationTokenSource();
        _cancel = source;
        Browse.IsEnabled = Location.IsEnabled = Limit.IsEnabled = Compare.IsEnabled = false;
        Run.Content = "Durdur";
        StatusText.Text = "Klasörler taranıyor…";
        var progress = new Progress<string>(text => { if (_cancel == source) StatusText.Text = text; });
        try
        {
            _analysis = await Task.Run(() => DiskCleanup.Analyze(path, limit, compare, source.Token, progress));
            _folder = _analysis.Root;
            _total = _analysis.Files.Sum(f => f.Bytes);
            _list = false;
            LargeFiles.SetFiles(limit == 0 ? _analysis.Files : _analysis.Files.TakeWhile(x => x.Bytes >= limit).ToArray());
            Copies.SetGroups(_analysis.Duplicates);
            ContentArea.Visibility = Visibility.Visible;
            Render();
        }
        catch (OperationCanceledException) { StatusText.Text = "Tarama durduruldu."; }
        catch (Exception ex) { StatusText.Text = "Analiz tamamlanamadı. " + ex.Message; }
        finally
        {
            _cancel = null;
            Browse.IsEnabled = Location.IsEnabled = Limit.IsEnabled = Compare.IsEnabled = true;
            Run.Content = "Analiz et";
        }
    }

    private async void Render()
    {
        if (_analysis is not { } a) return;
        int view = ViewMode.SelectedIndex;
        MapArea.Visibility = view == 0 ? Visibility.Visible : Visibility.Collapsed;
        LargeFiles.Visibility = view == 1 ? Visibility.Visible : Visibility.Collapsed;
        Copies.Visibility = view == 2 ? Visibility.Visible : Visibility.Collapsed;
        var summary = $"{a.Files.Length:N0} dosya • {DiskCleanup.Size(_total)} • {a.Skipped} öğe atlandı";
        StatusText.Text = summary + "\n" + (view switch
        {
            1 => "Arama ve tür filtresi seçtiğiniz boyut sınırını karşılayan dosyalara uygulanır.",
            2 when Compare.IsChecked != true => "Yinelenenleri bul seçeneğini işaretleyip tekrar analiz edin.",
            2 => $"{a.Duplicates.Length:N0} grup • Fazladan {DiskCleanup.Size(a.Duplicates.Sum(x => x.ExtraBytes))} • {a.HashSkipped} dosya karşılaştırılamadı.",
            _ => "Alt klasörleri açmak için bir klasör seçin. Küçük öğelerin tamamını listede görebilirsiniz."
        });
        if (view != 0) return;
        CurrentFolder.Text = _folder;
        Up.IsEnabled = _folder != a.Root;
        var folder = _folder;
        Tiles.Children.Clear();
        FolderList.ItemsSource = null;
        _shares = [];
        var shares = await Task.Run(() => a.Map(folder));
        if (a != _analysis || folder != _folder || ViewMode.SelectedIndex != 0) return;
        _shares = shares;
        FolderList.ItemsSource = shares;
        if (shares.Length == 0) StatusText.Text = summary + "\nBu klasörde gösterilebilecek dosya yok.";
        ShowMap();
    }

    private void SwitchMap_Click(object sender, RoutedEventArgs e)
    {
        _list = !_list;
        ShowMap();
    }

    private void ShowMap()
    {
        SwitchMap.IsEnabled = _shares is [{ Bytes: > 0 }, ..];
        bool list = _list || !SwitchMap.IsEnabled;
        SwitchMap.Content = list ? "Haritayı göster" : "Listeyi göster";
        FolderList.Visibility = list ? Visibility.Visible : Visibility.Collapsed;
        Tiles.Visibility = list ? Visibility.Collapsed : Visibility.Visible;
        DrawMap();
    }

    private void Tiles_SizeChanged(object sender, SizeChangedEventArgs e) => DrawMap();

    private void DrawMap()
    {
        Tiles.Children.Clear();
        if (Tiles.Visibility != Visibility.Visible) return;
        var colors = new[] { 0x125679, 0x17675F, 0x554A91, 0x784065, 0x36588D };
        int i = 0;
        foreach (var tile in StorageMap.Layout(_shares, Tiles.ActualWidth, Tiles.ActualHeight))
        {
            if (tile.Width < 10 || tile.Height < 10) continue;
            var rgb = tile.Folder == null ? 0x434C57 : colors[i++ % colors.Length];
            var name = tile.Folder?.Name ?? "Diğer klasörler ve dosyalar";
            var description = name + " • " + (tile.Folder?.Summary ?? DiskCleanup.Size(tile.Bytes));
            var button = new Button
            {
                Width = tile.Width - 3, Height = tile.Height - 3, MinWidth = 0, MinHeight = 0,
                Padding = new Thickness(3), HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Background = new SolidColorBrush(Windows.UI.Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb)),
                RequestedTheme = ElementTheme.Dark,
                Content = new TextBlock { Text = tile.Height >= 55 ? name + "\n" + DiskCleanup.Size(tile.Bytes) : name,
                    TextTrimming = TextTrimming.CharacterEllipsis, TextAlignment = TextAlignment.Center }
            };
            ToolTipService.SetToolTip(button, description);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, description);
            button.Click += (_, _) =>
            {
                if (tile.Folder is { Direct: false } child) { _folder = child.FullPath; Render(); }
                else { _list = true; ShowMap(); }
            };
            Canvas.SetLeft(button, tile.X);
            Canvas.SetTop(button, tile.Y);
            Tiles.Children.Add(button);
        }
    }

    private void Folder_Click(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is not FolderShare { Direct: false } entry) return;
        _folder = entry.FullPath;
        Render();
    }

    private void Up_Click(object sender, RoutedEventArgs e)
    {
        if (_analysis == null || _folder == _analysis.Root) return;
        _folder = Path.GetDirectoryName(_folder)!;
        Render();
    }
}
