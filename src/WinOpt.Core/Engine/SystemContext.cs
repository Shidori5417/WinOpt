using System.Net.NetworkInformation;
using System.Security.Principal;
using Microsoft.Win32;

namespace WinOpt.Core.Engine;

public sealed class AdapterInfo
{
    /// <summary>"{XXXXXXXX-...}" bicimi (registry'deki NetCfgInstanceId).</summary>
    public required string Guid { get; init; }
    public required string Name { get; init; }
    public required string Description { get; init; }
    public required bool IsUp { get; init; }
    public required bool IsWireless { get; init; }
    /// <summary>HKLM altindaki surucu sinif anahtari (gelismis ozellikler burada).</summary>
    public required string ClassKeyPath { get; init; }
}

/// <summary>Calisma ortami: Windows surumu, yetki, ag kartlari ve uygulama sonrasi yapilacaklar.</summary>
public sealed class SystemContext
{
    public const string NetClassKey = @"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}";
    private List<AdapterInfo>? _adapters;
    private static long _networkVersion;
    private long _seenVersion = -1;
    static SystemContext()
    {
        NetworkChange.NetworkAddressChanged += (_, _) => Interlocked.Increment(ref _networkVersion);
        NetworkChange.NetworkAvailabilityChanged += (_, _) => Interlocked.Increment(ref _networkVersion);
    }

    public int Build { get; }
    public string BuildString { get; }
    public bool IsElevated { get; }

    /// <summary>Uygulama/geri alma sonunda yeniden baslatilacak ag kartlari (GUID).</summary>
    public HashSet<string> AdaptersToRestart { get; } = new(StringComparer.OrdinalIgnoreCase);

    public SystemContext()
    {
        using var cv = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        var build = cv?.GetValue("CurrentBuild") as string ?? "0";
        var ubr = cv?.GetValue("UBR") is int u ? u : 0;
        Build = int.TryParse(build, out var b) ? b : 0;
        BuildString = $"{build}.{ubr}";
        using var id = WindowsIdentity.GetCurrent();
        IsElevated = new WindowsPrincipal(id).IsInRole(WindowsBuiltInRole.Administrator);
    }

    public IReadOnlyList<AdapterInfo> PhysicalAdapters
    {
        get
        {
            lock (AdaptersToRestart)
            {
                var version = Interlocked.Read(ref _networkVersion);
                if (_adapters == null || _seenVersion != version)
                {
                    _adapters = LoadAdapters();
                    _seenVersion = version;
                }
                return _adapters;
            }
        }
    }

    public IEnumerable<AdapterInfo> AdaptersFor(string forEach) => forEach switch
    {
        "physicalAdapter" => PhysicalAdapters,
        "physicalAdapterUp" => PhysicalAdapters.Where(a => a.IsUp),
        _ => throw new InvalidOperationException($"Bilinmeyen forEach: {forEach}"),
    };

    public bool CheckCondition(string condition) => condition switch
    {
        "hasWirelessAdapter" => PhysicalAdapters.Any(a => a.IsWireless),
        "hasPhysicalAdapter" => PhysicalAdapters.Count > 0,
        "hasBattery" => Platform.Native.GetSystemPowerStatus(out var status) && (status.BatteryFlag & 128) == 0,
        _ => throw new InvalidOperationException($"Bilinmeyen koşul: {condition}"),
    };

    private static List<AdapterInfo> LoadAdapters()
    {
        var nics = NetworkInterface.GetAllNetworkInterfaces()
            .ToDictionary(n => n.Id, StringComparer.OrdinalIgnoreCase);
        var list = new List<AdapterInfo>();
        using var cls = Registry.LocalMachine.OpenSubKey(NetClassKey);
        if (cls is null) return list;

        foreach (var sub in cls.GetSubKeyNames().Where(n => n.Length == 4 && n.All(char.IsDigit)))
        {
            try
            {
                using var k = cls.OpenSubKey(sub);
                if (k?.GetValue("NetCfgInstanceId") is not string guid) continue;
                var characteristics = k.GetValue("Characteristics") is int c ? c : 0;
                const int NCF_PHYSICAL = 0x4;
                if ((characteristics & NCF_PHYSICAL) == 0) continue;
                if (!nics.TryGetValue(guid, out var ni)) continue; // aygit yok / devre disi

                list.Add(new AdapterInfo
                {
                    Guid = guid.ToUpperInvariant(),
                    Name = ni.Name,
                    Description = ni.Description,
                    IsUp = ni.OperationalStatus == OperationalStatus.Up,
                    IsWireless = ni.NetworkInterfaceType == NetworkInterfaceType.Wireless80211,
                    ClassKeyPath = $@"{NetClassKey}\{sub}",
                });
            }
            catch (System.Security.SecurityException) { /* erisilemeyen alt anahtarlari atla */ }
        }
        return list;
    }
}
