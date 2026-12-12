using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using WinOpt.Core.Platform;
namespace WinOpt.App.Pages;

public sealed partial class LabPage : Page
{
    private sealed record Test(string Title, string Hint, Func<CancellationToken, Task<string>> Read)
    {
        public override string ToString() => Title;
    }

    private readonly Test[] _tests =
    [
        new("Önce / sonra • 15 saniye", "Aynı iş yüküyle iki kez çalıştırın. Üç adet 5 saniyelik örneğin ortalaması alınır. Son 20 sonuç bu hesapta tutulur.", Baseline.Capture),
        new("Ölçüm geçmişi", "Son iki ölçüm karşılaştırılır. CPU aralığı en yüksek ve en düşük örneğin farkıdır.", _ => Task.FromResult(Baseline.History())),
        new("Oyun • CPU ve GPU yükü", "Oyuna dönün ve aynı sahneyi en az 15 saniye açık tutun. Beş örnekte sistem genelindeki yük incelenir.", GameLoad.Measure),
        new("Oyun • ekran ve kayıt analizi", "Grafik tercihlerini ve oyun araçlarını inceler. Oyun ayarları sayfasında uygulama bazlı GPU seçebilirsiniz.", _ => Task.FromResult(GameCheck.Read())),
        new("CPU ve RAM • 30 saniye", "Yükü açık tutun. Aynı isimli süreçler gruplanır. Uygulamalar kapatılmaz.", token => ResourceReport.Measure(30, token)),
        new("CPU ve RAM • 60 saniye", "Yükü açık tutun. Aynı isimli süreçler gruplanır. Uygulamalar kapatılmaz.", token => ResourceReport.Measure(60, token)),
        new("Açılış ve zamanlanmış görevler", "Windows olay günlüğünü ve görünür görevleri okur. Gecikmeler farklı açılışlardan gelebilir.", token => Task.FromResult(BootReport.Read(token))),
        new("SSD • sağlık ve TRIM", "Disklerin bildirdiği sayaçları okur. TRIM ilkesi fiziksel işlemin tamamlandığını doğrulamaz.", token => Task.FromResult(DriveReport.Read(token))),
        new("Güç • uyku ve uyandırma", "Güç planlarını, uyku engellerini ve son uyandırmayı sorgular. Bazı raporlar yönetici izni ister.", token => Task.FromResult(PowerReport.Read(token))),
        new("Isıl kısıtlama • CPU ve Intel GPU", "10 örnek alınır. Karşılaştırma için oyunu veya iş yükünü açık tutun. Donanım desteği gereklidir.", token => ThermalReport.Read(token)),
        .. NetworkTests,
    ];

    private static readonly Test[] NetworkTests =
    [
        new("Ağ • Yerel ağ ve internet", "Yerel ağ geçidine ve 1.1.1.1 adresine eş zamanlı 20 ping gönderir. Tek bir yerel geçit doğrulanamazsa yalnızca internet hedefi ölçülür. Yaklaşık 7–16 saniye sürer.", ConnectionQuality.Measure),
        new("Ağ • IPv4 çıkış ve gecikme", "Cloudflare 1.1.1.1 adresine 12 ping gönderir. UDP yolu ile ICMP yolu farklı olabilir.", token => LinkReport.Measure(false, token)),
        new("Ağ • IPv6 çıkış ve gecikme", "Cloudflare 2606:4700:4700::1111 adresine 12 ping gönderir. UDP yolu ile ICMP yolu farklı olabilir.", token => LinkReport.Measure(true, token)),
        new("Bufferbloat • Boşta", "Büyük aktarımları duraklatıp ölçün. WinOpt dosya aktarmaz. 1.1.1.1 adresine 20 ping gönderir.", token => Bufferbloat.Measure(null, token)),
        new("Bufferbloat • İndirme", "Hat hızına yakın bir indirme başlatın ve sürerken ölçün. WinOpt dosya aktarmaz. 1.1.1.1 adresine 20 ping gönderir.", token => Bufferbloat.Measure(false, token)),
        new("Bufferbloat • Yükleme", "Hat hızına yakın bir yükleme başlatın ve sürerken ölçün. WinOpt dosya aktarmaz. 1.1.1.1 adresine 20 ping gönderir.", token => Bufferbloat.Measure(true, token)),
    ];

    private CancellationTokenSource? _running;
    public LabPage()
    {
        InitializeComponent();
        Options.ItemsSource = _tests;
        Options.SelectedIndex = 0;
        Unloaded += (_, _) => _running?.Cancel();
    }
    protected override void OnNavigatedTo(Microsoft.UI.Xaml.Navigation.NavigationEventArgs e)
    {
        if (e.Parameter as string == "quality")
        {
            Heading.Text = "Bağlantı kalitesi";
            Options.ItemsSource = NetworkTests;
            Options.SelectedIndex = 0;
        }
        else if (e.Parameter as string == "game-load")
        {
            App.Window!.PendingSelection = null;
            Options.SelectedItem = _tests.First(t => t.Read == GameLoad.Measure);
        }
    }
    private void Selected(object sender, SelectionChangedEventArgs e)
    {
        if (Options.SelectedItem is Test test) { Hint.Text = test.Hint; Output.Text = ""; }
    }
    private void Cancel(object sender, RoutedEventArgs e) => _running?.Cancel();
    private async void Execute(object sender, RoutedEventArgs e)
    {
        if (_running != null || Options.SelectedItem is not Test test) return;
        using var source = new CancellationTokenSource();
        _running = source;
        Run.IsEnabled = Options.IsEnabled = false;
        Stop.IsEnabled = Ring.IsActive = true;
        Output.Text = "İnceleniyor…";
        try
        {
            var result = await Task.Run(() => test.Read(source.Token), source.Token);
            source.Token.ThrowIfCancellationRequested();
            Output.Text = result;
        }
        catch (OperationCanceledException) { Output.Text = "Durduruldu."; }
        catch (Exception ex) { Output.Text = "İşlem tamamlanamadı. " + ex.Message; }
        finally
        {
            _running = null;
            Run.IsEnabled = Options.IsEnabled = true;
            Stop.IsEnabled = Ring.IsActive = false;
        }
    }
}
