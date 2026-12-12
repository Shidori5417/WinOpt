using System.Diagnostics;
using System.Text;
using System.Text.Json;

namespace WinOpt.Core.Apps;

public sealed record OptionalApp(string Name, string Title, string Group, string Effect, string Publisher = "8wekyb3d8bbwe")
{
    public string Family => $"{Name}_{Publisher}";
    public Uri Store => new($"ms-windows-store://pdp/?PFN={Uri.EscapeDataString(Family)}");
}

public sealed record AppxEntry(string Family, string FullName, string Version, bool Removable);
public sealed record DebloatItem(OptionalApp App, AppxEntry? Package)
{
    public bool CanRemove => Package?.Removable == true;
    public string Status => Package == null ? "Kurulu değil" : CanRemove ? $"Kurulu • {Package.Version}" : "Korumalı veya kullanılamıyor";
}

internal interface IAppxSource
{
    Task<AppxEntry[]> ScanAsync();
    Task RemoveAsync(AppxEntry package);
}

public sealed class Debloat
{
    public const string Warning = "Yalnızca mevcut Windows hesabından kaldırılır. Yerel uygulama verileri silinebilir. Geri Al bu işlemi geri döndüremez. Store’dan yeniden kurulum verileri geri getirmeyebilir.";
    private static readonly OptionalApp[] Catalog =
    [
        new("Microsoft.WindowsCamera", "Kamera", "Medya", "Windows Kamera ile fotoğraf ve video çekemezsiniz."),
        new("Microsoft.Windows.Photos", "Fotoğraflar", "Medya", "Resimleri açmak ve düzenlemek için başka bir uygulama gerekebilir."),
        new("Microsoft.Paint", "Paint", "Medya", "Kaydedilmemiş çizimleri önce kaydedin."),
        new("Microsoft.ScreenSketch", "Ekran Alıntısı Aracı", "Araçlar", "Win+Shift+S ve ekran kaydı etkilenebilir."),
        new("Microsoft.WindowsCalculator", "Hesap Makinesi", "Araçlar", "Hesap geçmişi ve birim dönüştürücü kaldırılır."),
        new("Microsoft.WindowsNotepad", "Not Defteri", "Araçlar", "Kaydedilmemiş sekmeler kaybolabilir. Dosyaları önce kaydedin."),
        new("MicrosoftCorporationII.QuickAssist", "Hızlı Yardım", "Araçlar", "Bu uygulamayla uzaktan yardım alıp veremezsiniz."),
        new("Microsoft.Copilot", "Microsoft Copilot", "Üretkenlik", "Bağımsız Copilot uygulaması kaldırılır. Diğer uygulamalardaki özellikler kalabilir."),
        new("Microsoft.Whiteboard", "Microsoft Whiteboard", "Üretkenlik", "Yerel çizimleri ve panoları önce eşitleyin."),
        new("Microsoft.Office.OneNote", "OneNote for Windows 10", "Üretkenlik", "Eşitlenmemiş notlar kaybolabilir. Önce yedek alın."),
        new("MSTeams", "Microsoft Teams", "İletişim", "Masaüstü toplantıları ve iş veya okul bildirimleri etkilenir."),
        new("MicrosoftTeams", "Teams (eski kişisel sürüm)", "İletişim", "Kişisel sohbetlere bu uygulamadan erişemezsiniz."),
        new("Microsoft.People", "Kişiler", "İletişim", "Eşitlenmemiş kişileri önce dışarı aktarın."),
        new("microsoft.windowscommunicationsapps", "Posta ve Takvim", "İletişim", "Yerel posta ve takvim verilerini önce dışarı aktarın."),
        new("Microsoft.MSPaint", "Paint 3D", "Medya", "Yerel projeler kaybolabilir. Yeniden kurulum mümkün olmayabilir."),
        new("Microsoft.3DBuilder", "3D Builder", "Medya", "3B modelleri düzenlemek için başka bir araç gerekebilir."),
        new("Microsoft.BingNews", "Microsoft Haberler", "Haber ve içerik", "Haber uygulaması ve bildirimleri kaldırılır."),
        new("Microsoft.BingWeather", "Hava Durumu", "Haber ve içerik", "Uygulamadaki konumlar ve tahminler etkilenebilir."),
        new("Microsoft.MicrosoftSolitaireCollection", "Solitaire & Casual Games", "Oyun", "Eşitlenmemiş oyun ilerlemesi kaybolabilir."),
        new("Microsoft.GamingApp", "Xbox", "Oyun", "Game Pass kitaplığı ve oyun kurulumları için Xbox uygulaması gerekebilir."),
        new("Microsoft.XboxGamingOverlay", "Xbox Game Bar", "Oyun", "Win+G, oyun içi araçlar ve ekran kaydı etkilenir."),
        new("Microsoft.XboxApp", "Xbox Konsol Yardımcısı", "Oyun", "Eski Xbox konsol bağlantı özellikleri kaldırılır."),
        new("Microsoft.YourPhone", "Telefon Bağlantısı", "İletişim", "Telefondan gelen arama, mesaj ve bildirimlere bilgisayardan erişim etkilenir."),
        new("Microsoft.SkypeApp", "Skype", "İletişim", "Yerel görüşme verileri kaybolabilir."),
        new("Microsoft.OutlookForWindows", "Yeni Outlook", "İletişim", "Posta ve takvim erişimi etkilenir. Önce taslaklarınızı eşitleyin."),
        new("Microsoft.MicrosoftOfficeHub", "Microsoft 365 merkezi", "Üretkenlik", "Microsoft 365 başlangıç uygulaması kaldırılır."),
        new("Microsoft.MicrosoftStickyNotes", "Yapışkan Notlar", "Üretkenlik", "Eşitlenmemiş notlar silinebilir. Önce yedekleyin."),
        new("Microsoft.Todos", "Microsoft To Do", "Üretkenlik", "Eşitlenmemiş görevler kaybolabilir."),
        new("Microsoft.PowerAutomateDesktop", "Power Automate", "Üretkenlik", "Masaüstü otomasyonları çalışmayabilir."),
        new("Microsoft.WindowsAlarms", "Saat", "Araçlar", "Alarmlar, zamanlayıcılar ve odak oturumları etkilenir."),
        new("Microsoft.WindowsMaps", "Haritalar", "Araçlar", "Çevrimdışı harita erişimi etkilenebilir."),
        new("Microsoft.GetHelp", "Yardım Al", "Araçlar", "Bazı Windows sorun giderme bağlantıları çalışmayabilir."),
        new("Microsoft.Getstarted", "İpuçları", "Araçlar", "Windows kullanım ipuçları kaldırılır."),
        new("Microsoft.WindowsFeedbackHub", "Geri Bildirim Merkezi", "Araçlar", "Windows geri bildirim ve hata raporlama uygulaması kaldırılır."),
        new("Clipchamp.Clipchamp", "Clipchamp", "Medya", "Yerel video projelerini ve medya dosyalarını önce yedekleyin.", "yxz26nhyzhsrt"),
        new("Microsoft.ZuneMusic", "Medya Oynatıcı", "Medya", "Ses ve video dosyaları için başka bir oynatıcı gerekebilir."),
        new("Microsoft.ZuneVideo", "Filmler ve TV", "Medya", "Satın alınan içeriklere uygulama üzerinden erişim etkilenir."),
        new("Microsoft.WindowsSoundRecorder", "Ses Kaydedici", "Medya", "Yerel kayıtlarınızı önce yedekleyin."),
        new("Microsoft.MixedReality.Portal", "Karma Gerçeklik Portalı", "Medya", "Uyumlu başlıklar için gereken portal kaldırılır."),
        new("Microsoft.Microsoft3DViewer", "3B Görüntüleyici", "Medya", "3B dosyaları açmak için başka bir uygulama gerekebilir.")
    ];

