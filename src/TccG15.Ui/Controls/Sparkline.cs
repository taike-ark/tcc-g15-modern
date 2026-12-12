using System.Windows;
using System.Windows.Media;

namespace TccG15.Ui.Controls;

/// <summary>
/// 迷你趋势条(火花线):固定 12 根圆角柱,按时间左→右、透明度递增。
/// 数据来自 <c>HistoryBuffer</c> 的降采样结果;没有数据时画一条底线,不闪烁。
/// 自绘 + OnRender,不建可视化树,1 Hz 更新不会造成布局抖动。
/// </summary>
public sealed class Sparkline : FrameworkElement
{
    public static readonly DependencyProperty ValuesProperty = DependencyProperty.Register(
        nameof(Values), typeof(IReadOnlyList<double>), typeof(Sparkline),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty BarBrushProperty = DependencyProperty.Register(
        nameof(BarBrush), typeof(Brush), typeof(Sparkline),
        new FrameworkPropertyMetadata(Brushes.DodgerBlue, FrameworkPropertyMetadataOptions.AffectsRender));

    public static readonly DependencyProperty BarCountProperty = DependencyProperty.Register(
        nameof(BarCount), typeof(int), typeof(Sparkline),
        new FrameworkPropertyMetadata(12, FrameworkPropertyMetadataOptions.AffectsRender));

    public IReadOnlyList<double>? Values
    {
        get => (IReadOnlyList<double>?)GetValue(ValuesProperty);
        set => SetValue(ValuesProperty, value);
    }

    public Brush BarBrush
    {
        get => (Brush)GetValue(BarBrushProperty);
        set => SetValue(BarBrushProperty, value);
    }

    public int BarCount
    {
        get => (int)GetValue(BarCountProperty);
        set => SetValue(BarCountProperty, value);
    }

    protected override void OnRender(DrawingContext drawingContext)
    {
        base.OnRender(drawingContext);

        double width = ActualWidth;
        double height = ActualHeight;
        int count = Math.Clamp(BarCount, 2, 64);
        if (width < count * 2 || height < 4)
        {
            return;
        }

        double gap = 4;
        double barWidth = Math.Max(2, (width - (gap * (count - 1))) / count);
        double minHeight = 3;
        IReadOnlyList<double>? values = Values;

        // 以数据自身的区间做缩放(留 10% 余量),而不是从 0 起:温度变化 5℃ 也能看出趋势。
        double max = 1;
        double min = 0;
        if (values is { Count: > 0 })
        {
            max = values.Max();
            min = values.Min();
            if (max - min < 1)
            {
                max = min + 1;
            }

            double padding = (max - min) * 0.1;
            min -= padding;
            max += padding;
        }

        double span = Math.Max(1e-6, max - min);
        for (int i = 0; i < count; i++)
        {
            double value = 0;
            if (values is not null && values.Count > 0)
            {
                int index = Math.Min(values.Count - 1, (int)((long)i * values.Count / count));
                value = Math.Clamp(values[index], min, max);
            }

            double barHeight = minHeight + ((height - minHeight) * ((value - min) / span));
            double x = i * (barWidth + gap);
            double y = height - barHeight;
            double opacity = 0.25 + (0.75 * i / (count - 1));

            drawingContext.PushOpacity(opacity);
            drawingContext.DrawRoundedRectangle(
                BarBrush,
                null,
                new Rect(x, y, barWidth, barHeight),
                radiusX: Math.Min(1.5, barWidth / 2),
                radiusY: Math.Min(1.5, barWidth / 2));
            drawingContext.Pop();
        }
    }
}
