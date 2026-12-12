using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace WinOpt.Core.Storage;

public sealed record DiskVolume(string Name, long Total, long Free)
{
    public double Percent => Total > 0 ? (Total - Free) * 100d / Total : 0;
    public string Summary => $"{Name}   %{Percent:N0} dolu   •   {DiskCleanup.Size(Free)} boş / {DiskCleanup.Size(Total)}";
}

public sealed class CleanupFile
{
    internal CleanupFile(string path, string group, long length, DateTime modified, ulong id, uint volume)
    {
        Path = path;
        Group = group;
        Length = length;
        Modified = modified;
        Id = id;
        Volume = volume;
    }
    public string Path { get; }
    public string Group { get; }
    public long Length { get; }
    public DateTime Modified { get; }
    internal ulong Id { get; }
    internal uint Volume { get; }
    public string Name => System.IO.Path.GetFileName(Path);
    public string Detail => $"{Group} • {Modified.ToLocalTime():g} • {Path}";
    public string SizeLabel => DiskCleanup.Size(Length);
    public override string ToString() => $"{Path} • {SizeLabel}";
}

public sealed record CleanupScan(CleanupFile[] Files, int Skipped);
public sealed record CleanupResult(int Deleted, long Bytes, int Skipped)
{
    public bool HistoryFailed { get; init; }
}

public sealed partial class DiskCleanup
{
    private readonly string _local;
    private readonly (string Folder, string Group)[] _folders =
        [("Temp", "Geçici dosyalar"), ("CrashDumps", "Çökme dökümleri"), ("D3DSCache", "DirectX önbelleği")];

