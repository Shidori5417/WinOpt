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

    public static string Read()
    {
        const string unknown = "Resizable BAR • Intel sürücüsünden okunamadı. Intel DSA ile doğrulayın.";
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
