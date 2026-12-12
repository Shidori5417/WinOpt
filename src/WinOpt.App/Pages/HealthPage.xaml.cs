using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class HealthPage : Page
{
    private static string _last = "Tarama ve onarım araçları yönetici izni gerektirir.";
    private readonly MaintenanceTask[] _tasks = Enum.GetValues<MaintenanceTask>();

    public HealthPage()
    {
        InitializeComponent();
        Tools.ItemsSource = _tasks.Select(t => SystemHealth.Command(t).Title).ToArray();
        Tools.SelectedIndex = 0;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e) => await ReadAsync();
    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ReadAsync();
    private async Task ReadAsync()
    {
        Refresh.IsEnabled = false;
        Summary.Text = "Olay günlüğü ve bakım durumu okunuyor…";
        try { Summary.Text = string.Join("\n", await Task.Run(SystemHealth.Read)); }
        catch (Exception ex) { Summary.Text = ex.Message; }
        finally { Refresh.IsEnabled = true; Output.Text = _last; }
    }

    private async void Run_Click(object sender, RoutedEventArgs e)
    {
        if (!await Services.Busy.WaitAsync(0)) { Output.Text = "Başka bir işlem sürüyor."; return; }
        try
        {
            var task = _tasks[Tools.SelectedIndex];
            var command = SystemHealth.Command(task);
            var message = command.Repairs
                ? "Windows sistem dosyaları değişebilir. İnternet ve yeniden başlatma gerekebilir. WinOpt bu onarımı geri alamaz."
                : "Bu işlem sistem bütünlüğünü kontrol eder. Dosya onarımı yapmaz.";
            var line = command.Executable + " " + command.Arguments;
            if (!Services.Context.IsElevated)
            {
                await App.Window!.ShowErrorAsync("Yönetici izni gerekiyor", $"{message}\n{line}\nWindows bakım araçlarını kullanmak için WinOpt’u yönetici olarak başlatın.");
                return;
            }
            if (!await App.Window!.ConfirmAsync(command.Title, message, new[] { line, "İşlem uzun sürebilir. Tamamlanana kadar uygulamayı kapatmayın." },
                command.Repairs ? "Onarımı başlat" : "Kontrol et")) return;
            Tools.IsEnabled = Run.IsEnabled = false;
            Progress.IsActive = true;
            Output.Text = _last = line + " çalışıyor…";
            try
            {
                var result = await SystemHealth.RunAsync(task);
                _last = $"{line} • Çıkış kodu {result.Code}\n{result.Output}";
            }
            catch (Exception ex) { _last = ex.Message; }
            Output.Text = _last;
        }
        finally
        {
            Tools.IsEnabled = Run.IsEnabled = true;
            Progress.IsActive = false;
            Services.Busy.Release();
        }
    }
}
