namespace WinOpt.Core.Network;

public sealed class TrafficHistory(Traffic baseline)
{
    public const int Capacity = 60;
    private readonly Queue<(double Down, double Up)> _rates = new(Capacity);
    private Traffic _last = baseline;
    private Traffic _first = baseline;
    public long Received => _last.Received - _first.Received;
    public long Sent => _last.Sent - _first.Sent;
    public (double Down, double Up) Peak { get; private set; }
    public IReadOnlyCollection<(double Down, double Up)> Rates => _rates;
    public double Scale => _rates.Count == 0 ? 1 : Math.Max(.01, _rates.Max(r => Math.Max(r.Down, r.Up)));

    public (double Down, double Up)? Add(Traffic sample)
    {
        var rate = sample.Rate(_last);
        _last = sample;
        if (rate is not { } value)
        {
            _first = sample;
            Peak = default;
            _rates.Clear();
            return null;
        }
        if (_rates.Count == Capacity) _rates.Dequeue();
        _rates.Enqueue(value);
        Peak = (Math.Max(Peak.Down, value.Down), Math.Max(Peak.Up, value.Up));
        return value;
    }
}
