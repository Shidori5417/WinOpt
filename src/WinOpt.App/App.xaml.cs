using Microsoft.UI.Xaml;

namespace WinOpt.App;

public partial class App : Application
{
    public static MainWindow? Window { get; private set; }

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, e) =>
        {
            e.Handled = true;
            Services.Log($"Beklenmeyen hata: {e.Exception}");
            _ = Window?.ShowErrorAsync("Beklenmeyen hata", e.Exception.Message);
        };
        AppDomain.CurrentDomain.UnhandledException += (_, e) => Services.Log($"Olumcul hata: {e.ExceptionObject}");
        TaskScheduler.UnobservedTaskException += (_, e) => { Services.Log($"Gözlenmeyen görev hatası: {e.Exception}"); e.SetObserved(); };
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        _ = Services.CatalogsReady;
        Window = new MainWindow();
        Window.Activate();
        try
        {
            if (!Services.Context.IsElevated && File.Exists(Path.Combine(AppContext.BaseDirectory, "register-command")))
                WinOpt.Core.Platform.CommandPath.Register(true, automatic: true);
        }
        catch (Exception ex) { Services.Log("PATH • " + ex.Message); }
        _ = Pages.AppearancePage.CheckAsync(true);
    }
}
