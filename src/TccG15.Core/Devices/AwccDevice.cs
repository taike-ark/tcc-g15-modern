using TccG15.Core.Protocol;
using TccG15.Core.Time;

namespace TccG15.Core.Devices;

/// <summary>驱动/通道的调参项。默认值按「宁可降级也不刷硬件」的原则设定。</summary>
public sealed class AwccDeviceOptions
{
    /// <summary>连续传输失败多少次后进入 <see cref="ChannelHealth.Degraded"/>。</summary>
    public int DegradeAfterFailures { get; init; } = 2;

    /// <summary>连续传输失败多少次后停止调用(<see cref="ChannelHealth.Unavailable"/>)。</summary>
    public int UnavailableAfterFailures { get; init; } = 10;

    /// <summary>
    /// 进入 Unavailable 后,每隔多久允许一次「恢复探测」。默认 30 s。
    /// 探测只做只读调用,不写硬件。
    /// </summary>
    public TimeSpan RecoveryProbeInterval { get; init; } = TimeSpan.FromSeconds(30);
}

/// <summary>调用统计,供诊断页展示。</summary>
public readonly record struct AwccDeviceStats(long Reads, long Writes, long Failures, ChannelHealth Health, bool? UsttBalancedWorks);

/// <summary>
/// 硬件语义层:负责把业务动作翻译成 <see cref="AwccArg"/>、解释返回值、跟踪通道健康度。
/// 所有调用串行化(COM 对象不是线程安全的),并且**传输失败绝不抛异常**,只降级。
/// </summary>
public sealed class AwccDevice
{
    private readonly IAwccChannel _channel;
    private readonly IClock _clock;
    private readonly AwccDeviceOptions _options;
    private readonly object _gate = new();

    private int _consecutiveFailures;
    private long _reads;
    private long _writes;
    private long _failures;
    private TimeSpan _lastProbeAt = TimeSpan.MinValue;
    private bool? _usttBalancedWorks;
    private readonly HashSet<int> _unsupportedPercentFans = new();
    private ChannelHealth _health = ChannelHealth.Unknown;
    private string? _lastError;

    public AwccDevice(IAwccChannel channel, IClock clock, AwccDeviceOptions? options = null)
    {
        _channel = channel ?? throw new ArgumentNullException(nameof(channel));
        _clock = clock ?? throw new ArgumentNullException(nameof(clock));
        _options = options ?? new AwccDeviceOptions();
    }

    public ChannelHealth Health
    {
        get
        {
            lock (_gate)
            {
                return _health;
            }
        }
    }

    public string? LastError
    {
        get
        {
            lock (_gate)
            {
                return _lastError;
            }
        }
    }

    /// <summary>USTT 平衡补丁是否可用(no 表示用 151,未探测为 null)。</summary>
    public bool? UsttBalancedWorks
    {
        get
        {
            lock (_gate)
            {
                return _usttBalancedWorks;
            }
        }
    }

    public AwccDeviceStats SnapshotStats()
    {
        lock (_gate)
        {
            return new AwccDeviceStats(_reads, _writes, _failures, _health, _usttBalancedWorks);
        }
    }

    /// <summary>
    /// 读传感器温度(℃)。越界 ID、无效返回值、以及**超出生理范围**的值返回 <c>null</c>。
    /// 真机(G15 5510)实测:独显断电时返回 <c>0</c>(有效);而 <c>0xFFFFFFFE(-2)</c> 是「不支持」标记,
    /// 不能当成 -2 ℃ 显示。
    /// </summary>
    public int? ReadTemperature(int sensorId)
    {
        if (!AwccIds.IsValidSensor(sensorId))
        {
            return null;
        }

        int? value = ReadValue(AwccMethod.ThermalInformation, AwccArg.SensorTemperature(sensorId));
        return value is int temp && temp is >= MinPlausibleTempC and <= MaxPlausibleTempC ? temp : null;
    }

    private const int MinPlausibleTempC = -40;
    private const int MaxPlausibleTempC = 150;

    /// <summary>读风扇转速(RPM)。</summary>
    public int? ReadFanRpm(int fanId)
    {
        if (!AwccIds.IsValidFan(fanId))
        {
            return null;
        }

        return ReadValue(AwccMethod.ThermalInformation, AwccArg.FanRpm(fanId));
    }

    /// <summary>
    /// 读风扇转速百分比(上游实现了但未使用;新 UI 可展示)。
    /// 真机实测 selector 6 在 5510 上返回 <c>-2</c>(不支持)→ 当 <c>null</c>,UI 显示 <c>--</c>。
    /// </summary>
    public int? ReadFanRpmPercent(int fanId)
    {
        if (!AwccIds.IsValidFan(fanId))
        {
            return null;
        }

        // selector 6 在本机恒为不支持(-2)。记住这个结论,后续不再每 tick 白调两次 WMI。
        lock (_gate)
        {
            if (_unsupportedPercentFans.Contains(fanId))
            {
                return null;
            }
        }

        int? value = ReadValue(AwccMethod.ThermalInformation, AwccArg.FanRpmPercent(fanId));
        if (value is int percent and >= 0)
        {
            return percent;
        }

        lock (_gate)
        {
            if (_health == ChannelHealth.Ok)
            {
                _unsupportedPercentFans.Add(fanId);
            }
        }

        return null;
    }

