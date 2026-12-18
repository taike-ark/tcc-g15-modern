using TccG15.Core.Devices;
using TccG15.Core.Protocol;

namespace TccG15.Core.Session;

/// <summary>
/// 一次采样后的不可变视图。UI 只读它,不读硬件。
/// 做成 <c>readonly record struct</c> 是为了让 1 Hz 采样路径零分配。
/// </summary>
public readonly record struct ThermalSnapshot(
    long Sequence,
    TimeSpan At,
    int? CpuC,
    int? GpuC,
    int? CpuRpm,
    int? GpuRpm,
    ThermalMode Mode,
    ChannelHealth Health,
    Safety.FailSafeState FailSafeState,
    int? CpuFanSpeed,
    int? GpuFanSpeed,
    int? CpuFanPercent,
    int? GpuFanPercent)
{
    public bool HasTemperatures => CpuC.HasValue && GpuC.HasValue;

    public bool IsDeviceUsable => Health is ChannelHealth.Ok or ChannelHealth.Degraded;

    public static ThermalSnapshot Empty => default;
}

/// <summary>模式执行器:由宿主(App)实现「真正把模式写下去」,会话只负责决策。</summary>
public interface IModeController
{
    ThermalMode CurrentMode { get; }

    /// <summary>
    /// 写硬件并保存模式。<paramref name="userInitiated"/> 为 false 表示失效保护/
    /// 通道恢复等内部动作:不能取消「复位时恢复原模式」的承诺。
    /// </summary>
    bool TryApplyMode(ThermalMode mode, bool userInitiated = true);
}

/// <summary>采样参数。</summary>
public sealed class ThermalSessionOptions
{
    /// <summary>采样周期,旧版固定 1000 ms。</summary>
    public TimeSpan SamplePeriod { get; init; } = TimeSpan.FromSeconds(1);

    /// <summary>同一风扇两次写占空比的最小间隔(旧版滑杆去抖 500 ms,新版更跟手)。</summary>
    public TimeSpan FanWriteMinInterval { get; init; } = TimeSpan.FromMilliseconds(200);

    /// <summary>目标占空比与上次写下的值相差多少才值得再写(避免无意义刷硬件)。</summary>
    public int FanWriteDeadband { get; init; } = 3;

    /// <summary>是否记录历史点。</summary>
    public bool HistoryEnabled { get; init; } = true;

    public int HistoryCapacity { get; init; } = History.HistoryBuffer.DefaultCapacity;
}
