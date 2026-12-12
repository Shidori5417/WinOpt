using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using WinOpt.Core.Platform;

namespace WinOpt.App.Controls;

public sealed class Sparkline : UserControl
{
    private const double Radius = 3;
    private readonly PercentageHistory _history = new();
    private readonly Canvas _plot = new();
    private readonly Polygon _fill = new() { Opacity = .11 };
    private readonly Polyline _line = new() { StrokeThickness = 2, StrokeLineJoin = PenLineJoin.Round };
    private readonly Ellipse _latest = new() { Width = 2 * Radius, Height = 2 * Radius };

    public Sparkline()
    {
        IsTabStop = false;
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        VerticalContentAlignment = VerticalAlignment.Stretch;
        _plot.Children.Add(_fill);
        _plot.Children.Add(_line);
        _plot.Children.Add(_latest);
        Content = _plot;
        AutomationProperties.SetName(this, "Kullanım grafiği");
        AutomationProperties.SetHelpText(this, "İlk ölçüm bekleniyor.");
        RegisterPropertyChangedCallback(ForegroundProperty, (_, _) => UpdateBrush());
        UpdateBrush();
        _plot.SizeChanged += (_, _) => Draw();
        Draw();
    }

    private void UpdateBrush() => _line.Stroke = _fill.Fill = _latest.Fill = Foreground;

    public void Clear()
    {
        _history.Clear();
        AutomationProperties.SetHelpText(this, "Sayaç kullanılamıyor.");
        Draw();
    }

    public void Add(double percentage)
    {
        if (!double.IsFinite(percentage)) return;
        _history.Add(percentage);
        AutomationProperties.SetHelpText(this,
            $"Son {_history.Count} ölçüm • Şimdi %{Math.Clamp(percentage, 0, 100):N1} • En yüksek %{_history.Peak:N1}");
        Draw();
    }

    private void Draw()
    {
        double width = _plot.ActualWidth - 2 * Radius;
        double height = _plot.ActualHeight - 2 * Radius;
        bool visible = _history.Count > 0 && width > 0 && height > 0;
        _latest.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        _line.Visibility = _fill.Visibility = visible && _history.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        if (!visible) return;

        var path = new PointCollection();
        var area = new PointCollection { new Point(Radius, Radius + height) };
        foreach (var (x, y) in _history.Points(width, height))
        {
            var point = new Point(Radius + x, Radius + y);
            path.Add(point);
            area.Add(point);
        }
        area.Add(new Point(Radius + width, Radius + height));
        _line.Points = path;
        _fill.Points = area;
        Canvas.SetLeft(_latest, width);
        Canvas.SetTop(_latest, path[path.Count - 1].Y - Radius);
    }
}