    /// <summary>读风扇关联传感器数量。</summary>
    public int? ReadFanSensorCount(int fanId)
    {
        if (!AwccIds.IsValidFan(fanId))
        {
            return null;
        }

        return ReadValue(AwccMethod.FanSensors, AwccArg.FanSensorCount(fanId));
    }

    /// <summary>读风扇第 i 个关联传感器 ID。</summary>
    public int? ReadFanSensorAt(int fanId, int sensorIndex)
    {
        if (!AwccIds.IsValidFan(fanId) || sensorIndex is < 0 or > 0xFF)
        {
            return null;
        }

        return ReadValue(AwccMethod.FanSensors, AwccArg.FanSensorAt(fanId, sensorIndex));
    }

    /// <summary>
    /// 设置热模式。Balanced 首次调用会先探测 USTT(160)是否可用:
    /// 可用则**直接以 160 生效**(不再像上游那样再写一次),不可用则回退 151。
    /// </summary>
    public bool SetMode(ThermalMode mode)
    {
        lock (_gate)
        {
            if (mode == ThermalMode.Balanced)
            {
                if (_usttBalancedWorks is null)
                {
                    if (WriteLocked(AwccMethod.ThermalControl, AwccArg.ThermalModeArg(ThermalMode.UsttBalanced)))
                    {
                        _usttBalancedWorks = true;
                        return true;
                    }

                    _usttBalancedWorks = false;
                }
                else if (_usttBalancedWorks == true)
                {
                    return WriteLocked(AwccMethod.ThermalControl, AwccArg.ThermalModeArg(ThermalMode.UsttBalanced));
                }
            }

            return WriteLocked(AwccMethod.ThermalControl, AwccArg.ThermalModeArg(mode));
        }
    }

    /// <summary>设置风扇占空比(0..255,越界截断)。</summary>
    public bool SetFanSpeed(int fanId, int speed)
    {
        if (!AwccIds.IsValidFan(fanId))
        {
            return false;
        }

        uint arg = AwccArg.FanSpeed(fanId, speed);
        lock (_gate)
        {
            return WriteLocked(AwccMethod.ThermalControl, arg);
        }
    }

    /// <summary>恢复探测:只读一次传感器 1 的温度,用来判断通道是否恢复。</summary>
    public bool TryRecover()
    {
        lock (_gate)
        {
            if (_health != ChannelHealth.Unavailable)
            {
                return true;
            }

            return ReadLocked(AwccMethod.ThermalInformation, AwccArg.SensorTemperature(AwccIds.KnownCpuSensor)) is not null;
        }
    }

    private int? ReadValue(AwccMethod method, uint arg)
    {
        lock (_gate)
        {
            return ReadLocked(method, arg);
        }
    }

    private int? ReadLocked(AwccMethod method, uint arg)
    {
        if (!CanCallLocked(probe: true))
        {
            return null;
        }

        bool ok = _channel.TryInvoke(method, arg, out uint raw);
        RegisterCallLocked(ok, isWrite: false);
        if (!ok || AwccResult.IsUnsupported(raw))
        {
            return null;
        }

        return AwccResult.TryGetValue(raw, out int value) ? value : null;
    }

    private bool WriteLocked(AwccMethod method, uint arg)
    {
        if (!CanCallLocked(probe: false))
        {
            return false;
        }

        bool ok = _channel.TryInvoke(method, arg, out uint raw);
        RegisterCallLocked(ok, isWrite: true);
        return ok && AwccResult.IsSuccess(raw);
    }

    /// <summary>
    /// Unavailable 状态下默认不再调用,避免 COM 层反复超时拖死采样线程;
    /// 只有到了恢复探测间隔才放行一次。
    /// </summary>
    private bool CanCallLocked(bool probe)
    {
        if (_health != ChannelHealth.Unavailable)
        {
            return true;
        }

        TimeSpan now = _clock.Now;
        if ((now - _lastProbeAt) < _options.RecoveryProbeInterval)
        {
            return false;
        }

        _lastProbeAt = now;
        return probe;
    }

    private void RegisterCallLocked(bool ok, bool isWrite)
    {
        if (isWrite)
        {
            _writes++;
        }
        else
        {
            _reads++;
        }

        if (ok)
        {
            _consecutiveFailures = 0;
            _health = ChannelHealth.Ok;
            return;
        }

        _failures++;
        _consecutiveFailures++;

        if (_consecutiveFailures >= _options.UnavailableAfterFailures)
        {
            _health = ChannelHealth.Unavailable;
            _lastProbeAt = _clock.Now;
        }
        else if (_consecutiveFailures >= _options.DegradeAfterFailures)
        {
            _health = ChannelHealth.Degraded;
        }

        _lastError = $"transport failure x{_consecutiveFailures}";
    }

    public void Dispose() => _channel.Dispose();
}
