using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
namespace WinOpt.App.Pages;

public sealed partial class AppearancePage : Page
{
    public AppearancePage()
    {
        InitializeComponent();
        Themes.SelectedIndex = (int)App.Window!.Theme;
        Themes.SelectionChanged += (_, _) =>
        {
            try { App.Window.Theme = (ElementTheme)Themes.SelectedIndex; Status.Text = "Tema kaydedildi."; }
            catch (Exception ex) { Status.Text = ex.Message; }
        };
    }
}
