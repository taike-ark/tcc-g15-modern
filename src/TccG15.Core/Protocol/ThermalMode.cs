namespace TccG15.Core.Protocol;

/// <summary>
/// 热模式取值。数值来自上游 <c>WMI-AWCC-doc.md</c> 的 ThermalMode 枚举,
/// 以及 <c>Backend/AWCCWmiWrapper.py</c> 里实际使用到的三个值。
/// 只有 <see cref="Custom"/>、<see cref="Balanced"/>、<see cref="GMode"/> 被上游 UI 使用,
/// 其余值在不同机型上的支持度未知,默认不暴露给用户。
/// </summary>
public enum ThermalMode : byte
{
    /// <summary>自定义:用户手动设定风扇占空比。</summary>
    Custom = 0,

    /// <summary>静音(上游未使用)。</summary>
    Quiet = 150,

    /// <summary>均衡。</summary>
    Balanced = 151,

    /// <summary>性能(上游未使用)。</summary>
    Performance = 152,

    /// <summary>全速(上游未使用)。</summary>
    FullSpeed = 153,

    /// <summary>USTT 均衡:部分机型 151 无效时的替代值。</summary>
    UsttBalanced = 160,

    /// <summary>USTT 性能(上游未使用)。</summary>
    UsttPerformance = 161,

    /// <summary>USTT 酷冷(上游未使用)。</summary>
    UsttCool = 162,

    /// <summary>USTT 静音(上游未使用)。</summary>
    UsttQuiet = 163,

    /// <summary>USTT 全速(上游未使用)。</summary>
    UsttFullSpeed = 164,

    /// <summary>USTT 省电(上游未使用)。</summary>
    UsttBatterySaver = 165,

    /// <summary>G 模式:风扇全速。</summary>
    GMode = 171,
}

public static class ThermalModes
{
    /// <summary>上游 UI 真正暴露给用户的三种模式,顺序与旧版分段控件一致。</summary>
    public static readonly ThermalMode[] UserSelectable = [ThermalMode.Custom, ThermalMode.Balanced, ThermalMode.GMode];

    /// <summary>旧版设置里存的是枚举名(Balanced / G_Mode / Custom)。</summary>
    public static bool TryParseLegacy(string? text, out ThermalMode mode)
    {
        mode = ThermalMode.Balanced;
        if (string.IsNullOrWhiteSpace(text))
        {
            return false;
        }

        switch (text.Trim())
        {
            case "Balanced":
                mode = ThermalMode.Balanced;
                return true;
            case "G_Mode":
            case "GMode":
            case "G Mode":
                mode = ThermalMode.GMode;
                return true;
            case "Custom":
                mode = ThermalMode.Custom;
                return true;
            default:
                return false;
        }
    }

    public static bool IsUserSelectable(ThermalMode mode) =>
        mode is ThermalMode.Custom or ThermalMode.Balanced or ThermalMode.GMode;

    /// <summary>用于日志/通知的可读名称(与旧版 UI 文案保持一致)。</summary>
    public static string ToDisplayName(ThermalMode mode) => mode switch
    {
        ThermalMode.Custom => "Custom",
        ThermalMode.Balanced => "Balanced",
        ThermalMode.GMode => "G Mode",
        _ => mode.ToString(),
    };

    /// <summary>旧版 QSettings 里使用的枚举名(G_Mode 带下划线)。</summary>
    public static string ToLegacyName(ThermalMode mode) => mode switch
    {
        ThermalMode.GMode => "G_Mode",
        _ => mode.ToString(),
    };
}
