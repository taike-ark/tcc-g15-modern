using System.Globalization;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using TccG15.Core.Curve;

namespace TccG15.Ui.Controls;

/// <summary>
/// 风扇曲线编辑器。交互(与 docs/04 F1 一致):
/// 左键点击空白 = 加节点;拖动节点 = 移动(吸附 5 ℃ / 5%);右键节点 = 删除(至少保留 2 个);
/// 竖线 = 当前温度,气泡 = 当前转速,拖拽时实时重算预览。
/// 数据以 <see cref="CurvePoint"/> 数组双向绑定,校验交给 ViewModel/<see cref="FanCurve.Validate"/>。
/// </summary>
public sealed class CurveEditor : FrameworkElement
{
    public const int MinTempC = 40;
    public const int MaxTempC = 100;
    public const int SnapTempC = 5;
    public const int SnapSpeedPercent = 5;

    private const double PadLeft = 38;
    private const double PadRight = 16;
    private const double PadTop = 14;
    private const double PadBottom = 26;
    private const double NodeRadius = 5;
    private const double HitRadius = 11;

    public static readonly DependencyProperty PointsProperty = DependencyProperty.Register(
        nameof(Points), typeof(IReadOnlyList<CurvePoint>), typeof(CurveEditor),
        new FrameworkPropertyMetadata(
            Array.Empty<CurvePoint>(),
            FrameworkPropertyMetadataOptions.AffectsRender | FrameworkPropertyMetadataOptions.BindsTwoWayByDefault));

