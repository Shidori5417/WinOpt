namespace WinOpt.Core.Platform;

public enum HealthFilter { All, Critical, System, Crash, Hang }

public static class HealthHistory
{
    public static HealthEvent[] Filter(IEnumerable<HealthEvent> events, HealthFilter filter, string query)
    {
        var term = query.Trim();
        return events.Where(e => filter switch
        {
            HealthFilter.Critical => e.Critical && e.App == null,
            HealthFilter.System => e.App == null,
            HealthFilter.Crash => e.App != null && e.Id == 1000,
            HealthFilter.Hang => e.App != null && e.Id == 1002,
            _ => true
        }).Where(e => term.Length == 0 || e.Source.Contains(term, StringComparison.OrdinalIgnoreCase)
            || e.App?.Contains(term, StringComparison.OrdinalIgnoreCase) == true || e.Id.ToString() == term)
            .OrderByDescending(e => e.Time).ToArray();
    }

    public static string[] Recurring(HealthEvent[] events) =>
        events.GroupBy(e => (e.App ?? e.Source).ToUpperInvariant() + "/" + e.Source.ToUpperInvariant() + "/" + e.Id)
            .Where(g => g.Count() > 1)
            .OrderByDescending(g => g.Count()).ThenByDescending(g => g.Max(e => e.Time))
            .Take(3).Select(g => $"{g.First().App ?? g.First().Source} (#{g.First().Id}) × {g.Count():N0}").ToArray();

    public static string Describe(HealthEvent e)
    {
        string kind = e.App == null ? (e.Critical ? "Kritik" : "Hata") : (e.Id == 1002 ? "Donma" : "Çökme");
        string source = e.App == null ? e.Source : $"{e.App} • {e.Source}";
        return $"{e.Time.ToLocalTime():dd.MM.yyyy HH:mm:ss}   {kind}   {source}   #{e.Id}";
    }
}
