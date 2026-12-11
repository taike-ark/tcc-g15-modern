using TccG15.Core.Devices;
using TccG15.Core.Protocol;

namespace TccG15.Hardware;

public sealed class SimulatedChannelOptions
{
    /// <summary>是否把风扇角色设成经典的两风扇拓扑(fan 50=GPU、51=CPU)。</summary>
    public bool StandardTwoFans { get; init; } = true;

    /// <summary>温度读取是否返回无效值(模拟传感器坏掉)。</summary>
    public bool TemperatureInvalid { get; init; }

    /// <summary>每次调用是否模拟传输层失败(COM 异常)。</summary>
    public bool TransportFailure { get; init; }

    /// <summary>
    /// 模拟「温度随转速变化」。给定占空比返回温度,便于做闭环演示。
    /// </summary>
    public Func<int, int>? TemperatureFromSpeed { get; init; }

    /// <summary>是否记录调用历史(性能测试时关掉,避免 List 扩容干扰分配统计)。</summary>
    public bool RecordCalls { get; init; } = true;
}

/// <summary>
/// 可编程的模拟硬件通道。用途:
/// 1. 单元测试(无硬件/无管理员权限也能跑全链路);
/// 2. UI 开发与演示(<c>--simulate</c>);
/// 3. 故障注入(传输失败、传感器失效)验证降级逻辑。
/// </summary>
public sealed class SimulatedAwccChannel : IAwccChannel
{
    private readonly Dictionary<int, int[]> _fans = new();
    private readonly Dictionary<int, int> _fanSpeedPercent = new();
    private readonly List<(AwccMethod Method, uint Arg)> _calls = new();

    public SimulatedAwccChannel(SimulatedChannelOptions? options = null)
    {
        Options = options ?? new SimulatedChannelOptions();
        if (Options.StandardTwoFans)
        {
            // 与真机(Dell G15 5510)实测一致:50 → CPU(传感器 1),51 → GPU(传感器 6)。
            // 上游 AWCCThermal 按发现顺序取 CPU=第 1 个 / GPU=第 2 个,结论相同。
            _fans[50] = [AwccIds.KnownCpuSensor];
            _fans[51] = [AwccIds.KnownGpuSensor];
        }

        TemperatureProvider = sensorId => sensorId switch
        {
            AwccIds.KnownCpuSensor => 55,
            AwccIds.KnownGpuSensor => 48,
            _ => null,
        };
    }

    public SimulatedChannelOptions Options { get; }

    /// <summary>传感器温度提供者;返回 null 表示该次读取无效。</summary>
    public Func<int, int?> TemperatureProvider { get; set; }

    /// <summary>风扇转速提供者(默认按占空比线性换算)。</summary>
    public Func<int, int, int> RpmProvider { get; set; } = (_, speed) => 1000 + (speed * 40);

    /// <summary>累计调用次数。</summary>
    public int Invocations { get; private set; }

    /// <summary>调用记录,便于断言「有没有写硬件」「写了几次」。</summary>
    public IReadOnlyList<(AwccMethod Method, uint Arg)> Calls => _calls;

    public bool IsOpen => true;

    public ThermalMode? CurrentMode { get; private set; }

    public IReadOnlyDictionary<int, int> FanSpeedPercent => _fanSpeedPercent;

    public void SetFan(int fanId, params int[] sensorIds) => _fans[fanId] = sensorIds;

    public void ClearFans() => _fans.Clear();

    public bool TryInvoke(AwccMethod method, uint arg, out uint raw)
    {
        Invocations++;
        if (Options.RecordCalls)
        {
            _calls.Add((method, arg));
        }

        if (Options.TransportFailure)
        {
            raw = AwccResult.Invalid;
            return false;
        }

        raw = Dispatch(method, arg);
        return true;
    }

    private uint Dispatch(AwccMethod method, uint arg)
    {
        int selector = (int)(arg & 0xFF);
        int id = (int)((arg >> 8) & 0xFF);
        int id2 = (int)((arg >> 16) & 0xFF);

        switch (method)
        {
            case AwccMethod.ThermalInformation:
                return selector switch
                {
                    4 => ReadTemperature(id),
                    5 => ReadFanRpm(id),
                    6 => ReadFanRpmPercent(id),
                    _ => AwccResult.Invalid,
                };

            case AwccMethod.FanSensors:
                return selector switch
                {
                    1 => _fans.TryGetValue(id, out int[]? sensors) ? (uint)sensors.Length : AwccResult.Invalid,
                    2 => _fans.TryGetValue(id, out int[]? s2) && id2 < s2.Length ? (uint)s2[id2] : AwccResult.Invalid,
                    _ => AwccResult.Invalid,
                };

            case AwccMethod.ThermalControl:
                return selector switch
                {
                    1 => ApplyMode(id),
                    2 => ApplyFanSpeed(id, id2),
                    _ => 1u,
                };

            default:
                return AwccResult.Invalid;
        }
    }

    private uint ReadTemperature(int sensorId)
    {
        if (Options.TemperatureInvalid)
        {
            return AwccResult.Invalid;
        }

        int? value = TemperatureProvider(sensorId);
        return value is int v ? (uint)v : AwccResult.Invalid;
    }

    private uint ReadFanRpm(int fanId)
    {
        if (!_fans.ContainsKey(fanId))
        {
            return AwccResult.Invalid;
        }

        int speed = _fanSpeedPercent.TryGetValue(fanId, out int s) ? s : 0;
        if (Options.TemperatureFromSpeed is not null)
        {
            _ = Options.TemperatureFromSpeed(speed);
        }

        return (uint)RpmProvider(fanId, speed);
    }

    private uint ReadFanRpmPercent(int fanId) =>
        _fans.ContainsKey(fanId) && _fanSpeedPercent.TryGetValue(fanId, out int s) ? (uint)s : 0u;

    private uint ApplyMode(int modeValue)
    {
        CurrentMode = (ThermalMode)(byte)modeValue;
        return 0u;
    }

    private uint ApplyFanSpeed(int fanId, int speed)
    {
        if (!_fans.ContainsKey(fanId))
        {
            return 1u;
        }

        _fanSpeedPercent[fanId] = speed;
        return 0u;
    }

    public void Dispose()
    {
        // nothing to release
    }
}
