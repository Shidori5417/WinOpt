using Microsoft.Win32;
using System.Security.Cryptography;
using System.ServiceProcess;
using System.Text;
using System.Text.Json.Nodes;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
using WinOpt.Core.Platform;

namespace WinOpt.Core.Handlers;

public sealed record StartupEntry(string Name, string Title, string Source, string Mode, string Status,
    string Note, string Fingerprint, bool Editable)
{
    public bool IsService => Source == "service";
    public string[] Options => !Editable ? [Mode] : IsService
        ? ["automatic", "automaticDelayed", "manual", "disabled"] : ["enabled", "disabled"];
    public static string Display(string mode) => mode switch
    {
        "automatic" => "Otomatik", "automaticDelayed" => "Gecikmeli otomatik",
        "manual" => "Elle", "disabled" => "Devre dışı", "enabled" => "Etkin", _ => "Bilinmiyor"
    };
    public string Group => Source switch
    {
        "user" or "machine" or "machine32" => "Run kayıtları",
        "folder" or "common" => "Başlangıç klasörleri",
        _ => StartupManager.ServiceGroup(Name)
    };
    public string Detail => IsService ? $"{Name} • {Status} • {Group}" : Status;
    public string AccessLabel => Editable ? ModeLabel : $"{ModeLabel} • Salt okunur";
    public string ModeLabel => Display(Mode);
    public override string ToString() => $"{Title} • {Detail} • {ModeLabel}";
    public TweakDef Change(string target)
    {
        if (!Editable || !Options.Contains(target) || target == Mode) throw new ArgumentException("Geçersiz seçim.");
        var id = "startup." + StartupManager.Hash(Source + "|" + Name);
        return new TweakDef
        {
            Id = id, Title = $"{Title} • {Display(Mode)} → {Display(target)}", ExclusiveGroup = id,
            Actions = [new JsonObject { ["type"] = "startupEntry", ["source"] = Source, ["name"] = Name,
                ["fingerprint"] = Fingerprint, ["expected"] = Mode, ["target"] = target }]
        };
    }
}

internal interface IStartupStore
{
    (StartupEntry Entry, byte[]? Bytes) Read(string source, string name);
    void Write(string source, string name, string mode, byte[]? bytes);
}

public sealed class StartupManager : IStartupStore
{
    private const string Base = @"Software\Microsoft\Windows\CurrentVersion\";
    private const string Approved = Base + @"Explorer\StartupApproved\";
    private static readonly Dictionary<string, string> Optional = new(StringComparer.OrdinalIgnoreCase)
    {
        ["Spooler"] = "Yazıcılar ve PDF yazdırma çalışmayabilir.",
        ["WSearch"] = "Dosya ve Outlook araması yavaşlayabilir veya eksik sonuç verebilir.",
        ["MapsBroker"] = "Çevrimdışı harita güncellemeleri durabilir.",
        ["lfsvc"] = "Konum kullanan uygulamalar konum alamayabilir.",
        ["PhoneSvc"] = "Telefon bağlantısı işlevleri etkilenebilir.",
        ["Fax"] = "Faks gönderme ve alma durabilir.",
        ["WMPNetworkSvc"] = "Medya kitaplığı ağ üzerinden paylaşılamayabilir.",
        ["icssvc"] = "Mobil etkin nokta kullanılamayabilir.",
        ["stisvc"] = "Tarayıcı ve kamera ile görüntü alma etkilenebilir.",
        ["XboxGipSvc"] = "Xbox aksesuarlarıyla iletişim etkilenebilir.",
        ["XblAuthManager"] = "Xbox oturumu ve oyunlara giriş etkilenebilir.",
        ["XblGameSave"] = "Oyun kayıtları bulutla eşitlenmeyebilir.",
        ["XboxNetApiSvc"] = "Xbox çok oyunculu bağlantıları etkilenebilir.",
        ["PrintNotify"] = "Yazıcı bildirimleri ve özel yazdırma iletişim kutuları etkilenebilir.",
        ["WiaRpc"] = "Kamera veya tarayıcı olayları uygulamalara iletilemeyebilir.",
        ["FrameServer"] = "Kamerayı birden fazla uygulamanın kullanması etkilenebilir.",
        ["SensorDataService"] = "Uygulamalar sensör verilerine erişemeyebilir.",
        ["SensorService"] = "Ekranın otomatik döndürülmesi çalışmayabilir.",
        ["SensrSvc"] = "Ortam ışığına göre parlaklık ayarı etkilenebilir.",
        ["PushToInstall"] = "Mağaza uygulamalarının uzaktan kurulması etkilenebilir.",
        ["RetailDemo"] = "Perakende tanıtım modu etkilenebilir.",
        ["workfolderssvc"] = "Kurumsal Çalışma Klasörleri eşitlemesi durabilir.",
        ["WalletService"] = "Cüzdan özellikleri kullanılamayabilir.",
        ["BTAGService"] = "Bluetooth kulaklıkla sesli görüşmeler etkilenebilir.",
        ["PeerDistSvc"] = "BranchCache üzerinden içerik paylaşımı etkilenebilir."
    };

