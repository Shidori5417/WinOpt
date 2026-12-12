using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using WinOpt.Core.Platform;

namespace WinOpt.App.Pages;

public sealed partial class SecurityPage : Page
{
    public SecurityPage() => InitializeComponent();
    protected override async void OnNavigatedTo(NavigationEventArgs e) => await ReadAsync();
    private async void Refresh_Click(object sender, RoutedEventArgs e) => await ReadAsync();
    private async Task ReadAsync()
    {
        Refresh.IsEnabled = false;
        Rows.ItemsSource = null;
        Status.Text = "Koruma durumu okunuyor…";
        try
        {
            Rows.ItemsSource = await Task.Run(SecurityReport.Read);
            Status.Text = $"Son kontrol {DateTime.Now:T} • Salt okunur özet. Üçüncü taraf antivirüs yazılımları değerlendirilmez.";
        }
        catch (Exception ex) { Status.Text = ex.Message; }
        finally { Refresh.IsEnabled = true; }
    }
}