    public DiskCleanup() : this(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)) { }
    internal DiskCleanup(string local)
    {
        if (!Path.IsPathFullyQualified(local) || !Path.GetPathRoot(local)!.EndsWith(@":\"))
            throw new ArgumentException("Yerel kullanıcı klasörü bulunamadı.");
        _local = Path.TrimEndingDirectorySeparator(local);
    }

    public static string Size(long bytes)
    {
        string[] units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
        double n = bytes;
        int i = 0;
        while (n >= 1024 && i < units.Length - 1) { n /= 1024; i++; }
        return i == 0 ? $"{bytes} B" : $"{n:N1} {units[i]}";
    }

    public static DiskVolume[] Volumes()
    {
        var result = new List<DiskVolume>();
        foreach (var drive in DriveInfo.GetDrives())
        {
            try
            {
                if (drive.DriveType == DriveType.Fixed && drive.IsReady)
                    result.Add(new(drive.Name, drive.TotalSize, drive.TotalFreeSpace));
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
        return result.ToArray();
    }

    private const FileAttributes Excluded = FileAttributes.ReparsePoint | FileAttributes.System |
        FileAttributes.Offline | FileAttributes.Encrypted;

    private static DateTime Cutoff(int days) => days is 7 or 14 or 30
        ? DateTime.UtcNow.AddDays(-days) : throw new ArgumentOutOfRangeException(nameof(days));

    public CleanupScan Scan(int days = 14, CancellationToken token = default, bool includeBrowsers = false)
    {
        var cutoff = Cutoff(days);
        var files = new List<CleanupFile>();
        int skipped = 0;
        foreach (var (folder, group) in _folders)
        {
            var root = Path.Combine(_local, folder);
            var stack = new Stack<string>();
            if (Directory.Exists(root)) stack.Push(root);
            while (stack.TryPop(out var dir))
            {
                token.ThrowIfCancellationRequested();
                try
                {
                    if ((File.GetAttributes(dir) & Excluded) != 0) { skipped++; continue; }
                    foreach (var file in new DirectoryInfo(dir).EnumerateFileSystemInfos())
                    {
                        token.ThrowIfCancellationRequested();
                        if ((file.Attributes & Excluded) != 0) { skipped++; continue; }
                        if (file is DirectoryInfo)
                        {
                            if (folder != "CrashDumps") stack.Push(file.FullName);
                            continue;
                        }
                        if (folder == "CrashDumps" && !file.Extension.Equals(".dmp", StringComparison.OrdinalIgnoreCase)) continue;
                        if (file.LastWriteTimeUtc >= cutoff || file.CreationTimeUtc >= cutoff) continue;
                        using var handle = Open(file.FullName, false);
                        var item = Inspect(handle, file.FullName, group, cutoff);
                        if (item != null) files.Add(item);
                        else skipped++;
                    }
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { skipped++; }
            }
        }
        if (includeBrowsers) skipped += ScanCaches(files, cutoff, token);
        return new(files.OrderByDescending(x => x.Length).ToArray(), skipped);
    }

    public CleanupResult DeleteSelected(IEnumerable<CleanupFile> selection, int days)
    {
        var cutoff = Cutoff(days);
        int deleted = 0, skipped = 0;
        long bytes = 0;
        var selected = selection.DistinctBy(x => x.Path, StringComparer.OrdinalIgnoreCase).ToArray();
        var active = Browsers.Where(b => selected.Any(f => f.Group == b.Name + " önbelleği") && Running(b)).ToHashSet();
        foreach (var file in selected)
        {
            var browser = CacheOwner(file.Path);
            if (browser != null ? active.Contains(browser) || file.Group != browser.Name + " önbelleği" :
                !_folders.Any(x => x.Group == file.Group &&
                file.Path.StartsWith(Path.Combine(_local, x.Folder) + @"\", StringComparison.OrdinalIgnoreCase)))
            { skipped++; continue; }
            // Validate and delete through the same exclusive handle, never by reopening a path.
            using var handle = Open(file.Path, true);
            var now = Inspect(handle, file.Path, file.Group, cutoff);
            int remove = 1;
            if (now == null || now.Id != file.Id || now.Volume != file.Volume ||
                now.Modified != file.Modified || now.Length != file.Length ||
                !SetFileInformationByHandle(handle, 4, ref remove, sizeof(int)))
            { skipped++; continue; }
            deleted++;
            bytes += file.Length;
        }
        var result = new CleanupResult(deleted, bytes, skipped);
        if (selected.Length == 0) return result;
        try
        {
            new CleanupHistory(_local).Save(new(DateTimeOffset.UtcNow, days,
                selected.Select(x => x.Group).Distinct().ToArray(), deleted, bytes, skipped));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        { return result with { HistoryFailed = true }; }
        return result;
    }

    private static SafeFileHandle Open(string path, bool delete) =>
        CreateFileW(@"\\?\" + path, delete ? 0x10080u : 0x80u, delete ? 0u : 7u,
            IntPtr.Zero, 3, 0x00200000, IntPtr.Zero);

    private static CleanupFile? Inspect(SafeFileHandle handle, string path, string group, DateTime cutoff, bool analysis = false)
    {
        if (handle.IsInvalid || !GetFileInformationByHandle(handle, out var info) || info.Links != 1 ||
            (info.Attributes & (Excluded | FileAttributes.Directory)) != 0 ||
            (!analysis && info.Attributes.HasFlag(FileAttributes.ReadOnly))) return null;
        var modified = DateTime.FromFileTimeUtc(info.Modified);
        if (modified >= cutoff || DateTime.FromFileTimeUtc(info.Created) >= cutoff) return null;
        var buffer = new char[path.Length + 5];
        var length = GetFinalPathNameByHandleW(handle, buffer, (uint)buffer.Length, 0);
        if (length == 0 || length >= buffer.Length ||
            !new string(buffer, 0, (int)length).Equals(@"\\?\" + path, StringComparison.OrdinalIgnoreCase)) return null;
        return new(path, group, ((long)info.SizeHigh << 32) | info.SizeLow, modified,
            ((ulong)info.IndexHigh << 32) | info.IndexLow, info.Volume);
    }

    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    private struct FileData
    {
        public FileAttributes Attributes;
        public long Created, Accessed, Modified;
        public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern SafeFileHandle CreateFileW(string path, uint access, uint share, IntPtr security,
        uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll")]
    private static extern bool GetFileInformationByHandle(SafeFileHandle handle, out FileData data);
    [DllImport("kernel32.dll", ExactSpelling = true, CharSet = CharSet.Unicode)]
    private static extern uint GetFinalPathNameByHandleW(SafeFileHandle handle, [Out] char[] path, uint size, uint flags);
    [DllImport("kernel32.dll")]
    private static extern bool SetFileInformationByHandle(SafeFileHandle handle, int kind, ref int value, int size);
}