    internal static string ServiceGroup(string name) => name.ToUpperInvariant() switch
    {
        "XBOXGIPSVC" or "XBLAUTHMANAGER" or "XBLGAMESAVE" or "XBOXNETAPISVC" => "Xbox",
        "SPOOLER" or "PRINTNOTIFY" or "FAX" or "STISVC" or "WIARPC" => "Yazıcı ve tarayıcı",
        "SENSORDATASERVICE" or "SENSORSERVICE" or "SENSRSVC" or "LFSVC" or "MAPSBROKER" => "Sensör ve konum",
        "FRAMESERVER" or "BTAGSERVICE" or "PHONESVC" or "WMPNETWORKSVC" => "Medya ve cihazlar",
        "ICSSVC" or "WORKFOLDERSSVC" or "PEERDISTSVC" => "Ağ ve eşitleme",
        _ => Optional.ContainsKey(name) ? "Diğer isteğe bağlı" : "Diğer servisler"
    };

    public static string Dependencies(string name)
    {
        static string ListNames(ServiceController[] services)
        {
            try { return services.Length == 0 ? "Yok" : string.Join(", ", services.Select(s => s.ServiceName).Order()); }
            finally { foreach (var service in services) service.Dispose(); }
        }
        try
        {
            using var sc = new ServiceController(name);
            return $"Gereken servisler: {ListNames(sc.ServicesDependedOn)}\nBu servise bağlı olanlar: {ListNames(sc.DependentServices)}";
        }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception or UnauthorizedAccessException)
        { return "Bağımlılıklar okunamadı."; }
    }

    internal static string Hash(string text) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(text)));
    internal static string Decode(byte[]? bytes) => bytes switch
    {
        null => "enabled",
        { Length: 12 } when BitConverter.ToUInt32(bytes) == 2 => "enabled",
        { Length: 12 } when BitConverter.ToUInt32(bytes) == 3 => "disabled",
        _ => "unknown"
    };

    internal static byte[] Encode(string mode)
    {
        var bytes = new byte[12];
        bytes[0] = mode switch { "enabled" => 2, "disabled" => 3, _ => throw new ArgumentException("Geçersiz durum.") };
        if (mode == "disabled") BitConverter.GetBytes(DateTime.UtcNow.ToFileTimeUtc()).CopyTo(bytes, 4);
        return bytes;
    }

    private static readonly (string Source, string Label, RegistryKey Hive, string Path, string Approval)[] Locations =
    [
        ("user", "Bu hesap • Run", Registry.CurrentUser, Base + "Run", "Run"),
        ("folder", "Bu hesap • Başlangıç klasörü", Registry.CurrentUser, Environment.GetFolderPath(Environment.SpecialFolder.Startup), "StartupFolder"),
        ("machine", "Tüm kullanıcılar • Run", Registry.LocalMachine, Base + "Run", "Run"),
        ("machine32", "Tüm kullanıcılar • Run32", Registry.LocalMachine, @"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", "Run32"),
        ("common", "Tüm kullanıcılar • Başlangıç klasörü", Registry.LocalMachine, Environment.GetFolderPath(Environment.SpecialFolder.CommonStartup), "StartupFolder")
    ];

    public StartupEntry[] Applications()
    {
        var rows = new List<StartupEntry>();
        foreach (var loc in Locations)
        {
            string[] names;
            if (loc.Approval == "StartupFolder")
                names = Directory.Exists(loc.Path) ? Directory.GetFiles(loc.Path).Select(f => Path.GetFileName(f))
                    .Where(n => !n.Equals("desktop.ini", StringComparison.OrdinalIgnoreCase)).ToArray() : [];
            else
            {
                using var key = loc.Hive.OpenSubKey(loc.Path);
                names = key?.GetValueNames() ?? [];
            }
            foreach (var name in names.Where(n => n.Length != 0))
            {
                try { rows.Add(Read(loc.Source, name).Entry); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException)
                { rows.Add(new(name, name, loc.Source, "unknown", loc.Label, "Kayıt okunamadı.", "", false)); }
            }
        }
        return rows.OrderByDescending(x => x.Editable).ThenBy(x => x.Title).ToArray();
    }

    public StartupEntry[] Services()
    {
        var rows = new List<StartupEntry>();
        foreach (var sc in ServiceController.GetServices())
        {
            using (sc)
            {
                try { rows.Add(ServiceEntry(sc)); }
                catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException or UnauthorizedAccessException)
                { rows.Add(new(sc.ServiceName, sc.ServiceName, "service", "unknown", "Okunamadı", "Yalnızca görüntüleme", "", false)); }
            }
        }
        return rows.OrderByDescending(x => x.Editable).ThenBy(x => x.Title).ToArray();
    }

    private static StartupEntry ServiceEntry(ServiceController sc)
    {
        var name = sc.ServiceName;
        var mode = ServiceHandler.ReadStartup(name) ?? "unknown";
        var editable = Optional.TryGetValue(name, out var note) && mode is "automatic" or "automaticDelayed" or "manual" or "disabled";
        var status = sc.Status switch
        {
            ServiceControllerStatus.Running => "Çalışıyor", ServiceControllerStatus.Stopped => "Durdu",
            ServiceControllerStatus.Paused => "Duraklatıldı", _ => "Geçişte"
        };
        return new(name, sc.DisplayName, "service", mode, status, note ?? "Yalnızca görüntüleme", Hash(name), editable);
    }

    public (StartupEntry Entry, byte[]? Bytes) Read(string source, string name)
    {
        if (source == "service")
        {
            using var sc = new ServiceController(name);
            return (ServiceEntry(sc), null);
        }
        var loc = Locations.Single(x => x.Source == source);
        string fingerprint;
        if (loc.Approval == "StartupFolder")
        {
            if (Path.GetFileName(name) != name || name.Contains(':')) throw new ArgumentException("Geçersiz dosya adı.");
            var file = new FileInfo(Path.Combine(loc.Path, name));
            if (!file.Exists) throw new InvalidOperationException("Başlangıç dosyası bulunamadı.");
            fingerprint = Hash($"{file.FullName}|{file.Length}|{file.LastWriteTimeUtc.Ticks}");
        }
        else
        {
            using var run = loc.Hive.OpenSubKey(loc.Path);
            var command = run?.GetValue(name, null, RegistryValueOptions.DoNotExpandEnvironmentNames) as string;
            if (string.IsNullOrWhiteSpace(command)) throw new InvalidOperationException("Başlangıç kaydı bulunamadı.");
            fingerprint = Hash(command);
        }
        using var key = loc.Hive.OpenSubKey(Approved + loc.Approval);
        var raw = key?.GetValue(name);
        var mode = raw is null or byte[] ? Decode(raw as byte[]) : "unknown";
        var editable = source is "user" or "folder" && mode != "unknown";
        return (new(name, name, source, mode, loc.Label, editable ? "Sonraki oturum açılışında geçerli olur."
            : "Yalnızca görüntüleme • Windows başlangıç ayarlarından kontrol edin.", fingerprint, editable), raw as byte[]);
    }

    void IStartupStore.Write(string source, string name, string mode, byte[]? bytes)
    {
        if (source == "service" && Optional.ContainsKey(name))
        {
            Native.SetServiceStartup(name, mode);
            return;
        }
        var sub = source switch { "user" => "Run", "folder" => "StartupFolder", _ => throw new InvalidOperationException("Salt okunur kayıt.") };
        using var key = Registry.CurrentUser.CreateSubKey(Approved + sub);
        if (bytes == null) key.DeleteValue(name, false);
        else key.SetValue(name, bytes, RegistryValueKind.Binary);
    }
}