    private readonly IAppxSource _source;
    private readonly DebloatHistory? _history;
    public Debloat() : this(new WindowsAppxSource(), new DebloatHistory()) { }
    internal Debloat(IAppxSource source, DebloatHistory? history = null) => (_source, _history) = (source, history);

    public async Task<DebloatItem[]> ScanAsync()
    {
        var installed = (await _source.ScanAsync().ConfigureAwait(false)).ToLookup(p => p.Family, StringComparer.OrdinalIgnoreCase);
        return Catalog.Select(app =>
        {
            var matches = installed[app.Family].ToArray();
            var package = matches.Length switch
            {
                0 => null,
                1 => matches[0],
                _ => matches[0] with { Removable = false }
            };
            return new DebloatItem(app, package);
        }).OrderByDescending(x => x.CanRemove).ThenBy(x => x.App.Group).ThenBy(x => x.App.Title).ToArray();
    }

    public async Task RemoveAsync(DebloatItem choice, string? profile = null)
    {
        if (!choice.CanRemove || !Catalog.Contains(choice.App))
            throw new InvalidOperationException("Bu paket kaldırma listesinde değil.");
        var entry = new RemovalRecord(Guid.NewGuid(), DateTimeOffset.Now, choice.App.Title, choice.App.Family,
            choice.Package!.Version, profile ?? "Elle seçim", "Doğrulanmadı", null);
        _history?.Save(entry);
        var requested = false;
        try
        {
            var current = (await ScanAsync().ConfigureAwait(false)).Single(x => x.App == choice.App);
            if (current != choice) throw new InvalidOperationException("Paket değişti. Yeniden tarayın.");
            requested = true;
            await _source.RemoveAsync(current.Package!).ConfigureAwait(false);
            if ((await ScanAsync().ConfigureAwait(false)).Any(x => x.App == choice.App && x.Package != null))
                throw new InvalidOperationException("Kaldırma doğrulanamadı. Paket hâlâ kurulu.");
        }
        catch (Exception ex)
        {
            _history?.Save(entry with { Status = requested ? "Doğrulanmadı" : "Atlandı", Error = ex.Message });
            throw;
        }
        try { _history?.Save(entry with { Status = "Kaldırıldı" }); }
        catch (Exception ex) { throw new IOException("Uygulama kaldırıldı ancak geçmiş güncellenemedi.", ex); }
    }
}

