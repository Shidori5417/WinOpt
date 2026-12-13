using Microsoft.Win32;
using System.Runtime.InteropServices;

namespace WinOpt.Core.Platform;

public static class CommandPath
{
    private const string AppKey = @"Software\Microsoft\Windows\CurrentVersion\App Paths\WinOpt.exe";
    private const string Owner = "WinOptPath";
    private const string Settings = @"Software\WinOpt";
    public static bool Enabled
    {
        get
        {
            using var key = Registry.CurrentUser.OpenSubKey(Settings);
            return IsOwner(key?.GetValue(Owner) as string, AppContext.BaseDirectory);
        }
    }

    internal static bool IsOwner(string? registered, string directory) =>
        !string.IsNullOrWhiteSpace(registered) &&
        string.Equals(Path.TrimEndingDirectorySeparator(registered), Path.TrimEndingDirectorySeparator(directory),
            StringComparison.OrdinalIgnoreCase);

    internal static string Merge(string path, string? previous, string? next)
    {
        static bool Same(string a, string b) => string.Equals(a.Trim().Trim('"').TrimEnd('\\'), b.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase);
        var parts = path.Length == 0 ? new List<string>() : path.Split(';').ToList();
        if (previous != null) parts.RemoveAll(p => Same(p, previous));
        if (next != null && !parts.Any(p => Same(p, next))) parts.Add(next);
        return string.Join(';', parts);
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, UIntPtr wParam, string name, uint flags, uint timeout, out UIntPtr result);

    public static void Register(bool enabled, bool automatic = false)
    {
        var exe = Environment.ProcessPath!;
        var dir = Path.GetDirectoryName(exe)!;
        if (!Path.GetFileName(exe).Equals("WinOpt.exe", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("WinOpt.exe gerekli.");
        if (dir.Contains(';') || dir.Contains('%') || dir.StartsWith(@"\\"))
            throw new InvalidOperationException("WinOpt’u yerel bir klasöre çıkarın.");
        using var settings = Registry.CurrentUser.CreateSubKey(Settings);
        var previous = settings.GetValue(Owner) as string;
        if (!enabled && !IsOwner(previous, dir))
            throw new InvalidOperationException("Komut kaydı değişti. Görünüm ve sürüm sayfasını yeniden açın.");
        if (automatic && (settings.GetValue("PathDisabled") is 1 ||
            (previous != null && !dir.Equals(previous, StringComparison.OrdinalIgnoreCase) &&
             File.Exists(Path.Combine(previous, "WinOpt.exe")) &&
             !dir.StartsWith(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "WinOpt", "Versions") + "\\", StringComparison.OrdinalIgnoreCase)))) return;
        using var env = Registry.CurrentUser.CreateSubKey("Environment");
        var raw = env.GetValue("Path", null, RegistryValueOptions.DoNotExpandEnvironmentNames) as string;
        using var app = Registry.CurrentUser.CreateSubKey(AppKey);
        var existing = app.GetValue("") as string;
        if (existing != null && !existing.Equals(exe, StringComparison.OrdinalIgnoreCase) &&
            (previous == null || !existing.Equals(Path.Combine(previous, "WinOpt.exe"), StringComparison.OrdinalIgnoreCase)))
            throw new InvalidOperationException("Başka bir WinOpt komutu kayıtlı. Değiştirilmedi.");
        bool added = settings.GetValue("Added") is 1;
        var path = raw ?? "";
        if (previous != null && added && (!enabled || !previous.Equals(dir, StringComparison.OrdinalIgnoreCase)))
            path = Merge(path, previous, null);
        if (enabled)
        {
            var updated = Merge(path, null, dir);
            if (updated != path) added = true;
            else if (!dir.Equals(previous, StringComparison.OrdinalIgnoreCase)) added = false;
            path = updated;
            app.SetValue("", exe);
            settings.SetValue(Owner, dir);
            settings.SetValue("Added", added ? 1 : 0);
        }
        else
        {
            app.DeleteValue("", false);
            settings.DeleteValue(Owner, false);
            settings.DeleteValue("Added", false);
        }
        settings.SetValue("PathDisabled", enabled ? 0 : 1);
        if (path == raw) return;
        env.SetValue("Path", path, raw == null ? RegistryValueKind.ExpandString : env.GetValueKind("Path"));
        SendMessageTimeout(new IntPtr(0xffff), 0x1a, UIntPtr.Zero, "Environment", 2, 1000, out _);
    }
}
