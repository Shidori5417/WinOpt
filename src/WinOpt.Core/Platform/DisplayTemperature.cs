using System.Runtime.InteropServices;

namespace WinOpt.Core.Platform;

internal static class DisplayTemperature
{
    // Windows SDK d3dkmthk.h. LUID is two 32-bit fields, aligned to 4 bytes.
    [StructLayout(LayoutKind.Sequential)]
    private struct Adapter
    {
        public uint Handle, LuidLow, LuidHigh, Sources, PreciseRegions;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Enumeration
    {
        public uint Count;
        public IntPtr Adapters;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Query
    {
        public uint Handle, Type;
        public IntPtr Data;
        public uint Size;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Performance
    {
        public uint PhysicalAdapterIndex;
        public ulong Frequency, MaxFrequency, MaxOverclock, MemoryBandwidth, PcieBandwidth;
        public uint FanRpm, Power, Temperature;
        public byte PowerOverride;
    }

    [DllImport("gdi32.dll")]
    private static extern int D3DKMTEnumAdapters2(ref Enumeration request);
    [DllImport("gdi32.dll")]
    private static extern int D3DKMTQueryAdapterInfo(ref Query request);
    [DllImport("gdi32.dll")]
    private static extern int D3DKMTCloseAdapter(ref uint handle);

    internal static double? Celsius(uint tenths) => tenths is > 0 and <= 1500 ? tenths / 10d : null;

    public static double? Read()
    {
        if (!OperatingSystem.IsWindows() || !Environment.Is64BitProcess) return null;
        var adapters = new Adapter[16];
        var data = new Performance[1];
        var handles = GCHandle.Alloc(adapters, GCHandleType.Pinned);
        GCHandle buffer = default;
        int opened = 0;
        try
        {
            buffer = GCHandle.Alloc(data, GCHandleType.Pinned);
            var list = new Enumeration { Count = (uint)adapters.Length, Adapters = handles.AddrOfPinnedObject() };
            if (D3DKMTEnumAdapters2(ref list) != 0) return null;
            opened = (int)Math.Min(list.Count, (uint)adapters.Length);
            double? highest = null;
            for (int i = 0; i < opened; i++)
            {
                data[0] = default;
                var query = new Query
                {
                    Handle = adapters[i].Handle, Type = 62, // KMTQAITYPE_ADAPTERPERFDATA
                    Data = buffer.AddrOfPinnedObject(), Size = (uint)Marshal.SizeOf<Performance>()
                };
                if (D3DKMTQueryAdapterInfo(ref query) == 0 && Celsius(data[0].Temperature) is double t)
                    highest = Math.Max(highest ?? t, t);
            }
            return highest;
        }
        catch (EntryPointNotFoundException) { return null; }
        catch (DllNotFoundException) { return null; }
        finally
        {
            for (int i = 0; i < opened; i++)
                D3DKMTCloseAdapter(ref adapters[i].Handle);
            if (buffer.IsAllocated) buffer.Free();
            handles.Free();
        }
    }
}
