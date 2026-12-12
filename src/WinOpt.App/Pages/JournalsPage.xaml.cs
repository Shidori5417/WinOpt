using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;

namespace WinOpt.App.Pages;

public sealed partial class JournalsPage : Page
{
    public JournalsPage() => InitializeComponent();

    protected override void OnNavigatedTo(NavigationEventArgs e) => Load();

    private void Load()
    {
        var store = Services.Engine.Journals;
        DirText.Text = $"Kayıt klasörü: {store.Directory}";
        var items = new List<JournalItem>();
        foreach (var f in store.ListActive())
        {
            try
            {
                var j = store.Load(f.FullName);
                var tweaks = j.Entries.Select(x => x.TweakId).Distinct().ToList();
                items.Add(new JournalItem
                {
                    Path = f.FullName,
                    CreatedAt = j.CreatedAt,
                    Label = j.Label,
                    Count = j.Entries.Count,
                    Build = j.WindowsBuild,
                    Preview = string.Join(", ", tweaks.Select(id => Services.Tweaks.AllTweaks.FirstOrDefault(t => t.Id == id)?.Title ?? j.Entries.First(x => x.TweakId == id).Label)),
                });
            }
            catch (Exception ex) { Services.Log($"Journal okunamadı{f.FullName}: {ex.Message}"); }
        }
        ItemsList.ItemsSource = items;
        EmptyText.Visibility = items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void Revert_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button { Tag: string path }) return;
        var win = App.Window!;
        WinOpt.Core.Engine.JournalFile journal;
        try { journal = Services.Engine.Journals.Load(path); }
        catch (Exception ex) { await win.ShowErrorAsync("Kayıt okunamadı", ex.Message); Load(); return; }

        var titles = Services.Tweaks.AllTweaks.ToDictionary(t => t.Id, t => t.Title);
        var needsAdmin = journal.Entries.Any(x => x.Action["path"]?.ToString() is { } p && !p.StartsWith("HKCU", StringComparison.OrdinalIgnoreCase))
                         || journal.Entries.Any(x => x.Action["type"]?.ToString() == "startupEntry"
                             ? x.Action["source"]?.ToString() == "service"
                             : x.Action["type"]?.ToString() is not ("registry" or "gpuPreference"));
        var warn = needsAdmin && !Services.Context.IsElevated ? " Yönetici değilsiniz: sistem genelindeki değişiklikler geri alınamayabilir." : "";
        var lines = journal.Entries.GroupBy(x => x.TweakId)
            .Select(g => $"• {titles.GetValueOrDefault(g.Key, g.First().Label)}{(g.Count() > 1 ? $"  ({g.Count()} adım)" : "")}");
        if (!await win.ConfirmAsync("Geri al", $"{journal.Entries.Count} değişiklik eski değerine döndürülecek.{warn}", lines, "Evet, geri al"))
            return;
        if (!await Services.Busy.WaitAsync(0)) { await win.ShowErrorAsync("İşlem sürüyor", "Başka bir işlem devam ediyor."); return; }
        Busy.IsActive = true;
        try
        {
            var r = await Task.Run(() => Services.Engine.Revert(path));
            foreach (var i in r.Items) Services.Log($"Geri alma {(i.Success ? "OK" : "HATA")} {i.Label} {i.Message}");
            var failed = r.Items.Where(i => !i.Success).ToList();
            ResultBar.Severity = failed.Count == 0 ? InfoBarSeverity.Success : InfoBarSeverity.Warning;
            ResultBar.Title = failed.Count == 0 ? "Geri alındı" : "Bazı maddeler geri alınamadı";
            ResultBar.Message = failed.Count == 0
                ? $"{r.Items.Count} değişiklik eski haline döndürüldü."
                : string.Join("\n", failed.Select(i => $"{i.Label}: {i.Message}")) + "\nKayıt dosyası yerinde bırakıldı; tekrar deneyebilirsiniz.";
            ResultBar.IsOpen = true;
        }
        catch (Exception ex) { await win.ShowErrorAsync("Geri alma hatası", ex.Message); }
        finally
        {
            Busy.IsActive = false;
            Services.Busy.Release();
            Load();
        }
    }
}