internal sealed class WindowsAppxSource : IAppxSource
{
    // Both paths use the same eligibility test. Package identifiers are data, never script text.
    private const string Script = """
        $ErrorActionPreference = 'Stop'
        [Console]::OutputEncoding = [Text.Encoding]::UTF8
        $packages = @(Get-AppxPackage -PackageTypeFilter Main)
        function Test-Removable($p) {
            ($p.NonRemovable -eq $false -and $p.IsFramework -eq $false -and
                $p.IsResourcePackage -eq $false -and $p.IsDevelopmentMode -eq $false -and
                $p.IsPartiallyStaged -eq $false -and $p.SignatureKind -eq 'Store' -and $p.Status -eq 'Ok')
        }
        """;

    public async Task<AppxEntry[]> ScanAsync()
    {
        var json = await RunAsync("""
            $rows = @(foreach ($p in $packages) {
                [PSCustomObject]@{ Family=$p.PackageFamilyName; FullName=$p.PackageFullName
                    Version="$($p.Version)"; Removable=(Test-Removable $p) }
            })
            ConvertTo-Json -InputObject $rows -Compress
            """, null).ConfigureAwait(false);
        return JsonSerializer.Deserialize<AppxEntry[]>(json) ?? throw new InvalidOperationException("Paket listesi okunamadı.");
    }

    public Task RemoveAsync(AppxEntry package) => RunAsync("""
        $targets = @($packages | Where-Object { $_.PackageFamilyName -eq $env:WINOPT_FAMILY })
        if ($targets.Count -ne 1 -or $targets[0].PackageFullName -ne $env:WINOPT_FULLNAME -or
            !(Test-Removable $targets[0])) { throw 'Paket değişti veya korumalı.' }
        Remove-AppxPackage -Package $targets[0].PackageFullName -ErrorAction Stop
        """, package);

    private static async Task<string> RunAsync(string operation, AppxEntry? package)
    {
        var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"))
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true,
            RedirectStandardError = true, StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8
        };
        foreach (var arg in new[] { "-NoProfile", "-NonInteractive", "-Command", Script + "\n" + operation })
            start.ArgumentList.Add(arg);
        if (package != null)
        {
            start.Environment["WINOPT_FAMILY"] = package.Family;
            start.Environment["WINOPT_FULLNAME"] = package.FullName;
        }
        using var process = Process.Start(start) ?? throw new InvalidOperationException("PowerShell başlatılamadı.");
        var output = process.StandardOutput.ReadToEndAsync();
        var errors = process.StandardError.ReadToEndAsync();
        await process.WaitForExitAsync().ConfigureAwait(false);
        var error = await errors.ConfigureAwait(false);
        if (process.ExitCode != 0) throw new InvalidOperationException(error.Trim());
        return await output.ConfigureAwait(false);
    }
}
