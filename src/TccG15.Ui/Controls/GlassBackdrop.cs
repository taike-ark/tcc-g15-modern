using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Runtime.CompilerServices;
using System.Windows.Threading;
using TccG15.Ui.Theming;

namespace TccG15.Ui.Controls;

/// <summary>
/// 玻璃拟态的「背景层」：一团缓慢漂移的冷/热光斑，按低帧率渲染成**已模糊**的位图，
/// 供 <see cref="GlassSurface"/> 采样（折射/磨砂都基于它）。
/// </summary>
/// <remarks>
/// 为什么用位图快照而不是 VisualBrush 直接引用自身：
/// VisualBrush 引用祖先视觉会形成渲染递归；这里每 ~80 ms 把光斑画到 RenderTargetBitmap，
/// 再用 BlurEffect 模糊一次，面板只做一次贴图（GPU），开销可控且没有循环引用。
/// </remarks>
public sealed class GlassBackdrop : FrameworkElement
{
    public static readonly DependencyProperty EnabledProperty = DependencyProperty.Register(
        nameof(Enabled), typeof(bool), typeof(GlassBackdrop),
        new FrameworkPropertyMetadata(true, FrameworkPropertyMetadataOptions.AffectsRender, OnSettingsChanged));

    public static readonly DependencyProperty MotionProperty = DependencyProperty.Register(
        nameof(Motion), typeof(bool), typeof(GlassBackdrop),
        new FrameworkPropertyMetadata(true, FrameworkPropertyMetadataOptions.AffectsRender, OnSettingsChanged));

    public static readonly DependencyProperty BlurRadiusProperty = DependencyProperty.Register(
        nameof(BlurRadius), typeof(double), typeof(GlassBackdrop),
        new FrameworkPropertyMetadata(44d, FrameworkPropertyMetadataOptions.AffectsRender, OnSettingsChanged));

    public static readonly DependencyProperty RefreshIntervalMsProperty = DependencyProperty.Register(
        nameof(RefreshIntervalMs), typeof(int), typeof(GlassBackdrop),
        new FrameworkPropertyMetadata(250, OnSettingsChanged));

    private const int BlobCount = 5;

    private readonly Blob[] _blobs;
    private readonly DispatcherTimer _timer;
    private ImageSource? _snapshot;
    private Size _snapshotSize;
    private bool _snapshotDirty = true;
    private double _phase;
    private DateTime _lastTick;

    public GlassBackdrop()
    {
        IsHitTestVisible = false;
        _blobs = CreateBlobs();
        _timer = new DispatcherTimer(DispatcherPriority.Render)
        {
            Interval = TimeSpan.FromMilliseconds(RefreshIntervalMs),
        };
        _timer.Tick += OnTick;
        Loaded += OnLoaded;
        Unloaded += OnUnloaded;
        Current = this;
    }

    private static readonly ConditionalWeakTable<Window, GlassBackdrop> ByWindow = new();

    /// <summary>最近一次渲染的背景层（仅作兜底；多窗口时优先按窗口解析）。</summary>
    public static GlassBackdrop? Current { get; private set; }

    /// <summary>
    /// 按元素所属窗口解析背景层。Shell 与自定义弹窗各有一个 GlassBackdrop，
    /// 不能共用全局 <see cref="Current"/>，否则两个窗口会互相覆盖采样源，产生闪烁。
    /// </summary>
    public static GlassBackdrop? Resolve(DependencyObject element)
    {
        Window? window = Window.GetWindow(element);
        if (window is not null && ByWindow.TryGetValue(window, out GlassBackdrop? registered))
        {
            return registered;
        }

        return Current;
    }

    private void RegisterForWindow()
    {
        Window? window = Window.GetWindow(this);
        if (window is null)
        {
            return;
        }

        ByWindow.Remove(window);
        ByWindow.Add(window, this);
    }

    /// <summary>快照更新时触发；玻璃面板据此重绘（低帧率，避免每帧全量刷新）。</summary>
    public static event EventHandler? SnapshotUpdated;

    public bool Enabled
    {
        get => (bool)GetValue(EnabledProperty);
        set => SetValue(EnabledProperty, value);
    }

    public bool Motion
    {
        get => (bool)GetValue(MotionProperty);
        set => SetValue(MotionProperty, value);
    }

    public double BlurRadius
    {
        get => (double)GetValue(BlurRadiusProperty);
        set => SetValue(BlurRadiusProperty, value);
    }

