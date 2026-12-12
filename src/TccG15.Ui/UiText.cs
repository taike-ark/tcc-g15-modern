using TccG15.Core.Protocol;

namespace TccG15.Ui;

/// <summary>
/// 界面文案。先集中在一个类里(而不是散落在 XAML),等 F10 多语言落地时把它换成
/// <c>Core.Localization</c> 字典即可,页面绑定不用改。
/// </summary>
public static class UiText
{
    public const string AppName = "TCC-G15";

    public const string AppSubtitle = "Thermal Control Center";

    public static string ModeLabel(ThermalMode mode) => mode switch
    {
        ThermalMode.Custom => "自定义",
        ThermalMode.Balanced => "均衡",
        ThermalMode.GMode => "G 模式",
        _ => ThermalModes.ToDisplayName(mode),
    };

    /// <summary>模式分段控件的固定顺序(与旧版一致)。</summary>
    public static readonly ThermalMode[] ModeOrder =
    [
        ThermalMode.Custom,
        ThermalMode.Balanced,
        ThermalMode.GMode,
    ];

    public static string HealthLabel(Core.Devices.ChannelHealth health) => health switch
    {
        Core.Devices.ChannelHealth.Ok => "设备就绪",
        Core.Devices.ChannelHealth.Degraded => "设备不稳定",
        Core.Devices.ChannelHealth.Unavailable => "设备不可用",
        _ => "设备状态未知",
    };

    public static string HotkeyName(int virtualKey) => virtualKey switch
    {
        0x80 => "F17",
        >= 0x70 and <= 0x87 => $"F{virtualKey - 0x6F}",
        >= 0x41 and <= 0x5A => ((char)virtualKey).ToString(),
        >= 0x30 and <= 0x39 => ((char)virtualKey).ToString(),
        _ => $"0x{virtualKey:X2}",
    };

    /// <summary>把 VK + 修饰位掩码格式化成用户看得懂的组合键(掩码与 Win32 MOD_* 一致)。</summary>
    public static string HotkeyName(int virtualKey, int modifiers)
    {
        if (modifiers <= 0)
        {
            return HotkeyName(virtualKey);
        }

        var parts = new List<string>(5);
        if ((modifiers & 2) != 0)
        {
            parts.Add("Ctrl");
        }

        if ((modifiers & 1) != 0)
        {
            parts.Add("Alt");
        }

        if ((modifiers & 4) != 0)
        {
            parts.Add("Shift");
        }

        if ((modifiers & 8) != 0)
        {
            parts.Add("Win");
        }

        parts.Add(HotkeyName(virtualKey));
        return string.Join("+", parts);
    }
}
