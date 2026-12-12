namespace WinOpt.Core.Platform;

/// <summary>Son 60 geçerli ölçümü soldan sağa, sabit %0–100 ölçeğinde gösterir.</summary>
public sealed class PercentageHistory
{
    public const int Capacity = 60;
    private readonly Queue<double> _samples = new(Capacity);
    public int Count => _samples.Count;
    public double? Peak => Count == 0 ? null : _samples.Max();

    public void Clear() => _samples.Clear();

    public void Add(double percentage)
    {
        if (!double.IsFinite(percentage)) return;
        if (Count == Capacity) _samples.Dequeue();
        _samples.Enqueue(Math.Clamp(percentage, 0, 100));
    }

    public IEnumerable<(double X, double Y)> Points(double width, double height)
    {
        if (!double.IsFinite(width) || !double.IsFinite(height) || width <= 0 || height <= 0)
            yield break;

        int index = 0;
        foreach (double value in _samples)
        {
            double fraction = Count == 1 ? 1d : (double)index++ / (Count - 1);
            yield return (fraction * width, (1d - value / 100d) * height);
        }
    }
}
