namespace TccG15.Core.Devices;

/// <summary>风扇在系统中的「角色」。</summary>
public enum FanRole
{
    /// <summary>无法判定。UI 必须显示「风扇 N」而不是猜测 CPU/GPU。</summary>
    Unknown = 0,

    Cpu = 1,

    Gpu = 2,
}

/// <summary>角色判定依据,用于诊断页解释「为什么判成 CPU」。</summary>
public enum FanRoleSource
{
    None = 0,

    /// <summary>由「关联传感器的角色」推断(证据最强)。</summary>
    Sensor = 1,

    /// <summary>由机型提示表给出(经验值)。</summary>
    Hint = 2,

    /// <summary>传感器与提示表冲突,判为未知。</summary>
    Conflict = 3,
}

/// <summary>一个风扇的完整描述。</summary>
public sealed record FanDescriptor(
    int Index,
    int FanId,
    IReadOnlyList<int> SensorIds,
    FanRole Role,
    FanRoleSource RoleSource)
{
    /// <summary>用于 UI 的安全名称:角色确定时用 CPU/GPU,否则用序号。</summary>
    public string DisplayName => Role switch
    {
        FanRole.Cpu => "CPU",
        FanRole.Gpu => "GPU",
        _ => $"Fan {Index + 1}",
    };

    /// <summary>风扇温度取自关联传感器里的第一个(与上游一致)。</summary>
    public int? PrimarySensorId => SensorIds.Count > 0 ? SensorIds[0] : null;
}
