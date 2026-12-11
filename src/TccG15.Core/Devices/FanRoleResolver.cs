using TccG15.Core.Protocol;

namespace TccG15.Core.Devices;

/// <summary>
/// 风扇角色提示表。只在「关联传感器给不出角色」时作为兜底依据。
/// </summary>
/// <remarks>
/// 2026-12-08 在真机(Dell G15 5510 / BIOS 1.43.0)上实测修正:
/// <list type="bullet">
/// <item>发现两个风扇:<c>fan50 → 关联传感器 [1]</c>(67 ℃,活动)、<c>fan51 → 关联传感器 [6]</c>(0 ℃,独显断电)。</item>
/// <item>与上游 <c>AWCCThermal.py</c> 的 <c>CPUFanIdx = 0 / GPUFanIdx = 1</c>(发现顺序)一致:
/// <b>50 = CPU、51 = GPU</b>。</item>
/// <item>仓库里 <c>wmi-test.py</c> 的 <c>CPU_FAN_ID = 0x33 / GPU_FAN_ID = 0x32</c> 在 5510 上是**反的**,
/// 旧提示表照抄它导致真机上两个风扇都被判成 Conflict → Unknown。</item>
/// </list>
/// 其它 fanId(如 <c>FanIDOrder = {50, 59, 51, 60}</c> 里的 59/60)仍无证据,继续留空。
/// </remarks>
public sealed class FanRoleHints
{
    public static readonly FanRoleHints Default = new(new Dictionary<int, FanRole>
    {
        [0x32] = FanRole.Cpu,  // 50:真机实测 CPU(传感器 1)
        [0x33] = FanRole.Gpu,  // 51:真机实测 GPU(传感器 6)
    });

    public static readonly FanRoleHints Empty = new(new Dictionary<int, FanRole>());

    private readonly Dictionary<int, FanRole> _byFanId;

    public FanRoleHints(IReadOnlyDictionary<int, FanRole> byFanId) =>
        _byFanId = new Dictionary<int, FanRole>(byFanId);

    public bool TryGet(int fanId, out FanRole role) => _byFanId.TryGetValue(fanId, out role);
}

/// <summary>
/// 风扇 → 角色解析(ADR-008)。优先级:关联传感器证据 &gt; 机型提示表;
/// 两者冲突则判为 <see cref="FanRole.Unknown"/>,绝不静默猜一个。
/// </summary>
public static class FanRoleResolver
{
    public static IReadOnlyList<FanDescriptor> Resolve(IReadOnlyList<FanDescriptor> fans, FanRoleHints? hints = null)
    {
        hints ??= FanRoleHints.Default;
        var resolved = new List<FanDescriptor>(fans.Count);
        foreach (FanDescriptor fan in fans)
        {
            (FanRole role, FanRoleSource source) = ResolveOne(fan, hints);
            resolved.Add(fan with { Role = role, RoleSource = source });
        }

        return resolved;
    }

    private static (FanRole Role, FanRoleSource Source) ResolveOne(FanDescriptor fan, FanRoleHints hints)
    {
        FanRole sensorRole = RoleFromSensors(fan.SensorIds);
        bool hasHint = hints.TryGet(fan.FanId, out FanRole hintRole);

        switch (sensorRole)
        {
            case FanRole.Unknown when hasHint:
                return (hintRole, FanRoleSource.Hint);
            case FanRole.Unknown:
                return (FanRole.Unknown, FanRoleSource.None);
            default:
                if (hasHint && hintRole != sensorRole)
                {
                    // 证据互相矛盾:宁可显示「风扇 N」,也不给用户错误标签。
                    return (FanRole.Unknown, FanRoleSource.Conflict);
                }

                return (sensorRole, FanRoleSource.Sensor);
        }
    }

    /// <summary>
    /// 传感器 → 角色:优先看关联传感器的**第一个**(上游就是用第一个当该风扇温度),
    /// 首个不是已知传感器时,再退化为全程匹配。
    /// </summary>
    public static FanRole RoleFromSensors(IReadOnlyList<int> sensorIds)
    {
        if (sensorIds.Count == 0)
        {
            return FanRole.Unknown;
        }

        FanRole primary = RoleFromSingleSensor(sensorIds[0]);
        if (primary != FanRole.Unknown)
        {
            return primary;
        }

        bool hasCpu = false;
        bool hasGpu = false;
        foreach (int id in sensorIds)
        {
            FanRole role = RoleFromSingleSensor(id);
            hasCpu |= role == FanRole.Cpu;
            hasGpu |= role == FanRole.Gpu;
        }

        if (hasCpu && !hasGpu)
        {
            return FanRole.Cpu;
        }

        if (hasGpu && !hasCpu)
        {
            return FanRole.Gpu;
        }

        return FanRole.Unknown;
    }

    private static FanRole RoleFromSingleSensor(int sensorId) => sensorId switch
    {
        AwccIds.KnownCpuSensor => FanRole.Cpu,
        AwccIds.KnownGpuSensor => FanRole.Gpu,
        _ => FanRole.Unknown,
    };
}
