using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Storage;

namespace WinOpt.App.Pages;

public sealed partial class AnalysisPage : Page
{
    private readonly long[] _limits = [0, 1L << 20, 100L << 20, 500L << 20, 1L << 30];
    private CancellationTokenSource? _cancel;
    private StorageAnalysis? _analysis;
    private string _folder = "";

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
        ContentArea.Visibility = Visibility.Collapsed;
        FolderList.ItemsSource = LargeFiles.ItemsSource = Copies.ItemsSource = null;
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
            LargeFiles.ItemsSource = limit == 0 ? _analysis.Files : _analysis.Files.TakeWhile(x => x.Bytes >= limit).ToArray();
            Copies.ItemsSource = _analysis.Duplicates;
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

    private void Render()
    {
        if (_analysis is not { } a) return;
        int view = ViewMode.SelectedIndex;
        MapArea.Visibility = view == 0 ? Visibility.Visible : Visibility.Collapsed;
        LargeFiles.Visibility = view == 1 ? Visibility.Visible : Visibility.Collapsed;
        Copies.Visibility = view == 2 ? Visibility.Visible : Visibility.Collapsed;
        var summary = $"{a.Files.Length:N0} dosya • {DiskCleanup.Size(a.Files.Sum(x => x.Bytes))} • {a.Skipped} öğe atlandı";
        StatusText.Text = summary + "\n" + (view switch
        {
            1 => $"{LargeFiles.Items.Count:N0} dosya boyut sınırını karşılıyor.",
            2 when Compare.IsChecked != true => "Yinelenenleri bul seçeneğini işaretleyip tekrar analiz edin.",
            2 => $"{a.Duplicates.Length:N0} grup • Fazladan {DiskCleanup.Size(a.Duplicates.Sum(x => x.ExtraBytes))} • {a.HashSkipped} dosya karşılaştırılamadı.",
            _ => "Bir alt klasörün dağılımını görmek için satırına tıklayın."
        });
        if (view != 0) return;
        CurrentFolder.Text = _folder;
        Up.IsEnabled = _folder != a.Root;
        FolderList.ItemsSource = a.Map(_folder);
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
