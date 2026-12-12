using System.Windows;
using System.Windows.Media;
using TccG15.Core.Protocol;

namespace TccG15.Ui.Theming;

/// <summary>
/// 从主题字典里取画刷。规则:**颜色只有一个来源**——<c>Themes/Dark.xaml</c>/<c>Light.xaml</c>;
/// 代码里不允许出现颜色字面量(否则主题切换会漏),这里只按语义键查找。
/// </summary>
public static class ThemeBrushes
{
    public const string OkKey = "Ok";
    public const string WarnKey = "Warn";
    public const string DangerKey = "Danger";
    public const string AccentKey = "Accent";
    public const string GModeKey = "GMode";
    public const string TextSecondaryKey = "TextSecondary";
    public const string TextPrimaryKey = "TextPrimary";
    public const string DividerKey = "Divider";
    public const string StrokeKey = "Stroke";
    public const string CardInsetKey = "CardInsetBg";

    public static Brush Get(string key)
    {
        if (Application.Current?.TryFindResource(key) is Brush brush)
        {
            return brush;
        }

        return SystemColors.ControlTextBrush;
    }

    /// <summary>温度 → 语义色键(GPU 72/85、CPU 85/95,与 docs/03 §2.1 一致)。</summary>
    public static string KeyForTemperature(int? tempC, bool isCpu)
    {
        if (tempC is not int t)
        {
            return TextSecondaryKey;
        }

        int warnAt = isCpu ? 85 : 72;
        int dangerAt = isCpu ? 95 : 85;
        return t >= dangerAt ? DangerKey : t >= warnAt ? WarnKey : OkKey;
    }

    public static Brush ForTemperature(int? tempC, bool isCpu) => Get(KeyForTemperature(tempC, isCpu));

    public static string StatusText(int? tempC, bool isCpu)
    {
        if (tempC is not int t)
        {
            return "不可用";
        }

        int warnAt = isCpu ? 85 : 72;
        int dangerAt = isCpu ? 95 : 85;
        return t >= dangerAt ? "过热" : t >= warnAt ? "偏高" : "正常";
    }

    public static Brush ForMode(ThermalMode mode) => mode == ThermalMode.GMode ? Get(GModeKey) : Get(AccentKey);
}
