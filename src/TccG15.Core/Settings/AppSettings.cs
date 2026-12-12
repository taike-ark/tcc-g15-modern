namespace TccG15.Core.Settings;

public enum ThemePreference
{
    System = 0,
    Light = 1,
    Dark = 2,
}

/// <summary>
/// 应用配置模型。字段含义尽量与旧版 <c>QSettings</c> 一一对应,便于无损迁移。
/// </summary>
public sealed record AppSettings
{
    public const int CurrentSchemaVersion = 1;

    public int SchemaVersion { get; init; } = CurrentSchemaVersion;

    /// <summary>当前热模式。</summary>
    public Protocol.ThermalMode Mode { get; init; } = Protocol.ThermalMode.Balanced;

    /// <summary>自定义模式下 CPU 风扇占空比(固件单位 0..255)。</summary>
    public int CpuFanSpeed { get; init; } = 60;

    /// <summary>自定义模式下 GPU 风扇占空比(固件单位 0..255)。</summary>
    public int GpuFanSpeed { get; init; } = 60;

    public bool FailSafeEnabled { get; init; } = true;

    public int CpuThresholdC { get; init; } = 95;

    public int GpuThresholdC { get; init; } = 85;

    /// <summary>温度超限需要持续多少秒才触发失效保护(旧版 8 s;F8 允许 5/8/15)。</summary>
    public int TriggerDelaySeconds { get; init; } = 8;

    /// <summary>温度恢复后多少秒复位(旧版 60 s;F8 允许 30/60/120)。</summary>
    public int ResetDelaySeconds { get; init; } = 60;

    /// <summary>传感器连续读取失败是否也触发失效保护(旧版行为为「是」)。</summary>
    public bool TripOnSensorFailure { get; init; } = true;

    /// <summary>失效保护触发/复位时是否弹通知。</summary>
    public bool NotifyOnFailSafe { get; init; } = true;

    /// <summary>关闭窗口时最小化到托盘;<c>null</c> 表示还没问过用户。</summary>
    public bool? MinimizeOnClose { get; init; }

    /// <summary>窗口左上角位置(像素);<c>null</c> 表示居中。</summary>
    public int? WindowX { get; init; }

    public int? WindowY { get; init; }

    public int? WindowWidth { get; init; }

    public int? WindowHeight { get; init; }

    public ThemePreference Theme { get; init; } = ThemePreference.System;

    /// <summary>采样周期(毫秒),旧版固定 1000。</summary>
    public int SamplePeriodMs { get; init; } = 1000;

    /// <summary>是否记录历史曲线。</summary>
    public bool HistoryEnabled { get; init; } = true;

    /// <summary>G 模式全局热键(VK code),旧版固定 0x80。</summary>
    public int HotKeyVk { get; init; } = 0x80;

    /// <summary>热键修饰键位掩码(Alt=1、Ctrl=2、Shift=4、Win=8);0 表示不按修饰键。</summary>
    public int HotKeyModifiers { get; init; }

    public bool HotKeyEnabled { get; init; } = true;

    /// <summary>玻璃拟态外观(背景模糊/折射/边缘光);关闭后回退为实色卡片。</summary>
    public bool GlassEnabled { get; init; } = false;

    /// <summary>界面动效(弹簧过渡/滑入/悬浮);关闭后即时切换,尊重「减少动画」。</summary>
    public bool MotionEnabled { get; init; } = true;

    /// <summary>是否启用风扇曲线(关闭时 Custom 模式用固定占空比,行为与旧版一致)。</summary>
    public bool CurveEnabled { get; init; }

    /// <summary>CPU 风扇曲线节点(温度 ≤ 105 ℃,速度 0..255);空数组表示用预设。</summary>
    public IReadOnlyList<CurvePointSetting> CpuCurve { get; init; } = Array.Empty<CurvePointSetting>();

    /// <summary>GPU 风扇曲线节点。</summary>
    public IReadOnlyList<CurvePointSetting> GpuCurve { get; init; } = Array.Empty<CurvePointSetting>();

    /// <summary>当前曲线预设名(静音/均衡/性能),用于设置页显示与「恢复预设」。</summary>
    public string CurvePreset { get; init; } = "均衡";

    /// <summary>迁移来源标记,便于诊断与「不再提示」判断。</summary>
    public string? MigrationSource { get; init; }

    /// <summary>是否已经提示过「检测到旧版自启任务 TCC_G15」(F6:只提示一次)。</summary>
    public bool LegacyTaskNoticed { get; init; }
}

/// <summary>配置文件里的曲线节点(与 <c>Core.Curve.CurvePoint</c> 对应,单独定义以免 Curve 命名空间被 Settings 依赖)。</summary>
public readonly record struct CurvePointSetting(int TempC, int Speed);

/// <summary>配置读写接口。<c>Core</c> 只定义契约,实际落在 App 层(JSON + 原子替换)。</summary>
public interface ISettingsStore
{
    AppSettings Load();

    void Save(AppSettings settings);
}

/// <summary>旧版 QSettings 读取接口,用于一次性迁移。</summary>
public interface ILegacySettingsReader
{
    string? GetString(string key);

    bool? GetBool(string key);

    int? GetInt(string key);
}
