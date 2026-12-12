using Microsoft.Win32;

namespace WinOpt.Core.Platform;

/// <summary>"HKLM\SOFTWARE\..." bicimindeki yollari hive + alt anahtar olarak ayirir. Her zaman 64-bit gorunum.</summary>
public static class RegistryPath
{
    private static readonly (string Prefix, RegistryHive Hive)[] Prefixes =
    {
        ("HKEY_LOCAL_MACHINE\\", RegistryHive.LocalMachine), ("HKLM\\", RegistryHive.LocalMachine),
        ("HKEY_CURRENT_USER\\", RegistryHive.CurrentUser), ("HKCU\\", RegistryHive.CurrentUser),
        ("HKEY_USERS\\", RegistryHive.Users), ("HKU\\", RegistryHive.Users),
        ("HKEY_CLASSES_ROOT\\", RegistryHive.ClassesRoot), ("HKCR\\", RegistryHive.ClassesRoot),
    };

    public static bool TryParse(string path, out RegistryHive hive, out string subKey)
    {
        foreach (var (prefix, h) in Prefixes)
        {
            if (path.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                hive = h;
                subKey = path[prefix.Length..].TrimEnd('\\');
                return subKey.Length > 0;
            }
        }
        hive = default;
        subKey = "";
        return false;
    }

    public static (RegistryHive Hive, string SubKey) Parse(string path) =>
        TryParse(path, out var h, out var s) ? (h, s) : throw new ArgumentException($"Geçersiz registry yolu: {path}");

    public static RegistryKey OpenBase(RegistryHive hive) => RegistryKey.OpenBaseKey(hive, RegistryView.Registry64);

    public static bool IsCurrentUser(string path) => TryParse(path, out var h, out _) && h == RegistryHive.CurrentUser;
}
