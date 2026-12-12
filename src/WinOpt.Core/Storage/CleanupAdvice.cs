namespace WinOpt.Core.Storage;

public static class CleanupAdvice
{
    // Limit the batch to the number of paths shown in the confirmation dialog.
    public const int MaxFiles = 100;

    public static CleanupFile[] Suggest(IEnumerable<CleanupFile> visible, DateTime utcNow)
    {
        var cutoff = utcNow.AddDays(-30);
        return visible.Where(file => file.Group == "Geçici dosyalar" &&
                file.Modified < cutoff && file.Length >= (1L << 20) &&
                Path.GetExtension(file.Path).Equals(".tmp", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(file => file.Length)
            .ThenBy(file => file.Modified)
            .Take(MaxFiles)
            .ToArray();
    }
}
