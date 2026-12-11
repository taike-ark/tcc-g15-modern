using System.Globalization;

namespace TccG15.Core.Protocol;

/// <summary>
/// 返回值解释。<c>0xFFFFFFFF</c> 表示「该 ID 无效/不支持」,写操作则以 <c>0</c> 表示成功。
/// </summary>
public static class AwccResult
{
    public const uint Invalid = 0xFFFFFFFFu;

    /// <summary>
    /// 驱动「该选择子不支持」的另一种返回值。2026-12-08 真机实测:G15 5510 的
    /// <c>Thermal_Information(selector 6 = 转速%)</c> 返回 <c>0xFFFFFFFE</c>,不是文档里的 <c>0xFFFFFFFF</c>。
    /// 两者都必须当成「没有值」,否则 UI 会把 -2 ℃ / -2% 当成读数显示。
    /// </summary>
    public const uint Unsupported = 0xFFFFFFFEu;

    public static bool IsInvalid(uint raw) => raw == Invalid;

    public static bool IsUnsupported(uint raw) => raw == Invalid || raw == Unsupported;

    /// <summary>读操作:成功拿到有效数值。</summary>
    public static bool TryGetValue(uint raw, out int value)
    {
        if (raw == Invalid)
        {
            value = 0;
            return false;
        }

        value = unchecked((int)raw);
        return true;
    }

    /// <summary>写操作:<c>0</c> 为成功。</summary>
    public static bool IsSuccess(uint raw) => raw == 0u;

    /// <summary>
    /// 把 COM/WMI 变体值(可能是 int/long/uint/null)规范成原始返回值。
    /// 非整数一律视为无效——上游 <c>_call</c> 同样把「非整数」判为无效。
    /// </summary>
    public static bool TryNormalize(object? variant, out uint raw)
    {
        switch (variant)
        {
            case null:
                raw = Invalid;
                return false;
            case uint u:
                raw = u;
                return true;
            case int i:
                raw = unchecked((uint)i);
                return true;
            case short s:
                raw = unchecked((uint)s);
                return true;
            case ushort us:
                raw = us;
                return true;
            case byte b:
                raw = b;
                return true;
            case long l when l is >= int.MinValue and <= int.MaxValue:
                raw = unchecked((uint)(int)l);
                return true;
            case long:
                raw = Invalid;
                return false;
            case string str:
                // 某些 WMI 提供者会把无符号 32 位值序列化成字符串。
                if (uint.TryParse(str, NumberStyles.Integer, CultureInfo.InvariantCulture, out uint parsed))
                {
                    raw = parsed;
                    return true;
                }

                raw = Invalid;
                return false;
            default:
                raw = Invalid;
                return false;
        }
    }
}
