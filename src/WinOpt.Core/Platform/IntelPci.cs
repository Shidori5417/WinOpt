using System.Runtime.InteropServices;

namespace WinOpt.Core.Platform;

// Intel IGCL igcl_api.h, version 1.0. Use only the loader installed in System32.
public static class IntelPci
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Init
    {
        public uint Size;
        public byte Version;
        public uint AppVersion, Flags, Supported;
        public Guid Id;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Properties
    {
        public uint Size;
        public byte Version;
        public uint AddressSize;
        public byte AddressVersion;
        public uint Domain, Bus, Device, Function, SpeedSize;
        public byte SpeedVersion;
        public int Generation, Lanes;
        public long Bandwidth;
        public byte Supported, Enabled;
    }

    [DllImport("ControlLib.dll"), DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int ctlInit(ref Init args, out nint handle);
    [DllImport("ControlLib.dll"), DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int ctlEnumerateDevices(nint handle, ref uint count, [Out] nint[]? devices);
    [DllImport("ControlLib.dll"), DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int ctlPciGetProperties(nint device, ref Properties props);
    [DllImport("ControlLib.dll"), DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int ctlClose(nint handle);

    internal static string State(byte supported, byte enabled) => (supported, enabled) switch
    {
        (1, 1) => "Etkin", (1, 0) => "Destekleniyor, kapalı", (0, 0) => "Desteklenmiyor", _ => "Bilinmiyor"
    };

    [StructLayout(LayoutKind.Sequential)]
    private struct Frequency
    {
        public uint Size;
        public byte Version;
        public double Voltage, Request, Tdp, Efficient, Actual;
        public uint Reasons;
    }

    [DllImport("ControlLib.dll"), DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int ctlEnumFrequencyDomains(nint device, ref uint count, [Out] nint[]? domains);
    [DllImport("ControlLib.dll"), DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern int ctlFrequencyGetState(nint domain, ref Frequency data);

    internal static string Causes(uint reasons)
    {
        string[] labels = ["sürekli güç", "anlık güç", "akım", "ısıl sınır", "güç kaynağı", "yazılım aralığı", "donanım aralığı"];
        if (reasons == 0) return "kısıtlama yok";
        var active = labels.Where((_, i) => (reasons & (1u << i)) != 0).ToList();
        if (reasons >= 128) active.Add($"diğer bayraklar 0x{reasons & ~127u:X}");
        return string.Join(", ", active);
    }

    private static readonly object Gate = new();
    public static string Read(bool thermal = false)
    {
        lock (Gate) return Query(thermal);
    }

    private static string Query(bool thermal)
    {
        var unknown = thermal ? "Intel frekans verisi okunamadı." : "Resizable BAR • Intel sürücüsünden okunamadı. Intel DSA ile doğrulayın.";
        try
        {
            var init = new Init { Size = (uint)Marshal.SizeOf<Init>(), AppVersion = 1u << 16, Flags = 1 };
            if (ctlInit(ref init, out var handle) != 0 || handle == 0) return unknown;
            try
            {
                uint count = 0;
                if (ctlEnumerateDevices(handle, ref count, null) != 0 || count is 0 or > 64) return unknown;
                var devices = new nint[count];
                if (ctlEnumerateDevices(handle, ref count, devices) != 0) return unknown;
                var rows = new List<string>();
                foreach (var device in devices.Where(d => d != 0))
                {
                    if (thermal)
                    {
                        uint n = 0;
                        if (ctlEnumFrequencyDomains(device, ref n, null) != 0 || n is 0 or > 32) continue;
                        var domains = new nint[n];
                        if (ctlEnumFrequencyDomains(device, ref n, domains) != 0) continue;
                        for (int i = 0; i < domains.Length; i++)
                        {
                            var state = new Frequency { Size = (uint)Marshal.SizeOf<Frequency>() };
                            if (domains[i] == 0 || ctlFrequencyGetState(domains[i], ref state) != 0) continue;
                            var mhz = state.Actual >= 0 ? $"{state.Actual:N0} MHz" : "—";
                            rows.Add($"Intel GPU {Array.IndexOf(devices, device)+1} • Alan {i+1} • {mhz} • {Causes(state.Reasons)}");
                        }
                        continue;
                    }
                    var data = new Properties { Size = (uint)Marshal.SizeOf<Properties>(), Supported = 255, Enabled = 255 };
                    if (ctlPciGetProperties(device, ref data) == 0)
                        rows.Add($"Intel PCI {data.Bus:X2}:{data.Device:X2}.{data.Function}   •   Resizable BAR • {State(data.Supported, data.Enabled)}");
                }
                return rows.Count == 0 ? unknown : string.Join("\n", rows);
            }
            finally { ctlClose(handle); }
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException) { return unknown; }
    }
}
