using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using TccG15.Ui.Animation;
using TccG15.Ui.Theming;

namespace TccG15.Ui.Controls;

/// <summary>
/// 玻璃拟态面板：磨砂背景（采样 <see cref="GlassBackdrop"/> 的模糊快照）+ 折射放大 +
/// 顶部受光边 + 指针高光 + 外发光 + 悬停弹簧抬升。
/// </summary>
/// <remarks>
/// 继承 <see cref="Border"/> 是为了直接复用 Padding / Child / CornerRadius 与样式体系；
/// 视觉全部在 <see cref="OnRender"/> 里自绘，子内容仍由框架正常渲染（在玻璃之上）。
/// </remarks>
public sealed class GlassSurface : Border
{
    public static readonly DependencyProperty TintOpacityProperty = DependencyProperty.Register(
        nameof(TintOpacity), typeof(double), typeof(GlassSurface),
        new FrameworkPropertyMetadata(0.92d, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty RefractionProperty = DependencyProperty.Register(
        nameof(Refraction), typeof(double), typeof(GlassSurface),
        new FrameworkPropertyMetadata(1.035d, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty ReflectionOpacityProperty = DependencyProperty.Register(
        nameof(ReflectionOpacity), typeof(double), typeof(GlassSurface),
        new FrameworkPropertyMetadata(0.5d, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty ShowGlowProperty = DependencyProperty.Register(
        nameof(ShowGlow), typeof(bool), typeof(GlassSurface),
        new FrameworkPropertyMetadata(true, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty LiftOnHoverProperty = DependencyProperty.Register(
        nameof(LiftOnHover), typeof(bool), typeof(GlassSurface),
        new FrameworkPropertyMetadata(true, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty GlowBrushProperty = DependencyProperty.Register(
        nameof(GlowBrush), typeof(Brush), typeof(GlassSurface),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty GlowLevelProperty = DependencyProperty.Register(
        nameof(GlowLevel), typeof(double), typeof(GlassSurface),
        new FrameworkPropertyMetadata(0.22d, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty PointerProperty = DependencyProperty.Register(
        nameof(Pointer), typeof(Point), typeof(GlassSurface),
        new FrameworkPropertyMetadata(new Point(-1, -1), FrameworkPropertyMetadataOptions.AffectsRender));

    private ImageBrush? _backdropBrush;
    private ImageSource? _brushSource;
    private readonly TranslateTransform _lift = new();

    public GlassSurface()
    {
        RenderTransform = _lift;
        Background = Brushes.Transparent;
        BorderThickness = new Thickness(0);
        MouseEnter += OnMouseEnter;
        MouseLeave += OnMouseLeave;
        Loaded += (_, _) => GlassBackdrop.SnapshotUpdated += OnBackdropUpdated;
        Unloaded += (_, _) => GlassBackdrop.SnapshotUpdated -= OnBackdropUpdated;
    }

    public double TintOpacity
    {
        get => (double)GetValue(TintOpacityProperty);
        set => SetValue(TintOpacityProperty, value);
    }

    public double Refraction
    {
        get => (double)GetValue(RefractionProperty);
        set => SetValue(RefractionProperty, value);
    }

    public double ReflectionOpacity
    {
        get => (double)GetValue(ReflectionOpacityProperty);
        set => SetValue(ReflectionOpacityProperty, value);
    }

    public bool ShowGlow
    {
        get => (bool)GetValue(ShowGlowProperty);
        set => SetValue(ShowGlowProperty, value);
    }

    /// <summary>悬停时是否抬升。外壳(标题栏/侧栏/状态栏)关掉，避免整条导航移动。</summary>
    public bool LiftOnHover
    {
        get => (bool)GetValue(LiftOnHoverProperty);
        set => SetValue(LiftOnHoverProperty, value);
    }

    public Brush? GlowBrush
    {
        get => (Brush?)GetValue(GlowBrushProperty);
        set => SetValue(GlowBrushProperty, value);
    }

    public double GlowLevel
    {
        get => (double)GetValue(GlowLevelProperty);
        set => SetValue(GlowLevelProperty, value);
    }

    public Point Pointer
    {
        get => (Point)GetValue(PointerProperty);
        set => SetValue(PointerProperty, value);
    }

    /// <summary>可选：显式指定背景；不设则使用当前窗口的 <see cref="GlassBackdrop.Current"/>。</summary>
    public GlassBackdrop? Backdrop { get; set; }

    protected override void OnRender(DrawingContext drawingContext)
    {
        base.OnRender(drawingContext);

        double width = ActualWidth;
        double height = ActualHeight;
        if (width < 2 || height < 2)
        {
            return;
        }

        var rect = new Rect(0, 0, width, height);
        double radius = Math.Max(0, CornerRadius.TopLeft);
        var clip = new RectangleGeometry(rect, radius, radius);
        clip.Freeze();

        bool glass = EnableGlass();
        ImageBrush? backdropBrush = glass ? GetBackdropBrush(rect) : null;

        drawingContext.PushClip(clip);

        if (backdropBrush is not null)
        {
            drawingContext.DrawRectangle(backdropBrush, null, rect);
        }
        else
        {
            // 没有背景快照（玻璃关闭/渲染早期）→ 用实色卡片兜底，保证可读性。
            drawingContext.DrawRectangle(ThemeBrushes.Get("CardBg"), null, rect);
        }

        drawingContext.PushOpacity(Math.Clamp(TintOpacity, 0, 1));
        drawingContext.DrawRectangle(ThemeBrushes.Get("GlassTint"), null, rect);
        drawingContext.Pop();

        DrawTopLight(drawingContext, rect);
        DrawReflection(drawingContext, rect, radius);
        DrawPointerGloss(drawingContext, rect, radius);

        drawingContext.Pop();

        DrawRim(drawingContext, rect, radius);

        if (ShowGlow)
        {
            DrawGlow(drawingContext, rect, radius);
        }
    }

    private bool EnableGlass()
    {
        GlassBackdrop? backdrop = Backdrop ?? GlassBackdrop.Resolve(this);
        return backdrop is { Enabled: true, Snapshot: not null } && backdrop.ActualWidth > 2 && backdrop.ActualHeight > 2;
    }

    private ImageBrush? GetBackdropBrush(Rect rect)
    {
        GlassBackdrop? backdrop = Backdrop ?? GlassBackdrop.Resolve(this);
        if (backdrop?.Snapshot is null)
        {
            return null;
        }

        double backdropWidth = backdrop.ActualWidth;
        double backdropHeight = backdrop.ActualHeight;
        if (backdropWidth < 2 || backdropHeight < 2)
        {
            return null;
        }

        Point origin;
        try
        {
            origin = TransformToVisual(backdrop).Transform(new Point(0, 0));
        }
        catch (InvalidOperationException)
        {
            return null;
        }

        double u0 = origin.X / backdropWidth;
        double v0 = origin.Y / backdropHeight;
        double du = rect.Width / backdropWidth;
        double dv = rect.Height / backdropHeight;

        double scale = Math.Clamp(Refraction, 1.0, 1.12);
        double pointerX = Pointer.X < 0 ? 0.5 : Math.Clamp(Pointer.X / Math.Max(1, rect.Width), 0, 1);
        double pointerY = Pointer.Y < 0 ? 0.5 : Math.Clamp(Pointer.Y / Math.Max(1, rect.Height), 0, 1);

        double zoomWidth = du / scale;
        double zoomHeight = dv / scale;
        double u = u0 + ((du - zoomWidth) * pointerX);
        double v = v0 + ((dv - zoomHeight) * pointerY);

        u = Math.Clamp(u, 0, Math.Max(0, 1 - zoomWidth));
        v = Math.Clamp(v, 0, Math.Max(0, 1 - zoomHeight));

        if (_backdropBrush is null || !ReferenceEquals(_brushSource, backdrop.Snapshot))
        {
            _backdropBrush = new ImageBrush(backdrop.Snapshot)
            {
                Stretch = Stretch.Fill,
                ViewboxUnits = BrushMappingMode.RelativeToBoundingBox,
                AlignmentX = AlignmentX.Left,
                AlignmentY = AlignmentY.Top,
            };
            _brushSource = backdrop.Snapshot;
        }

        _backdropBrush.Viewbox = new Rect(u, v, zoomWidth, zoomHeight);
        return _backdropBrush;
    }

    private void DrawTopLight(DrawingContext dc, Rect rect)
    {
        var highlight = new LinearGradientBrush
        {
            StartPoint = new Point(0, 0),
            EndPoint = new Point(1, 0),
            MappingMode = BrushMappingMode.RelativeToBoundingBox,
        };
        Color top = ColorOf("GlassStrokeTop", Color.FromArgb(89, 255, 255, 255));
        highlight.GradientStops.Add(new GradientStop(Color.FromArgb(0, top.R, top.G, top.B), 0.02));
        highlight.GradientStops.Add(new GradientStop(Color.FromArgb(190, top.R, top.G, top.B), 0.28));
        highlight.GradientStops.Add(new GradientStop(Color.FromArgb(110, top.R, top.G, top.B), 0.62));
        highlight.GradientStops.Add(new GradientStop(Color.FromArgb(0, top.R, top.G, top.B), 0.98));
        highlight.Freeze();

        var pen = new Pen(highlight, 1.2);
        pen.Freeze();
        dc.DrawLine(pen, new Point(rect.Left + 12, rect.Top + 0.6), new Point(rect.Right - 12, rect.Top + 0.6));

        // 顶部内侧的暗带 = 玻璃厚度（越靠近边缘越暗）。
        var thickness = new LinearGradientBrush
        {
            StartPoint = new Point(0, 0),
            EndPoint = new Point(0, 1),
            MappingMode = BrushMappingMode.RelativeToBoundingBox,
        };
        thickness.GradientStops.Add(new GradientStop(Color.FromArgb(38, 0, 0, 0), 0));
        thickness.GradientStops.Add(new GradientStop(Color.FromArgb(0, 0, 0, 0), 1));
        thickness.Freeze();
        dc.DrawRectangle(thickness, null, new Rect(rect.Left + 1, rect.Top + 1, Math.Max(0, rect.Width - 2), Math.Min(18, rect.Height)));
    }

    private void DrawReflection(DrawingContext dc, Rect rect, double radius)
    {
        double opacity = Math.Clamp(ReflectionOpacity, 0, 1);
        if (opacity <= 0.01)
        {
            return;
        }

        var sheen = new LinearGradientBrush
        {
            StartPoint = new Point(0.1, 0),
            EndPoint = new Point(0.9, 1),
            MappingMode = BrushMappingMode.RelativeToBoundingBox,
        };
        sheen.GradientStops.Add(new GradientStop(Color.FromArgb(0, 255, 255, 255), 0.28));
        sheen.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(80 * opacity), 255, 255, 255), 0.46));
        sheen.GradientStops.Add(new GradientStop(Color.FromArgb((byte)(26 * opacity), 255, 255, 255), 0.55));
        sheen.GradientStops.Add(new GradientStop(Color.FromArgb(0, 255, 255, 255), 0.72));
        sheen.Freeze();

        var clip = new RectangleGeometry(rect, radius, radius);
        clip.Freeze();
        dc.PushClip(clip);
        dc.DrawRectangle(sheen, null, rect);
        dc.Pop();
    }

    private void DrawPointerGloss(DrawingContext dc, Rect rect, double radius)
    {
        if (Pointer.X < 0 || Pointer.Y < 0)
        {
            return;
        }

        // 指针柔光约 3 个系统光标大小（96px 直径），只做「表面被照亮」的暗示，不铺满整张卡。
        const double Radius = 48;
        var glow = new RadialGradientBrush
        {
            MappingMode = BrushMappingMode.Absolute,
            Center = Pointer,
            GradientOrigin = Pointer,
            RadiusX = Radius,
            RadiusY = Radius,
        };
        glow.GradientStops.Add(new GradientStop(Color.FromArgb(34, 255, 255, 255), 0));
        glow.GradientStops.Add(new GradientStop(Color.FromArgb(0, 255, 255, 255), 1));
        glow.Freeze();

        var clip = new RectangleGeometry(rect, radius, radius);
        clip.Freeze();
        dc.PushClip(clip);
        dc.DrawRectangle(glow, null, rect);
        dc.Pop();
    }

    private void DrawRim(DrawingContext dc, Rect rect, double radius)
    {
        Color top = ColorOf("GlassStrokeTop", Color.FromArgb(89, 255, 255, 255));
        Color bottom = ColorOf("GlassStrokeBottom", Color.FromArgb(15, 255, 255, 255));
        var rim = new LinearGradientBrush
        {
            StartPoint = new Point(0, 0),
            EndPoint = new Point(0, 1),
            MappingMode = BrushMappingMode.RelativeToBoundingBox,
        };
        rim.GradientStops.Add(new GradientStop(top, 0));
        rim.GradientStops.Add(new GradientStop(Color.FromArgb(24, top.R, top.G, top.B), 0.42));
        rim.GradientStops.Add(new GradientStop(bottom, 1));
        rim.Freeze();

        var pen = new Pen(rim, 1);
        pen.Freeze();
        var rimRect = new Rect(rect.Left + 0.5, rect.Top + 0.5, Math.Max(0, rect.Width - 1), Math.Max(0, rect.Height - 1));
        dc.DrawRoundedRectangle(null, pen, rimRect, radius, radius);
    }

    private void DrawGlow(DrawingContext dc, Rect rect, double radius)
    {
        double level = Math.Clamp(GlowLevel, 0, 1);
        if (level <= 0.01)
        {
            return;
        }

        Brush glowBrush = GlowBrush ?? ThemeBrushes.Get("GlassGlow");
        if (glowBrush is SolidColorBrush solid)
        {
            Color hot = solid.Color;
            // 发光宽度按控件尺寸自适应：小控件(如 50px 的 FAB)不能被 20px 的光晕糊住。
            double unit = Math.Clamp(Math.Min(rect.Width, rect.Height) * 0.045, 2, 6.5);
            for (int i = 0; i < 3; i++)
            {
                double thickness = unit * (1 + (i * 0.8));
                int alpha = Math.Clamp((int)(level * (34 - (i * 10))), 0, 255);
                if (alpha == 0)
                {
                    continue;
                }

                var pen = new Pen(new SolidColorBrush(Color.FromArgb((byte)alpha, hot.R, hot.G, hot.B)), thickness);
                pen.Freeze();
                var glowRect = new Rect(
                    rect.Left - (thickness / 2),
                    rect.Top - (thickness / 2),
                    rect.Width + thickness,
                    rect.Height + thickness);
                dc.DrawRoundedRectangle(null, pen, glowRect, radius + (thickness / 2), radius + (thickness / 2));
            }
        }
    }

    private static Color ColorOf(string key, Color fallback) =>
        ThemeBrushes.Get(key) is SolidColorBrush solid ? solid.Color : fallback;

    private bool MotionAllowed()
    {
        GlassBackdrop? backdrop = GlassBackdrop.Resolve(this);
        return (backdrop?.Motion ?? true) && SystemParameters.ClientAreaAnimation;
    }

    private void OnMouseEnter(object sender, MouseEventArgs e)
    {
        if (!MotionAllowed())
        {
            SetGlow(0.9);
            return;
        }

        var glow = new DoubleAnimation(0.68, TimeSpan.FromMilliseconds(520))
        {
            EasingFunction = new SpringEase { Stiffness = 240, Damping = 15 },
        };
        BeginAnimation(GlowLevelProperty, glow);

        if (!LiftOnHover)
        {
            SetGlow(0.68);
            return;
        }

        var lift = new DoubleAnimation(-2, TimeSpan.FromMilliseconds(280))
        {
            EasingFunction = new SpringEase { Stiffness = 300, Damping = 18 },
        };
        _lift.BeginAnimation(TranslateTransform.YProperty, lift);
    }

    private void OnMouseLeave(object sender, MouseEventArgs e)
    {
        SetGlow(0.22);
        if (MotionAllowed() && LiftOnHover)
        {
            var lift = new DoubleAnimation(0, TimeSpan.FromMilliseconds(240))
            {
                EasingFunction = new SpringEase { Stiffness = 300, Damping = 20 },
            };
            _lift.BeginAnimation(TranslateTransform.YProperty, lift);
        }
        else
        {
            _lift.Y = 0;
        }

        Pointer = new Point(-1, -1);
    }

    private void SetGlow(double value)
    {
        if (MotionAllowed())
        {
            var glow = new DoubleAnimation(value, TimeSpan.FromMilliseconds(480))
            {
                EasingFunction = new SpringEase { Stiffness = 260, Damping = 18 },
            };
            BeginAnimation(GlowLevelProperty, glow);
        }
        else
        {
            GlowLevel = value;
        }
    }

    private void OnBackdropUpdated(object? sender, EventArgs e) => InvalidateVisual();

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        Pointer = e.GetPosition(this);
    }
}