    public static readonly DependencyProperty CurveBrushProperty = DependencyProperty.Register(
        nameof(CurveBrush), typeof(Brush), typeof(CurveEditor),
        new FrameworkPropertyMetadata(Brushes.DodgerBlue, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty GridBrushProperty = DependencyProperty.Register(
        nameof(GridBrush), typeof(Brush), typeof(CurveEditor),
        new FrameworkPropertyMetadata(Brushes.DimGray, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty LabelBrushProperty = DependencyProperty.Register(
        nameof(LabelBrush), typeof(Brush), typeof(CurveEditor),
        new FrameworkPropertyMetadata(Brushes.Gray, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty MarkerBrushProperty = DependencyProperty.Register(
        nameof(MarkerBrush), typeof(Brush), typeof(CurveEditor),
        new FrameworkPropertyMetadata(Brushes.OrangeRed, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty NodeFillBrushProperty = DependencyProperty.Register(
        nameof(NodeFillBrush), typeof(Brush), typeof(CurveEditor),
        new FrameworkPropertyMetadata(Brushes.White, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty CurrentTempProperty = DependencyProperty.Register(
        nameof(CurrentTemp), typeof(double), typeof(CurveEditor),
        new FrameworkPropertyMetadata(double.NaN, FrameworkPropertyMetadataOptions.AffectsRender));

    private int _dragIndex = -1;

    public CurveEditor()
    {
        ClipToBounds = true;
        Focusable = true;
    }

    public IReadOnlyList<CurvePoint> Points
    {
        get => (IReadOnlyList<CurvePoint>)GetValue(PointsProperty);
        set => SetValue(PointsProperty, value);
    }

    public Brush CurveBrush
    {
        get => (Brush)GetValue(CurveBrushProperty);
        set => SetValue(CurveBrushProperty, value);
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

    public Brush MarkerBrush
    {
        get => (Brush)GetValue(MarkerBrushProperty);
        set => SetValue(MarkerBrushProperty, value);
    }

    public Brush NodeFillBrush
    {
        get => (Brush)GetValue(NodeFillBrushProperty);
        set => SetValue(NodeFillBrushProperty, value);
    }

    /// <summary>当前温度(℃);<c>NaN</c> 表示没有实时数据,不画竖线。</summary>
    public double CurrentTemp
    {
        get => (double)GetValue(CurrentTempProperty);
        set => SetValue(CurrentTempProperty, value);
    }

    /// <summary>用户改动节点后触发(ViewModel 用它做校验与保存)。</summary>
    public event EventHandler<IReadOnlyList<CurvePoint>>? PointsChanged;

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonDown(e);
        Point position = e.GetPosition(this);
        Rect plot = PlotRect();
        if (!plot.Contains(position))
        {
            return;
        }

        int index = HitTest(position, plot);
        if (index < 0)
        {
            // 空白处点击 = 新增节点(吸附到网格)。
            (int temp, int speed) = FromPoint(position, plot);
            List<CurvePoint> next = Normalized(Points);
            next.Add(new CurvePoint(temp, speed));
            Commit(next);
            index = FindExact(next, temp);
        }

        _dragIndex = index;
        CaptureMouse();
        e.Handled = true;
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);

        Rect plot = PlotRect();
        Point position = e.GetPosition(this);

        if (_dragIndex < 0 || !plot.Contains(position))
        {
            return;
        }

        List<CurvePoint> points = Normalized(Points);
        if (_dragIndex >= points.Count)
        {
            return;
        }

        (int temp, int speed) = FromPoint(position, plot);
        points[_dragIndex] = new CurvePoint(temp, speed);

        // 拖动时保持温度严格递增:被超越时就地排序,避免曲线自交(不合法状态不会流到硬件)。
        List<CurvePoint> sorted = ResolveOverlap(points);
        Commit(sorted);
        _dragIndex = FindExact(sorted, temp);
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e)
    {
        base.OnMouseLeftButtonUp(e);
        if (_dragIndex >= 0)
        {
            _dragIndex = -1;
            ReleaseMouseCapture();
            e.Handled = true;
        }
    }

    protected override void OnMouseRightButtonDown(MouseButtonEventArgs e)
    {
        base.OnMouseRightButtonDown(e);
        Rect plot = PlotRect();
        Point position = e.GetPosition(this);
        int index = HitTest(position, plot);
        List<CurvePoint> points = Normalized(Points);
        if (index < 0 || points.Count <= 2)
        {
            // 少于 2 个节点的曲线不合法,直接忽略删除。
            e.Handled = true;
            return;
        }

        points.RemoveAt(index);
        Commit(points);
        e.Handled = true;
    }

    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);

        double width = ActualWidth;
        double height = ActualHeight;
        if (width < 120 || height < 100)
        {
            return;
        }

        double pixelsPerDip = VisualTreeHelper.GetDpi(this).PixelsPerDip;
        Rect plot = PlotRect();

        DrawGrid(dc, plot, pixelsPerDip);

        List<CurvePoint> points = Normalized(Points);
        if (points.Count >= 1)
        {
            var pen = new Pen(CurveBrush, 2)
            {
                LineJoin = PenLineJoin.Round,
                StartLineCap = PenLineCap.Round,
                EndLineCap = PenLineCap.Round,
            };
            pen.Freeze();

            var geometry = new StreamGeometry();
            using (StreamGeometryContext ctx = geometry.Open())
            {
                // 左右各延伸一段水平线,表示「低于首点 / 高于末点」时的速度(与求值器一致)。
                CurvePoint first = points[0];
                CurvePoint last = points[^1];
                ctx.BeginFigure(new Point(plot.Left, MapSpeed(first.Speed, plot)), isFilled: false, isClosed: false);
                foreach (CurvePoint point in points)
                {
                    ctx.LineTo(new Point(MapTemp(point.TempC, plot), MapSpeed(point.Speed, plot)), true, true);
                }

                ctx.LineTo(new Point(plot.Right, MapSpeed(last.Speed, plot)), true, true);
            }

            geometry.Freeze();
            dc.DrawGeometry(null, pen, geometry);
        }

        if (!double.IsNaN(CurrentTemp) && CurrentTemp > 0)
        {
            double x = MapTemp((int)Math.Round(CurrentTemp), plot);
            var markerPen = new Pen(MarkerBrush, 1) { DashStyle = new DashStyle(new double[] { 2, 3 }, 0) };
            markerPen.Freeze();
            dc.DrawLine(markerPen, new Point(x, plot.Top), new Point(x, plot.Bottom));
        }

        foreach (CurvePoint point in points)
        {
            var center = new Point(MapTemp(point.TempC, plot), MapSpeed(point.Speed, plot));
            dc.DrawEllipse(CurveBrush, null, center, NodeRadius, NodeRadius);
            var innerPen = new Pen(NodeFillBrush, 1.5);
            innerPen.Freeze();
            dc.DrawEllipse(null, innerPen, center, NodeRadius - 1, NodeRadius - 1);
        }
    }

    private void DrawGrid(DrawingContext dc, Rect plot, double pixelsPerDip)
    {
        var gridPen = new Pen(GridBrush, 1) { DashStyle = new DashStyle(new double[] { 1, 4 }, 0) };
        gridPen.Freeze();
        var axisPen = new Pen(GridBrush, 1);
        axisPen.Freeze();

        for (int percent = 0; percent <= 100; percent += 20)
        {
            double y = plot.Bottom - (plot.Height * percent / 100.0);
            if (percent > 0)
            {
                dc.DrawLine(gridPen, new Point(plot.Left, y), new Point(plot.Right, y));
            }

            dc.DrawText(Text($"{percent}%", LabelBrush, 10.5, pixelsPerDip), new Point(4, y - 7));
        }

        for (int temp = MinTempC; temp <= MaxTempC; temp += 10)
        {
            double x = MapTemp(temp, plot);
            dc.DrawLine(gridPen, new Point(x, plot.Top), new Point(x, plot.Bottom));
            var label = Text($"{temp}°", LabelBrush, 10.5, pixelsPerDip);
            dc.DrawText(label, new Point(x - (label.Width / 2), plot.Bottom + 6));
        }

        dc.DrawLine(axisPen, new Point(plot.Left, plot.Bottom), new Point(plot.Right, plot.Bottom));
        dc.DrawLine(axisPen, new Point(plot.Left, plot.Top), new Point(plot.Left, plot.Bottom));
    }

    private Rect PlotRect() => new(
        PadLeft,
        PadTop,
        Math.Max(1, ActualWidth - PadLeft - PadRight),
        Math.Max(1, ActualHeight - PadTop - PadBottom));

    private int HitTest(Point position, Rect plot)
    {
        List<CurvePoint> points = Normalized(Points);
        for (int i = 0; i < points.Count; i++)
        {
            var center = new Point(MapTemp(points[i].TempC, plot), MapSpeed(points[i].Speed, plot));
            if ((center - position).Length <= HitRadius)
            {
                return i;
            }
        }

        return -1;
    }

    private static int FindExact(List<CurvePoint> points, int tempC)
    {
        for (int i = 0; i < points.Count; i++)
        {
            if (points[i].TempC == tempC)
            {
                return i;
            }
        }

        return -1;
    }

    /// <summary>拖动导致越过相邻节点时,排序并去掉重合点(曲线必须温度严格递增)。</summary>
    private static List<CurvePoint> ResolveOverlap(List<CurvePoint> points)
    {
        points.Sort(static (a, b) => a.TempC.CompareTo(b.TempC));
        var deduped = new List<CurvePoint>(points.Count);
        foreach (CurvePoint point in points)
        {
            if (deduped.Count > 0 && deduped[^1].TempC == point.TempC)
            {
                continue;
            }

            deduped.Add(point);
        }

        return deduped;
    }

    private static List<CurvePoint> Normalized(IReadOnlyList<CurvePoint>? points)
    {
        var list = new List<CurvePoint>();
        if (points is null)
        {
            return list;
        }

        foreach (CurvePoint point in points)
        {
            list.Add(new CurvePoint(
                Math.Clamp(point.TempC, MinTempC, MaxTempC),
                Math.Clamp(point.Speed, 0, 255)));
        }

        list.Sort(static (a, b) => a.TempC.CompareTo(b.TempC));
        return list;
    }

    private void Commit(IReadOnlyList<CurvePoint> points)
    {
        SetCurrentValue(PointsProperty, points);
        PointsChanged?.Invoke(this, points);
        InvalidateVisual();
    }

    private static (int TempC, int Speed255) FromPoint(Point position, Rect plot)
    {
        double tempRatio = Math.Clamp((position.X - plot.Left) / plot.Width, 0, 1);
        double speedRatio = Math.Clamp((plot.Bottom - position.Y) / plot.Height, 0, 1);

        int temp = (int)Math.Round((MinTempC + (tempRatio * (MaxTempC - MinTempC))) / SnapTempC) * SnapTempC;
        temp = Math.Clamp(temp, MinTempC, MaxTempC);

        int percent = (int)Math.Round(speedRatio * 100 / SnapSpeedPercent) * SnapSpeedPercent;
        percent = Math.Clamp(percent, 0, 100);
        return (temp, (int)Math.Round(percent * 255 / 100.0));
    }

    private static double MapTemp(int tempC, Rect plot) =>
        plot.Left + (plot.Width * (Math.Clamp(tempC, MinTempC, MaxTempC) - MinTempC) / (double)(MaxTempC - MinTempC));

    private static double MapSpeed(int speed255, Rect plot) =>
        plot.Bottom - (plot.Height * Math.Clamp(speed255, 0, 255) / 255.0);

    private FormattedText Text(string text, Brush brush, double size, double pixelsPerDip) => new(
        text,
        CultureInfo.CurrentCulture,
        FlowDirection.LeftToRight,
        new Typeface("Segoe UI"),
        size,
        brush,
        pixelsPerDip);
}
