using System.Diagnostics;
using WinOpt.Core.Platform;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
namespace WinOpt.App.Pages;

public sealed partial class AppearancePage : Page
{
    public AppearancePage()
    {
        InitializeComponent();
        Command.IsChecked = CommandPath.Enabled;
        Command.IsEnabled = !Services.Context.IsElevated;
        var previous = Path.Combine(AppContext.BaseDirectory, "previous-version");
        try
        {
            if (Supported && File.Exists(previous) && Version.TryParse(File.ReadAllText(previous), out var version)
                && version < Installed && version.Build >= 0 && version.Revision == -1)
            {
                Previous = version;
                BackVersion.Content = $"Önceki sürüme dön ({version})";
                BackVersion.Visibility = Visibility.Visible;
            }
        }
        catch (Exception ex) { Services.Log(ex.Message); }
        Current.Text = $"WinOpt {Installed}";
        Automatic.IsChecked = File.Exists(Preference);
        Automatic.IsEnabled = Check.IsEnabled = Supported;
        Result.Text = Supported ? Message : "Güncelleme için WinOpt’u normal kullanıcı olarak x64 sürümünde açın.";
        Loaded += (_, _) => { Changed += Refresh; Refresh(); };
        Unloaded += (_, _) => Changed -= Refresh;
        Themes.SelectedIndex = (int)App.Window!.Theme;
        Themes.SelectionChanged += (_, _) =>
        {
            try { App.Window.Theme = (ElementTheme)Themes.SelectedIndex; Status.Text = "Tema kaydedildi."; }
            catch (Exception ex) { Status.Text = ex.Message; }
        };
    }

    static readonly string Preference = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "auto-update");
    static readonly Version Installed = new(typeof(App).Assembly.GetName().Version!.ToString(3));
    static bool Supported => !Services.Context.IsElevated && System.Runtime.InteropServices.RuntimeInformation.ProcessArchitecture == System.Runtime.InteropServices.Architecture.X64;
    readonly Version? Previous;
    static string? Prepared;
    async void BackVersion_Click(object sender, RoutedEventArgs e)
    {
        if (Previous != null) await CheckAsync(false, Previous);
    }
    static string Message = "";
    static bool Busy;
    static event Action? Changed;

    void Refresh()
    {
        BackVersion.IsEnabled = Start.IsEnabled = !Busy;
        Check.IsEnabled = Supported && !Busy;
        if (Supported) Result.Text = Message;
        Start.Visibility = Prepared == null ? Visibility.Collapsed : Visibility.Visible;
    }

    void ClearRecent_Click(object sender, RoutedEventArgs e)
    {
        NavigationHistory.Clear();
        Status.Text = "Son kullanılan sayfalar temizlendi.";
    }

    void Command_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            CommandPath.Register(Command.IsChecked == true);
            Status.Text = "Komut tercihi güncellendi. Yeni bir terminal açın.";
        }
        catch (Exception ex) { Status.Text = ex.Message; Command.IsChecked = CommandPath.Enabled; }
    }

    void Automatic_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(Preference)!);
            if (Automatic.IsChecked == true) File.WriteAllText(Preference, "enabled");
            else File.Delete(Preference);
        }
        catch (Exception ex) { Automatic.IsChecked = File.Exists(Preference); Result.Text = ex.Message; }
    }

    void Start_Click(object sender, RoutedEventArgs e)
    {
        if (Prepared == null || !Supported) return;
        try { Process.Start(new ProcessStartInfo(Prepared) { WorkingDirectory = Path.GetDirectoryName(Prepared)!, UseShellExecute = false }); }
        catch (Exception ex) { Result.Text = ex.Message; }
    }

    async void Check_Click(object sender, RoutedEventArgs e) => await CheckAsync(false);

    public static async Task CheckAsync(bool automatic, Version? target = null)
    {
        if (!Supported || Busy || (automatic && !File.Exists(Preference))) return;
        Busy = true;
        Message = "GitHub denetleniyor…";
        Changed?.Invoke();
        try
        {
            var release = await PortableUpdate.Latest(target);
            if (target == null && release.Version <= Installed) { Message = "WinOpt güncel."; return; }
            Message = $"WinOpt {release.Version} kullanılabilir.";
            var marker = Path.Combine(Path.GetDirectoryName(Preference)!, $"prepared-{release.Digest}");
            if (automatic && target == null && File.Exists(marker) && File.Exists(File.ReadAllText(marker)))
            {
                Message = $"WinOpt {release.Version} daha önce indirildi. Yeniden doğrulayıp açmak için güncellemeleri denetleyin.";
                return;
            }
            if (automatic ? !File.Exists(Preference) : !await App.Window!.ConfirmAsync(Message, "Paketi indirip ayrı bir klasöre çıkarmak ister misiniz?", null, "İndir")) return;
            Message = "Paket indiriliyor ve doğrulanıyor…";
            Changed?.Invoke();
            Prepared = await Task.Run(() => release.Prepare(Installed));
            File.WriteAllText(marker, Prepared);
            Message = $"WinOpt {release.Version} hazır. Yeni konum\n{Prepared}";
            if (!automatic && await App.Window!.ConfirmAsync("Sürüm hazır", $"WinOpt {release.Version} açılsın mı? Bu pencere açık kalır.", null, "Aç"))
                Process.Start(new ProcessStartInfo(Prepared) { WorkingDirectory = Path.GetDirectoryName(Prepared)!, UseShellExecute = false });
            if (automatic) await App.Window!.ChooseAsync("Yeni sürüm hazır", "Görünüm ve sürüm sayfasından açabilirsiniz.", "Tamam", null);
        }
        catch (Exception ex) { Message = ex.Message; }
        finally { Busy = false; Changed?.Invoke(); }
    }
}
