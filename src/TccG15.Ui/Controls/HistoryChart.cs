using System.Globalization;
using System.Windows;
using System.Windows.Media;
using TccG15.Core.History;
using TccG15.Core.Protocol;

namespace TccG15.Ui.Controls;

/// <summary>
/// 温度历史折线图。自绘(零图表库):网格 + CPU/GPU 两条折线 + 模式切换竖线 + 悬停十字准星。
/// 数据已经由 ViewModel 按「窗口 + 降采样」整理好,这里只管画,因此 1 Hz 刷新也不掉帧。
/// </summary>
public sealed class HistoryChart : FrameworkElement
{
    private const double PadLeft = 42;
    private const double PadRight = 12;
    private const double PadTop = 10;
    private const double PadBottom = 26;
    private const int MinTemp = 20;
    private const int MaxTemp = 100;

    public static readonly DependencyProperty SamplesProperty = DependencyProperty.Register(
        nameof(Samples), typeof(IReadOnlyList<HistorySample>), typeof(HistoryChart),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty WindowProperty = DependencyProperty.Register(
        nameof(Window), typeof(TimeSpan), typeof(HistoryChart),
        new FrameworkPropertyMetadata(TimeSpan.FromMinutes(5), FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty ShowCpuProperty = DependencyProperty.Register(
        nameof(ShowCpu), typeof(bool), typeof(HistoryChart),
        new FrameworkPropertyMetadata(true, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty ShowGpuProperty = DependencyProperty.Register(
        nameof(ShowGpu), typeof(bool), typeof(HistoryChart),
        new FrameworkPropertyMetadata(true, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty CpuBrushProperty = DependencyProperty.Register(
        nameof(CpuBrush), typeof(Brush), typeof(HistoryChart),
        new FrameworkPropertyMetadata(Brushes.Goldenrod, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty GpuBrushProperty = DependencyProperty.Register(
        nameof(GpuBrush), typeof(Brush), typeof(HistoryChart),
        new FrameworkPropertyMetadata(Brushes.SeaGreen, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty GridBrushProperty = DependencyProperty.Register(
        nameof(GridBrush), typeof(Brush), typeof(HistoryChart),
        new FrameworkPropertyMetadata(Brushes.DimGray, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty LabelBrushProperty = DependencyProperty.Register(
        nameof(LabelBrush), typeof(Brush), typeof(HistoryChart),
        new FrameworkPropertyMetadata(Brushes.Gray, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty EventBrushProperty = DependencyProperty.Register(
        nameof(EventBrush), typeof(Brush), typeof(HistoryChart),
        new FrameworkPropertyMetadata(Brushes.OrangeRed, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty EmptyTextProperty = DependencyProperty.Register(
        nameof(EmptyText), typeof(string), typeof(HistoryChart),
        new FrameworkPropertyMetadata("还没有采样数据", FrameworkPropertyMetadataOptions.AffectsRender));

    private Point? _hover;
    private DrawingGroup? _staticLayer;
    private CacheKey _cacheKey;
    private long _lastHoverTicks;

    private readonly record struct CacheKey(
        IReadOnlyList<HistorySample>? Samples,
        double Width,
        double Height,
        TimeSpan Window,
        bool ShowCpu,
        bool ShowGpu,
        Brush CpuBrush,
        Brush GpuBrush,
        Brush GridBrush,
        Brush LabelBrush,
        Brush EventBrush,
        double PixelsPerDip);

    public IReadOnlyList<HistorySample>? Samples
    {
        get => (IReadOnlyList<HistorySample>?)GetValue(SamplesProperty);
        set => SetValue(SamplesProperty, value);
    }

    public TimeSpan Window
    {
        get => (TimeSpan)GetValue(WindowProperty);
        set => SetValue(WindowProperty, value);
    }

    public bool ShowCpu
    {
        get => (bool)GetValue(ShowCpuProperty);
        set => SetValue(ShowCpuProperty, value);
    }

    public bool ShowGpu
    {
        get => (bool)GetValue(ShowGpuProperty);
        set => SetValue(ShowGpuProperty, value);
    }

    public Brush CpuBrush
    {
        get => (Brush)GetValue(CpuBrushProperty);
        set => SetValue(CpuBrushProperty, value);
    }

    public Brush GpuBrush
    {
        get => (Brush)GetValue(GpuBrushProperty);
        set => SetValue(GpuBrushProperty, value);
    }

    public Brush GridBrush
    {
        get => (Brush)GetValue(GridBrushProperty);
        set => SetValue(GridBrushProperty, value);
    }

    public Brush LabelBrush
    {
        get => (Brush)GetValue(LabelBrushProperty);
        set => SetValue(LabelBrushProperty, value);
    }

    public Brush EventBrush
    {
        get => (Brush)GetValue(EventBrushProperty);
        set => SetValue(EventBrushProperty, value);
    }

    public string EmptyText
    {
        get => (string)GetValue(EmptyTextProperty);
        set => SetValue(EmptyTextProperty, value);
    }

    public HistoryChart()
    {
        ClipToBounds = true;
    }

    protected override void OnMouseMove(System.Windows.Input.MouseEventArgs e)
    {
        base.OnMouseMove(e);
        _hover = e.GetPosition(this);

        // 悬停重绘节流:30 ms 一次,避免鼠标移动把整张图重画几十次。
        long now = Environment.TickCount64;
        if (now - _lastHoverTicks < 30)
        {
            return;
        }

        _lastHoverTicks = now;
        InvalidateVisual();
    }

    protected override void OnMouseLeave(System.Windows.Input.MouseEventArgs e)
    {
        base.OnMouseLeave(e);
        if (_hover is not null)
        {
            _hover = null;
            InvalidateVisual();
        }
    }

    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);

        double width = ActualWidth;
        double height = ActualHeight;
        if (width < 80 || height < 60)
        {
            return;
        }

        double plotWidth = width - PadLeft - PadRight;
        double plotHeight = height - PadTop - PadBottom;
        var plot = new Rect(PadLeft, PadTop, plotWidth, plotHeight);
        double pixelsPerDip = VisualTreeHelper.GetDpi(this).PixelsPerDip;

        IReadOnlyList<HistorySample> samples = Samples ?? Array.Empty<HistorySample>();
        var key = new CacheKey(samples, width, height, Window, ShowCpu, ShowGpu,
            CpuBrush, GpuBrush, GridBrush, LabelBrush, EventBrush, pixelsPerDip);
        if (_staticLayer is null || !key.Equals(_cacheKey))
        {
            _staticLayer = BuildStaticLayer(plot, samples, pixelsPerDip);
            _cacheKey = key;
        }

        dc.DrawDrawing(_staticLayer);

        if (samples.Count > 0 && _hover is Point hover && plot.Contains(hover))
        {
            TimeSpan now = samples[^1].At;
            var timeWindow = Window <= TimeSpan.Zero ? TimeSpan.FromMinutes(5) : Window;
            DrawCrosshair(dc, samples, now - timeWindow, timeWindow, plot, hover, pixelsPerDip);
        }
    }

    private DrawingGroup BuildStaticLayer(Rect plot, IReadOnlyList<HistorySample> samples, double pixelsPerDip)
    {
        var group = new DrawingGroup();
        using (DrawingContext dc = group.Open())
        {
            DrawGrid(dc, plot, pixelsPerDip);

            if (samples.Count == 0)
            {
                DrawCentered(dc, plot, EmptyText, LabelBrush, pixelsPerDip);
            }
            else
            {
                TimeSpan now = samples[^1].At;
                var timeWindow = Window <= TimeSpan.Zero ? TimeSpan.FromMinutes(5) : Window;
                TimeSpan from = now - timeWindow;

                ThermalMode previousMode = samples[0].Mode;
                foreach (HistorySample sample in samples)
                {
                    if (sample.Mode != previousMode)
                    {
                        double x = MapTime(sample.At, from, timeWindow, plot);
                        var pen = new Pen(EventBrush, 1) { DashStyle = new DashStyle(new double[] { 2, 3 }, 0) };
                        pen.Freeze();
                        dc.DrawLine(pen, new Point(x, plot.Top), new Point(x, plot.Bottom));
                        previousMode = sample.Mode;
                    }
                }

                DrawSeries(dc, samples, s => s.CpuC, CpuBrush, ShowCpu, from, timeWindow, plot);
                DrawSeries(dc, samples, s => s.GpuC, GpuBrush, ShowGpu, from, timeWindow, plot);
                DrawTimeAxis(dc, plot, timeWindow, pixelsPerDip);
            }
        }

        group.Freeze();
        return group;
    }

    private void DrawGrid(DrawingContext dc, Rect plot, double pixelsPerDip)
    {
        var gridPen = new Pen(GridBrush, 1) { DashStyle = new DashStyle(new double[] { 1, 4 }, 0) };
        gridPen.Freeze();
        var axisPen = new Pen(GridBrush, 1);
        axisPen.Freeze();

        for (int temp = MinTemp; temp <= MaxTemp; temp += 20)
        {
            double y = MapTemp(temp, plot);
            if (temp > MinTemp)
            {
                dc.DrawLine(gridPen, new Point(plot.Left, y), new Point(plot.Right, y));
            }

            dc.DrawText(
                Text($"{temp}°", LabelBrush, 10.5, pixelsPerDip),
                new Point(6, y - 7));
        }

        dc.DrawLine(axisPen, new Point(plot.Left, plot.Bottom), new Point(plot.Right, plot.Bottom));
    }

    private void DrawTimeAxis(DrawingContext dc, Rect plot, TimeSpan timeWindow, double pixelsPerDip)
    {
        int ticks = 4;
        for (int i = 0; i <= ticks; i++)
        {
            double ratio = (double)i / ticks;
            double x = plot.Left + (plot.Width * ratio);
            string label = i == ticks ? "现在" : $"-{FormatSpan(timeWindow * (1 - ratio))}";
            var text = Text(label, LabelBrush, 10.5, pixelsPerDip);
            double textX = Math.Clamp(x - (text.Width / 2), plot.Left, plot.Right - text.Width);
            dc.DrawText(text, new Point(textX, plot.Bottom + 6));
        }
    }

    private void DrawSeries(
        DrawingContext dc,
        IReadOnlyList<HistorySample> samples,
        Func<HistorySample, int?> selector,
        Brush brush,
        bool visible,
        TimeSpan from,
        TimeSpan timeWindow,
        Rect plot)
    {
        if (!visible)
        {
            return;
        }

        var pen = new Pen(brush, 2)
        {
            LineJoin = PenLineJoin.Round,
            StartLineCap = PenLineCap.Round,
            EndLineCap = PenLineCap.Round,
        };
        pen.Freeze();

        var geometry = new StreamGeometry();
        using (StreamGeometryContext ctx = geometry.Open())
        {
            bool open = false;
            foreach (HistorySample sample in samples)
            {
                if (selector(sample) is not int value)
                {
                    open = false;
                    continue;
                }

                var point = new Point(MapTime(sample.At, from, timeWindow, plot), MapTemp(value, plot));
                if (!open)
                {
                    ctx.BeginFigure(point, isFilled: false, isClosed: false);
                    open = true;
                }
                else
                {
                    ctx.LineTo(point, isStroked: true, isSmoothJoin: true);
                }
            }
        }

        geometry.Freeze();
        dc.DrawGeometry(null, pen, geometry);
    }

    private void DrawCrosshair(
        DrawingContext dc,
        IReadOnlyList<HistorySample> samples,
        TimeSpan from,
        TimeSpan timeWindow,
        Rect plot,
        Point hover,
        double pixelsPerDip)
    {
        double ratio = Math.Clamp((hover.X - plot.Left) / plot.Width, 0, 1);
        TimeSpan target = from + (timeWindow * ratio);

        // samples 按时间升序:二分找最近点,O(log n),避免移动鼠标时每帧扫 320 点。
        int lo = 0;
        int hi = samples.Count - 1;
        long targetTicks = target.Ticks;
        while (lo < hi)
        {
            int mid = lo + ((hi - lo) / 2);
            if (samples[mid].At.Ticks < targetTicks)
            {
                lo = mid + 1;
            }
            else
            {
                hi = mid;
            }
        }

        HistorySample nearest = samples[lo];
        if (lo > 0 &&
            Math.Abs((samples[lo - 1].At - target).TotalMilliseconds) < Math.Abs((nearest.At - target).TotalMilliseconds))
        {
            nearest = samples[lo - 1];
        }

        double x = MapTime(nearest.At, from, timeWindow, plot);
        var pen = new Pen(LabelBrush, 1) { DashStyle = new DashStyle(new double[] { 1, 3 }, 0) };
        pen.Freeze();
        dc.DrawLine(pen, new Point(x, plot.Top), new Point(x, plot.Bottom));

        string text = $"CPU {FormatTemp(nearest.CpuC)} · GPU {FormatTemp(nearest.GpuC)}";
        FormattedText formatted = Text(text, LabelBrush, 11, pixelsPerDip);
        double boxWidth = formatted.Width + 16;
        double boxHeight = formatted.Height + 10;
        double boxX = Math.Clamp(x - (boxWidth / 2), plot.Left, plot.Right - boxWidth);
        double boxY = plot.Top + 4;
        dc.DrawRoundedRectangle(GridBrush, null, new Rect(boxX, boxY, boxWidth, boxHeight), 6, 6);
        dc.DrawText(formatted, new Point(boxX + 8, boxY + 5));
    }

    private void DrawCentered(DrawingContext dc, Rect plot, string text, Brush brush, double pixelsPerDip)
    {
        FormattedText formatted = Text(text, brush, 12, pixelsPerDip);
        dc.DrawText(
            formatted,
            new Point(plot.Left + ((plot.Width - formatted.Width) / 2), plot.Top + ((plot.Height - formatted.Height) / 2)));
    }

    private static string FormatTemp(int? value) => value is int v ? $"{v}°C" : "--";

    private static string FormatSpan(TimeSpan span)
    {
        if (span.TotalMinutes >= 60)
        {
            return $"{span.TotalHours:0.#}h";
        }

        return span.TotalMinutes >= 1 ? $"{span.TotalMinutes:0}m" : $"{span.TotalSeconds:0}s";
    }

    private static double MapTime(TimeSpan at, TimeSpan from, TimeSpan window, Rect plot)
    {
        double ratio = window <= TimeSpan.Zero ? 1 : (at - from).TotalMilliseconds / window.TotalMilliseconds;
        return plot.Left + (plot.Width * Math.Clamp(ratio, 0, 1));
    }

    private static double MapTemp(double tempC, Rect plot)
    {
        double ratio = (Math.Clamp(tempC, MinTemp, MaxTemp) - MinTemp) / (double)(MaxTemp - MinTemp);
        return plot.Bottom - (plot.Height * ratio);
    }

    private FormattedText Text(string text, Brush brush, double size, double pixelsPerDip) => new(
        text,
        CultureInfo.CurrentCulture,
        FlowDirection.LeftToRight,
        new Typeface("Segoe UI"),
        size,
        brush,
        pixelsPerDip);
}
