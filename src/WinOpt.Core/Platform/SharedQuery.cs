namespace WinOpt.Core.Platform;

public sealed class SharedQuery<T>(Func<T> read, TimeSpan lifetime)
{
    private readonly object _gate = new();
    private Task<T>? _pending;
    private long _started;

    public Task<T> Get(bool refresh = false)
    {
        lock (_gate)
        {
            if (_pending is { IsCompleted: false }) return _pending;
            if (!refresh && _pending is { IsCompletedSuccessfully: true } &&
                Environment.TickCount64 - _started < lifetime.TotalMilliseconds) return _pending;
            _started = Environment.TickCount64;
            return _pending = Task.Run(read);
        }
    }

    public void Clear() { lock (_gate) _pending = null; }
}
