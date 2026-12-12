using System.Security.Cryptography;

namespace WinOpt.Core.Storage;

public sealed record AnalyzedFile(string FullPath, long Bytes, DateTime Modified)
{
    public string Name => Path.GetFileName(FullPath);
    public string SizeLabel => DiskCleanup.Size(Bytes);
    public string ModifiedLabel => $"Değiştirilme • {Modified.ToLocalTime():g}";
}

public sealed record FolderShare(string FullPath, long Bytes, int Count, double Percent, bool Direct)
{
    public string Name => Direct ? "Bu klasördeki dosyalar" : Path.GetFileName(FullPath);
    public string Summary => $"{DiskCleanup.Size(Bytes)} • {Count:N0} dosya • %{Percent:N1}";
}

public sealed record DuplicateSet(AnalyzedFile[] Copies)
{
    public long ExtraBytes => Copies[0].Bytes * (Copies.Length - 1);
    public string Title => Copies[0].Name;
    public string Paths => string.Join(Environment.NewLine, Copies.Select(x => x.FullPath));
    public string Summary => $"{Copies.Length} kopya • Her biri {Copies[0].SizeLabel} • Fazladan {DiskCleanup.Size(ExtraBytes)}";
}

public sealed record StorageAnalysis(string Root, AnalyzedFile[] Files, DuplicateSet[] Duplicates,
    int Skipped, int HashSkipped)
{
    public FolderShare[] Map(string folder)
    {
        var prefix = Path.EndsInDirectorySeparator(folder) ? folder : folder + Path.DirectorySeparatorChar;
        var buckets = new Dictionary<string, (long Bytes, int Count)>(StringComparer.Ordinal);
        long total = 0;
        foreach (var file in Files)
        {
            if (!file.FullPath.StartsWith(prefix, StringComparison.Ordinal)) continue;
            int split = file.FullPath.IndexOf(Path.DirectorySeparatorChar, prefix.Length);
            var key = split < 0 ? folder : file.FullPath[..split];
            var current = buckets.GetValueOrDefault(key);
            buckets[key] = (current.Bytes + file.Bytes, current.Count + 1);
            total += file.Bytes;
        }
        return buckets.Select(pair => new FolderShare(pair.Key, pair.Value.Bytes, pair.Value.Count,
            total == 0 ? 0 : 100d * pair.Value.Bytes / total, pair.Key == folder))
            .OrderByDescending(x => x.Bytes).ToArray();
    }
}

public sealed partial class DiskCleanup
{
    public static StorageAnalysis Analyze(string directory, long duplicateMinimum, bool findDuplicates,
        CancellationToken token = default, IProgress<string>? progress = null)
    {
        if (duplicateMinimum < 0) throw new ArgumentOutOfRangeException(nameof(duplicateMinimum));
        var root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(directory));
        if (!Path.GetPathRoot(root)!.EndsWith(@":\") || new DriveInfo(root[..3]).DriveType != DriveType.Fixed)
            throw new ArgumentException("Yerel bir sabit sürücüden klasör seçin.");
        for (var parent = new DirectoryInfo(root); parent != null; parent = parent.Parent)
            if (!parent.Exists || (parent.Attributes & (FileAttributes.ReparsePoint | FileAttributes.Offline)) != 0)
                throw new ArgumentException("Erişilebilir, bağlantı olmayan bir klasör seçin.");

        var stack = new Stack<string>();
        stack.Push(root);
        int skipped = 0, hashSkipped = 0;
        var files = new List<AnalyzedFile>();
        while (stack.TryPop(out var dir))
        {
            token.ThrowIfCancellationRequested();
            try
            {
                if ((File.GetAttributes(dir) & (FileAttributes.ReparsePoint | FileAttributes.Offline)) != 0)
                { skipped++; continue; }
                foreach (var info in new DirectoryInfo(dir).EnumerateFileSystemInfos())
                {
                    token.ThrowIfCancellationRequested();
                    if ((info.Attributes & Excluded) != 0) { skipped++; continue; }
                    if (info is DirectoryInfo) stack.Push(info.FullName);
                    else if (info is FileInfo file)
                    {
                        files.Add(new(file.FullName, file.Length, file.LastWriteTimeUtc));
                        if (files.Count % 5000 == 0) progress?.Report($"{files.Count:N0} dosya tarandı…");
                    }
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { skipped++; }
        }

        files.Sort((x, y) => y.Bytes.CompareTo(x.Bytes));
        var duplicates = new List<DuplicateSet>();
        if (findDuplicates)
        {
            progress?.Report("Eşit boyutlu dosyalar karşılaştırılıyor…");
            var buffer = new byte[128 * 1024];
            int processed = 0;
            for (int start = 0, end; start < files.Count; start = end)
            {
                token.ThrowIfCancellationRequested();
                var bytes = files[start].Bytes;
                if (bytes == 0 || bytes < duplicateMinimum) break;
                end = start + 1;
                while (end < files.Count && files[end].Bytes == bytes) end++;
                if (end == start + 1) continue;
                var hashes = new Dictionary<string, List<AnalyzedFile>>();
                for (int index = start; index < end; index++)
                {
                    var file = files[index];
                    token.ThrowIfCancellationRequested();
                    if (++processed % 100 == 0) progress?.Report($"{processed:N0} dosya karşılaştırıldı…");
                    try
                    {
                        using var handle = CreateFileW(@"\\?\" + file.FullPath, 0x80000000, 1, IntPtr.Zero, 3,
                            0x08200000, IntPtr.Zero);
                        var actual = Inspect(handle, file.FullPath, "", DateTime.MaxValue, analysis: true);
                        if (actual == null || actual.Modified != file.Modified || actual.Length != file.Bytes)
                        { hashSkipped++; continue; }
                        using var stream = new FileStream(handle, FileAccess.Read);
                        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
                        int read;
                        while ((read = stream.Read(buffer)) > 0)
                        {
                            token.ThrowIfCancellationRequested();
                            hash.AppendData(buffer, 0, read);
                        }
                        var key = Convert.ToHexString(hash.GetHashAndReset());
                        if (!hashes.TryGetValue(key, out var matches)) hashes[key] = matches = [];
                        matches.Add(file);
                    }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { hashSkipped++; }
                }
                duplicates.AddRange(hashes.Values.Where(x => x.Count > 1).Select(x => new DuplicateSet(x.ToArray())));
            }
        }
        token.ThrowIfCancellationRequested();
        return new(root, files.ToArray(),
            duplicates.OrderByDescending(x => x.ExtraBytes).ToArray(), skipped, hashSkipped);
    }
}