    public int RefreshIntervalMs
    {
        get => (int)GetValue(RefreshIntervalMsProperty);
        set => SetValue(RefreshIntervalMsProperty, value);
    }

    /// <summary>已模糊的背景快照（可能为 null：尚未完成首次渲染）。</summary>
    public ImageSource? Snapshot => _snapshot;

    /// <summary>强制重建快照（主题切换、尺寸变化、开关玻璃时调用）。</summary>
    public void Refresh()
    {
        _snapshotDirty = true;
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext drawingContext)
    {
        base.OnRender(drawingContext);

        Size size = RenderSize;
        if (size.Width < 2 || size.Height < 2)
        {
            return;
        }

        Current = this;
        RegisterForWindow();

        if (!Enabled)
        {
            DrawFallback(drawingContext, size);
            return;
        }

        if (_snapshot is null || _snapshotDirty || Math.Abs(_snapshotSize.Width - size.Width) > 0.5 ||
            Math.Abs(_snapshotSize.Height - size.Height) > 0.5)
        {
            BuildSnapshot(size);
        }

        if (_snapshot is not null)
        {
            drawingContext.DrawImage(_snapshot, new Rect(size));
        }
        else
        {
            DrawFallback(drawingContext, size);
        }
    }

    protected override void OnRenderSizeChanged(SizeChangedInfo sizeInfo)
    {
        base.OnRenderSizeChanged(sizeInfo);
        _snapshotDirty = true;
        InvalidateVisual();
    }

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        Current = this;
        RegisterForWindow();

        Window? window = Window.GetWindow(this);
        if (window is not null)
        {
            window.Activated += (_, _) => Refresh();
        }
        _lastTick = DateTime.UtcNow;
        if (Enabled && Motion)
        {
            _timer.Start();
        }

