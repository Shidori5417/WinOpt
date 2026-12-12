using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using WinOpt.Core.Storage;

namespace WinOpt.App.Pages;

public sealed partial class DuplicateExplorer : UserControl
{
    private DuplicateSet[] _groups = [];

    public DuplicateExplorer()
    {
        InitializeComponent();
        Order.ItemsSource = new[] { "Fazladan alan", "Kopya sayısı", "Dosya adı" };
        Order.SelectedIndex = 0;
    }

    public void SetGroups(DuplicateSet[] groups)
    {
        _groups = groups;
        Search.Text = "";
        RefreshGroups();
    }

    private void Search_Changed(object sender, TextChangedEventArgs e) => RefreshGroups();
    private void Order_Changed(object sender, SelectionChangedEventArgs e) => RefreshGroups();

    private void RefreshGroups()
    {
        if (Order is null || Order.SelectedIndex < 0) return;
        var matches = DuplicateReview.Filter(_groups, Search.Text, (DuplicateOrder)Order.SelectedIndex);
        Groups.ItemsSource = matches;
        Groups.SelectedIndex = matches.Length == 0 ? -1 : 0;
        UpdateHint();
    }

    private void Group_Changed(object sender, SelectionChangedEventArgs e)
    {
        Copies.ItemsSource = (Groups.SelectedItem as DuplicateSet)?.Copies.OrderByDescending(c => c.Modified).ToArray();
        Copies.SelectedIndex = -1;
        UpdateHint();
    }

    private void Copy_Changed(object sender, SelectionChangedEventArgs e) => UpdateHint();

    private void UpdateHint()
    {
        Save.IsEnabled = Copies.SelectedItem is AnalyzedFile;
        Hint.Text = Groups.Items.Count == 0 ? "Eşleşen grup yok."
            : Save.IsEnabled ? "Seçili kopya korunacak olarak işaretlenir. TXT tüm yolları içerir. Dosyalar silinmez."
            : $"{Groups.Items.Count:N0} grup • Sağdan korunacak kopyayı seçin. Dosyalar silinmez.";
    }

    private async void Save_Click(object sender, RoutedEventArgs e)
    {
        if (Groups.SelectedItem is not DuplicateSet group || Copies.SelectedItem is not AnalyzedFile keep) return;
        try
        {
            var picker = new Microsoft.Windows.Storage.Pickers.FileSavePicker(App.Window!.AppWindow.Id)
                { SuggestedFileName = $"WinOpt-Kopyalar-{DateTime.Now:yyyyMMdd-HHmmss}" };
            picker.FileTypeChoices.Add("Metin", new List<string> { ".txt" });
            var file = await picker.PickSaveFileAsync();
            if (file == null) return;
            var report = DuplicateReview.Report(group, keep);
            await using var stream = new FileStream(file.Path, FileMode.CreateNew, FileAccess.Write, FileShare.None);
            await stream.WriteAsync(System.Text.Encoding.UTF8.GetBytes(report));
            Hint.Text = "İnceleme listesi kaydedildi. Dosya yollarını paylaşmadan önce kontrol edin.";
        }
        catch (IOException) { Hint.Text = "Liste yazılamadı. Yazılabilir bir klasörde yeni bir dosya adı seçin."; }
        catch (Exception ex) { Hint.Text = "Liste kaydedilemedi. " + ex.Message; }
    }
}
