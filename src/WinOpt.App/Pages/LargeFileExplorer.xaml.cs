using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;
using WinOpt.Core.Storage;

namespace WinOpt.App.Pages;

public sealed record LargeFileRow(AnalyzedFile File)
{
    public string Modified => File.Modified.ToLocalTime().ToString("g");
}

public sealed partial class LargeFileExplorer : UserControl
{
    private const int PageSize = 200;
    private AnalyzedFile[] _files = [];
    private LargeFileQuery? _result;
    private CancellationTokenSource? _pending;
    private int _start;
    private string _summary = "";

    public LargeFileExplorer()
    {
        InitializeComponent();
        Category.ItemsSource = new[] { "Tüm türler", "Video", "Ses", "Görsel", "Arşiv ve ISO", "Belge", "Diğer" };
        Order.ItemsSource = new[] { "En büyük önce", "En küçük önce", "En yeni önce", "En eski önce", "Uzantıya göre" };
        Category.SelectedIndex = Order.SelectedIndex = 0;
        Search.TextChanged += (_, _) => Refresh(true);
        Category.SelectionChanged += (_, _) => Refresh();
        Order.SelectionChanged += (_, _) => Refresh();
        Unloaded += (_, _) => _pending?.Cancel();
        Loaded += (_, _) => { if (_result == null) Refresh(); };
    }

    public void SetFiles(AnalyzedFile[] files)
    {
        _files = files;
        Search.Text = "";
        Category.SelectedIndex = Order.SelectedIndex = 0;
        Refresh();
    }

    private async void Refresh(bool debounce = false)
    {
        _pending?.Cancel();
        Rows.ItemsSource = null;
        _result = null;
        Previous.IsEnabled = Next.IsEnabled = false;
        var files = _files;
        if (files.Length == 0) { Summary.Text = "Boyut sınırını karşılayan dosya yok."; return; }
        var search = Search.Text;
        var category = (FileCategory)Category.SelectedIndex;
        var order = (FileOrder)Order.SelectedIndex;
        using var source = new CancellationTokenSource();
        _pending = source;
        Summary.Text = "Dosyalar listeleniyor…";
        try
        {
            if (debounce) await Task.Delay(220, source.Token);
            var result = await Task.Run(() => LargeFileQuery.Run(files, search, category, order, source.Token), source.Token);
            source.Token.ThrowIfCancellationRequested();
            _result = result;
            ShowPage(0);
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { if (!source.IsCancellationRequested) Summary.Text = "Liste oluşturulamadı. " + ex.Message; }
        finally { if (_pending == source) _pending = null; }
    }

    private void ShowPage(int start)
    {
        if (_result is not { } result) return;
        _start = start;
        int count = result.Matches.Length;
        int end = Math.Min(start + PageSize, count);
        var page = result.Matches[start..end].Select(f => new LargeFileRow(f)).ToArray();
        Rows.ItemsSource = page;
        if (page.Length > 0) Rows.ScrollIntoView(page[0], ScrollIntoViewAlignment.Leading);
        Previous.IsEnabled = start > 0;
        Next.IsEnabled = end < count;
        _summary = count == 0 ? "Eşleşen dosya yok." : $"{count:N0} dosya • {DiskCleanup.Size(result.Bytes)}";
        if (count > PageSize) _summary += $" • {start + 1:N0}–{end:N0}";
        Summary.Text = _summary;
    }

    private void Previous_Click(object sender, RoutedEventArgs e) => ShowPage(_start - PageSize);
    private void Next_Click(object sender, RoutedEventArgs e) => ShowPage(_start + PageSize);
    private void Copy_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button { Tag: string path }) return;
        try
        {
            var data = new DataPackage();
            data.SetText(path);
            Clipboard.SetContent(data);
            Summary.Text = _summary + " • Yol kopyalandı.";
        }
        catch (Exception ex) { Summary.Text = "Yol kopyalanamadı. " + ex.Message; }
    }
}
