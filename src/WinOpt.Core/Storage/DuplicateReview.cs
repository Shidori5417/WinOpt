namespace WinOpt.Core.Storage;

public enum DuplicateOrder { Excess, Count, Name }

public static class DuplicateReview
{
    public static DuplicateSet[] Filter(DuplicateSet[] groups, string query, DuplicateOrder order)
    {
        string term = query.Trim();
        var matches = term.Length == 0 ? groups : groups.Where(g =>
            g.Copies.Any(c => c.FullPath.Contains(term, StringComparison.OrdinalIgnoreCase)));
        return (order switch
        {
            DuplicateOrder.Count => matches.OrderByDescending(g => g.Copies.Length).ThenByDescending(g => g.ExtraBytes),
            DuplicateOrder.Name => matches.OrderBy(g => g.Copies[0].Name, StringComparer.CurrentCultureIgnoreCase),
            _ => matches.OrderByDescending(g => g.ExtraBytes)
        }).ToArray();
    }

    public static string Report(DuplicateSet group, AnalyzedFile keep)
    {
        if (group.Copies.Length < 2 || !group.Copies.Contains(keep))
            throw new ArgumentException("Bu gruptan korunacak bir kopya seçin.");
        static string Detail(AnalyzedFile file) => $"{file.Modified.ToLocalTime():yyyy-MM-dd HH:mm:ss}   {file.FullPath}";
        var others = group.Copies.Where(c => c != keep).Select(Detail);
        return string.Join(Environment.NewLine,
            "WinOpt • Yinelenen dosyalar", group.Summary,
            "Tarama sonrasında dosyalar değişmiş olabilir. Bu liste dosyaları değiştirmez.",
            "", "Korunacak kopya", Detail(keep), "", "İncelenecek diğer kopyalar",
            string.Join(Environment.NewLine, others));
    }
}
