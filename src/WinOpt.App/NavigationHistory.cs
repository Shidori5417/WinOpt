namespace WinOpt.App;

// UI thread only. Retain page identifiers, never search strings or file names.
internal static class NavigationHistory
{
    private static readonly List<(string Tag, string Title)> Pages = [];
    private const int Capacity = 4;

    public static void Record(string tag, string title)
    {
        if (tag == "overview" || string.IsNullOrWhiteSpace(title)) return;
        Pages.RemoveAll(page => page.Tag == tag);
        Pages.Insert(0, (tag, title));
        if (Pages.Count > Capacity) Pages.RemoveAt(Capacity);
    }

    public static (string Tag, string Title)[] Recent() => Pages.ToArray();
    public static void Clear() => Pages.Clear();
}
