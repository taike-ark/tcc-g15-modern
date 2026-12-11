using System.Drawing;
using System.Drawing.Drawing2D;
using TccG15.Core.Protocol;

namespace TccG15.AppHost.Tray;

/// <summary>
/// 托盘图标绘制:圆角底盘 + 主温度大字 + 底部模式色条(青=均衡、橙=G、灰=自定义)。
/// 旧版把两个温度数字塞进 16×16,几乎看不清;这里改成「一个可读的大数字 + 颜色语义」。
/// 纯 GDI+ 绘制,跟随系统缩放选择像素尺寸。
/// </summary>
internal static class TrayIconRenderer
{
    // 与 Themes/Dark.xaml 的语义色保持一致(托盘在系统层,取不到 WPF 资源,只能镜像这几个值)。
    private static readonly Color DarkBase = Color.FromArgb(0x16, 0x1B, 0x22);
    private static readonly Color LightBase = Color.FromArgb(0xF3, 0xF5, 0xF8);
    private static readonly Color TextOnDark = Color.FromArgb(0xE6, 0xED, 0xF3);
    private static readonly Color TextOnLight = Color.FromArgb(0x1F, 0x23, 0x28);
    private static readonly Color Accent = Color.FromArgb(0x4C, 0x8D, 0xFF);
    private static readonly Color GMode = Color.FromArgb(0xFF, 0x6B, 0x35);
    private static readonly Color Warn = Color.FromArgb(0xD2, 0x99, 0x22);
    private static readonly Color Danger = Color.FromArgb(0xF8, 0x51, 0x49);
    private static readonly Color Muted = Color.FromArgb(0x9B, 0xA7, 0xB4);

    /// <summary>画一张 <paramref name="size"/>×<paramref name="size"/> 的图标(调用方负责 dispose)。</summary>
    public static Bitmap Render(int size, int? temperature, ThermalMode mode, bool lightTaskbar)
    {
        int pixels = Math.Clamp(size, 12, 64);
        var bitmap = new Bitmap(pixels, pixels);
        using Graphics graphics = Graphics.FromImage(bitmap);
        graphics.SmoothingMode = SmoothingMode.AntiAlias;
        graphics.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;
        graphics.Clear(Color.Transparent);

        Color baseColor = lightTaskbar ? LightBase : DarkBase;
        Color textColor = lightTaskbar ? TextOnLight : TextOnDark;
        Color modeColor = ModeColor(mode);

        using (var background = new SolidBrush(baseColor))
        {
            float radius = Math.Max(2f, pixels * 0.22f);
            graphics.FillRoundedRectangle(background, 0, 0, pixels - 1, pixels - 1, radius);
        }

        // 温度数字:12 px 图标不画数字(读不清),32 px 以上才值得画。
        if (pixels >= 20 && temperature is int temp)
        {
            string digits = temp.ToString();

            // 两位数用较小字号,保证 16×16/20×20 也不裁字。
            float fontSize = digits.Length >= 3 ? pixels * 0.42f : digits.Length == 2 ? pixels * 0.52f : pixels * 0.60f;
            using var font = new Font("Segoe UI", fontSize, FontStyle.Bold, GraphicsUnit.Pixel);
            using var brush = new SolidBrush(ColorForTemperature(temp, textColor));
            using var format = new StringFormat
            {
                Alignment = StringAlignment.Center,
                LineAlignment = StringAlignment.Center,
            };
            var bounds = new RectangleF(0, -pixels * 0.06f, pixels, pixels);
            graphics.DrawString(digits, font, brush, bounds, format);
        }

        // 底部模式色条
        using (var strip = new SolidBrush(modeColor))
        {
            float stripHeight = Math.Max(2f, pixels * 0.16f);
            float inset = pixels * 0.22f;
            graphics.FillRoundedRectangle(
                strip,
                inset,
                pixels - stripHeight - (pixels * 0.12f),
                pixels - (inset * 2),
                stripHeight,
                stripHeight / 2);
        }

        return bitmap;
    }

    private static Color ModeColor(ThermalMode mode) => mode switch
    {
        ThermalMode.GMode => GMode,
        ThermalMode.Custom => Muted,
        _ => Accent,
    };

    private static Color ColorForTemperature(int temperature, Color normal) => temperature switch
    {
        >= 95 => Danger,
        >= 85 => Warn,
        _ => normal,
    };

    private static void FillRoundedRectangle(this Graphics graphics, Brush brush, float x, float y, float width, float height, float radius)
    {
        float diameter = Math.Min(radius * 2, Math.Min(width, height));
        using var path = new GraphicsPath();
        path.AddArc(x, y, diameter, diameter, 180, 90);
        path.AddArc(x + width - diameter, y, diameter, diameter, 270, 90);
        path.AddArc(x + width - diameter, y + height - diameter, diameter, diameter, 0, 90);
        path.AddArc(x, y + height - diameter, diameter, diameter, 90, 90);
        path.CloseFigure();
        graphics.FillPath(brush, path);
    }
}
