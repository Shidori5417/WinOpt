using WinOpt.Core.Catalog;

namespace WinOpt.Core.Handlers;

public static class StartupSelection
{
    public static StartupEntry[] Filter(IEnumerable<StartupEntry> rows, string query, string? group,
        string? state, bool editableOnly)
    {
        var term = query.Trim();
        return rows.Where(x => (!editableOnly || x.Editable) &&
            (group == null || group == x.Group) &&
            (state == null || state == x.ModeLabel || state == x.Status) &&
            (x.ToString().Contains(term, StringComparison.CurrentCultureIgnoreCase) ||
             x.Name.Contains(term, StringComparison.OrdinalIgnoreCase))).ToArray();
    }

    public static (StartupEntry Row, TweakDef Change)[] Plan(IEnumerable<StartupEntry> selection, string target)
    {
        var rows = selection.DistinctBy(r => (r.Source, r.Name)).ToArray();
        if (rows.Any(r => !r.Editable || !r.Options.Contains(target)) ||
            rows.Select(r => r.IsService).Distinct().Count() > 1)
            throw new InvalidOperationException("Seçilen kayıtlar birlikte düzenlenemez.");
        return rows.Where(r => r.Mode != target).Select(r => (r, r.Change(target))).ToArray();
    }
}