        Refresh();
    }

    private void OnUnloaded(object sender, RoutedEventArgs e) => _timer.Stop();

    private static void OnSettingsChanged(DependencyObject d, DependencyPropertyChangedEventArgs e)
    {
        var backdrop = (GlassBackdrop)d;
        if (e.Property == RefreshIntervalMsProperty)
        {
            backdrop._timer.Interval = TimeSpan.FromMilliseconds(Math.Clamp(backdrop.RefreshIntervalMs, 30, 1000));
            return;
        }

        if (backdrop.Enabled && backdrop.Motion)
        {
            backdrop._timer.Start();
        }
        else
        {
            backdrop._timer.Stop();
        }

        backdrop.Refresh();
    }

    private void OnTick(object? sender, EventArgs e)
    {
        if (!Enabled)
        {
            _timer.Stop();
            return;
        }

        // 托盘驻留/窗口隐藏/最小化/不在前台时不做快照工作：
        // 玻璃动效只在用户看得见且激活的窗口上消耗资源。
        Window? window = Window.GetWindow(this);
        if (!IsVisible || window is null || !window.IsVisible ||
            window.WindowState == WindowState.Minimized || !window.IsActive)
        {
            return;
        }

        DateTime now = DateTime.UtcNow;
        double dt = Math.Clamp((now - _lastTick).TotalSeconds, 0, 0.25);
        _lastTick = now;

        if (!Motion)
        {
            _timer.Stop();
            return;
        }

        _phase += dt;
        _snapshotDirty = true;
        InvalidateVisual();
    }

    /// <summary>最近一次快照耗时(ms),供 --perf 观察。</summary>
    public static double LastSnapshotMilliseconds { get; private set; }

    /// <summary>累计快照次数与总耗时(ms)。</summary>
    public static long SnapshotCount { get; private set; }

    public static double TotalSnapshotMilliseconds { get; private set; }

    private void BuildSnapshot(Size size)
    {
        long started = System.Diagnostics.Stopwatch.GetTimestamp();
        // 低分辨率(0.4×)光斑本身是柔和径向渐变;直接双线性放大就足够“磨砂”,
        // 不再每帧跑一次高斯模糊(实测那一步占快照耗时的绝大部分)。
        double scale = 0.4;
        int pixelWidth = Math.Max(4, (int)Math.Round(size.Width * scale));
        int pixelHeight = Math.Max(4, (int)Math.Round(size.Height * scale));
        var pixelSize = new Size(pixelWidth, pixelHeight);

        var scene = new DrawingVisual();
        using (DrawingContext dc = scene.RenderOpen())
        {
            DrawScene(dc, pixelSize);
        }

        var snapshot = new RenderTargetBitmap(pixelWidth, pixelHeight, 96, 96, PixelFormats.Pbgra32);
        snapshot.Render(scene);
        snapshot.Freeze();

        _snapshot = snapshot;
        _snapshotSize = size;
        _snapshotDirty = false;

        double elapsed = System.Diagnostics.Stopwatch.GetElapsedTime(started).TotalMilliseconds;
        LastSnapshotMilliseconds = elapsed;
        TotalSnapshotMilliseconds += elapsed;
        SnapshotCount++;
        SnapshotUpdated?.Invoke(this, EventArgs.Empty);
    }

    private void DrawScene(DrawingContext dc, Size size)
    {
        Brush baseBrush = ThemeBrushes.Get("WindowBg");
        dc.DrawRectangle(baseBrush, null, new Rect(size));

        foreach (Blob blob in _blobs)
        {
            Point center = blob.Center(size, _phase);
            double radius = blob.Radius * Math.Min(size.Width, size.Height);
            var brush = BlobBrush(blob, center, radius);
            dc.DrawEllipse(brush, null, center, radius, radius);
        }

        // 暗角：让中心更亮、边缘更深，玻璃边缘光才有依托。
        var vignette = new RadialGradientBrush
        {
            Center = new Point(0.5, 0.42),
            GradientOrigin = new Point(0.5, 0.42),
            RadiusX = 0.78,
            RadiusY = 0.9,
            MappingMode = BrushMappingMode.RelativeToBoundingBox,
        };
        vignette.GradientStops.Add(new GradientStop(Color.FromArgb(0, 0, 0, 0), 0.55));
        vignette.GradientStops.Add(new GradientStop(Color.FromArgb(64, 0, 0, 0), 1));
        vignette.Freeze();
        dc.DrawRectangle(vignette, null, new Rect(size));
    }

    private void DrawFallback(DrawingContext dc, Size size)
    {
        Brush baseBrush = ThemeBrushes.Get(GlassEnabledThemeFallbackKey);
        dc.DrawRectangle(baseBrush, null, new Rect(size));
    }

    private const string GlassEnabledThemeFallbackKey = "WindowBg";

    private RadialGradientBrush BlobBrush(Blob blob, Point center, double radius)
    {
        Color color = ColorOf(blob.ColorKey);
        var brush = new RadialGradientBrush
        {
            MappingMode = BrushMappingMode.Absolute,
            Center = center,
            GradientOrigin = center,
            RadiusX = radius,
            RadiusY = radius,
        };
        brush.GradientStops.Add(new GradientStop(color, 0));
        brush.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(color.A / 2), color.R, color.G, color.B), 0.55));
        brush.GradientStops.Add(new GradientStop(Color.FromArgb(0, color.R, color.G, color.B), 1));
        brush.Freeze();
        return brush;
    }

    private static Color ColorOf(string key) =>
        ThemeBrushes.Get(key) is SolidColorBrush solid ? solid.Color : Colors.Transparent;

    private static Blob[] CreateBlobs()
    {
        string[] keys = ["GlassBlobCool", "GlassBlobTeal", "GlassBlobHot", "GlassBlobCool", "GlassBlobTeal"];
        double[] cx = [0.16, 0.72, 0.88, 0.42, 0.58];
        double[] cy = [0.22, 0.18, 0.72, 0.86, 0.52];
        double[] r = [0.62, 0.5, 0.46, 0.4, 0.34];
        double[] speed = [0.05, 0.08, 0.06, 0.07, 0.09];
        double[] phase = [0.0, 1.7, 3.1, 4.6, 5.5];
        double[] ax = [0.05, 0.06, 0.04, 0.05, 0.03];
        double[] ay = [0.04, 0.05, 0.06, 0.03, 0.05];

        var blobs = new Blob[BlobCount];
        for (int i = 0; i < blobs.Length; i++)
        {
            blobs[i] = new Blob(keys[i], cx[i], cy[i], r[i], speed[i], phase[i], ax[i], ay[i]);
        }

        return blobs;
    }

    private sealed class Blob(
        string colorKey,
        double x,
        double y,
        double radius,
        double speed,
        double phase,
        double amplitudeX,
        double amplitudeY)
    {
        public string ColorKey { get; } = colorKey;

        public double Radius { get; } = radius;

        public Point Center(Size size, double time)
        {
            double dx = Math.Sin((time * speed) + phase) * amplitudeX;
            double dy = Math.Cos((time * speed * 0.8) + phase) * amplitudeY;
            return new Point((x + dx) * size.Width, (y + dy) * size.Height);
        }
    }
}
