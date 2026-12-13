namespace WinOpt.App;

internal sealed record NavigationTarget(string Tag, string? Selection);

// UI thread only. Capture the requested item before the destination starts any async work.
internal sealed class NavigationSelection
{
    private NavigationTarget? _pending;

    public void Set(string tag, string? item) => _pending = new(tag, item);

    public NavigationTarget Take(string tag)
    {
        var request = _pending;
        _pending = null;
        return request?.Tag == tag ? request : new(tag, null);
    }
}
