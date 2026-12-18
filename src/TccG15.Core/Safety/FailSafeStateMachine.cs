using TccG15.Core.Protocol;
using TccG15.Core.Time;

namespace TccG15.Core.Safety;

public enum FailSafeState
{
    /// <summary>一切正常。</summary>
    Idle = 0,

    /// <summary>温度已接近阈值(用于 UI 预警,不采取动作)。</summary>
    Warning = 1,

    /// <summary>已触发:应当处于 G 模式。</summary>
    Tripped = 2,
}

public enum FailSafeReason
{
    None = 0,

    /// <summary>温度超过阈值。</summary>
    Temperature = 1,

    /// <summary>传感器持续读取失败(旧版把这种情况也当高温处理)。</summary>
    SensorFailure = 2,
}

/// <summary>一次 Tick 的判定结果。全为值类型,采样路径上零分配。</summary>
public readonly record struct FailSafeDecision(
    FailSafeState State,
    bool ShouldTrip,
    bool ShouldRestore,
    FailSafeReason Reason,
    ThermalMode? ModeToRestore)
{
    public bool IsActionable => ShouldTrip || ShouldRestore;
}

/// <summary>失效保护配置。默认值与旧版一致(95/85 ℃、8 s、60 s)。</summary>
public sealed class FailSafeOptions
{
    public bool Enabled { get; init; } = true;

    public int CpuThresholdC { get; init; } = 95;

    public int GpuThresholdC { get; init; } = 85;

    /// <summary>高温需要持续多久才触发(旧版 8 s)。</summary>
    public TimeSpan TriggerDelay { get; init; } = TimeSpan.FromSeconds(8);

    /// <summary>温度恢复后多久复位(旧版 60 s)。</summary>
    public TimeSpan ResetDelay { get; init; } = TimeSpan.FromSeconds(60);

    /// <summary>距阈值多少度时进入 Warning 状态。</summary>
    public int WarningMarginC { get; init; } = 3;

    /// <summary>传感器连续失败多少次才计为「故障高温」。</summary>
    public int SensorFailureThreshold { get; init; } = 3;

    /// <summary>传感器持续失败是否也触发(旧版行为是「是」)。</summary>
    public bool TripOnSensorFailure { get; init; } = true;
}

/// <summary>
/// 失效保护状态机。**不依赖 UI、不依赖线程调度**:由采样线程每个 tick 调用一次,
/// 时间全部取自注入的 <see cref="IClock"/>,因此可以用假时钟做确定性测试。
/// </summary>
/// <remarks>
/// 与旧版的差异(见 docs/07 §2.6、§5):
/// 1. 单次读不到温度不再立即算高温,而是连续 <see cref="FailSafeOptions.SensorFailureThreshold"/> 次才算;
/// 2. 温度超限与传感器故障记为不同 <see cref="FailSafeReason"/>,便于 UI/日志区分;
/// 3. 触发与复位都通过返回值表达,不再直接改 UI 控件。
/// 线程模型:UI 线程会调用 Configure/SetEnabled/NotifyUserModeChanged/CancelTrip,
/// 采样线程调用 Tick,因此所有公开入口共用一把轻量锁;锁内不调用任何外部代码。
/// </remarks>
public sealed class FailSafeStateMachine
{
    private readonly object _sync = new();
    private readonly IClock _clock;
    private FailSafeOptions _options;

    private TimeSpan? _highSince;
    private TimeSpan _lastHighAt = TimeSpan.MinValue;
    private int _sensorFailureStreak;
    private bool _tripped;
    private ThermalMode? _modeWhenTripped;
    private FailSafeState _state = FailSafeState.Idle;

    public FailSafeStateMachine(IClock clock, FailSafeOptions? options = null)
    {
        _clock = clock ?? throw new ArgumentNullException(nameof(clock));
        _options = options ?? new FailSafeOptions();
    }

    public FailSafeState State
    {
        get
        {
            lock (_sync)
            {
                return _state;
            }
        }
    }

    public FailSafeOptions Options
    {
        get
        {
            lock (_sync)
            {
                return _options;
            }
        }
    }

    public ThermalMode? ModeWhenTripped
    {
        get
        {
            lock (_sync)
            {
                return _modeWhenTripped;
            }
        }
    }

    /// <summary>剩余多久触发(已触发或未在高温中时为 null),供 UI 显示倒计时。</summary>
    public TimeSpan? TimeUntilTrip
    {
        get
        {
            lock (_sync)
            {
                if (_tripped || _highSince is null)
                {
                    return null;
                }

                TimeSpan elapsed = _clock.Now - _highSince.Value;
                TimeSpan remaining = _options.TriggerDelay - elapsed;
                return remaining > TimeSpan.Zero ? remaining : TimeSpan.Zero;
            }
        }
    }

    public void Configure(FailSafeOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        lock (_sync)
        {
            _options = options;
            // 已经触发时不能丢掉「恢复原模式」的承诺:只重置计时输入,
            // 保留 _tripped/_modeWhenTripped,让 Tick 在温度回落后仍能恢复。
            if (_tripped)
            {
                _highSince = null;
                _sensorFailureStreak = 0;
            }
            else
            {
                ResetLocked();
            }
        }
    }

    /// <summary>
    /// 开关失效保护(旧版勾选框)。关闭时清空计时;若正处于 Tripped,
    /// 保留触发状态与原模式,直到 Tick 完成恢复,不能静默丢掉待恢复模式。
    /// </summary>
    public void SetEnabled(bool enabled)
    {
        lock (_sync)
        {
            _options = new FailSafeOptions
            {
                Enabled = enabled,
                CpuThresholdC = _options.CpuThresholdC,
                GpuThresholdC = _options.GpuThresholdC,
                TriggerDelay = _options.TriggerDelay,
                ResetDelay = _options.ResetDelay,
                WarningMarginC = _options.WarningMarginC,
                SensorFailureThreshold = _options.SensorFailureThreshold,
                TripOnSensorFailure = _options.TripOnSensorFailure,
            };
            if (_tripped)
            {
                _highSince = null;
                _sensorFailureStreak = 0;
            }
            else
            {
                ResetLocked();
            }
        }
    }

    /// <summary>用户手动切了模式:取消「复位时恢复原模式」的承诺,避免和用户操作打架。</summary>
    public void NotifyUserModeChanged(ThermalMode mode)
    {
        _ = mode;
        lock (_sync)
        {
            if (_tripped)
            {
                _modeWhenTripped = null;
            }
        }
    }

    public void Reset()
    {
        lock (_sync)
        {
            ResetLocked();
        }
    }

    /// <summary>
    /// 写入 G 模式失败时回滚触发状态:否则 UI 显示「已保护」但实际模式没切。
    /// 回滚后重新计时,高温仍在时下一轮会再次尝试写入。
    /// </summary>
    public void CancelTrip()
    {
        lock (_sync)
        {
            if (!_tripped)
            {
                return;
            }

            _tripped = false;
            _modeWhenTripped = null;
            _sensorFailureStreak = 0;
            _highSince = _options.Enabled ? _clock.Now : null;
            _lastHighAt = _clock.Now;
            _state = FailSafeState.Idle;
        }
    }

    private void ResetLocked()
    {
        _highSince = null;
        _lastHighAt = TimeSpan.MinValue;
        _sensorFailureStreak = 0;
        _tripped = false;
        _modeWhenTripped = null;
        _state = FailSafeState.Idle;
    }

    /// <summary>
    /// 每个采样周期调用一次。<paramref name="currentMode"/> 用于记录触发前的模式。
    /// </summary>
    public FailSafeDecision Tick(SensorSample sample, ThermalMode currentMode)
    {
        lock (_sync)
        {
            return TickLocked(sample, currentMode);
        }
    }

    private FailSafeDecision TickLocked(SensorSample sample, ThermalMode currentMode)
    {
        TimeSpan now = _clock.Now;

        if (sample.HasAnyFailure)
        {
            _sensorFailureStreak++;
        }
        else
        {
            _sensorFailureStreak = 0;
        }

        bool cpuHigh = sample.CpuC is int cpu && cpu >= _options.CpuThresholdC;
        bool gpuHigh = sample.GpuC is int gpu && gpu >= _options.GpuThresholdC;
        bool sensorFailureHigh = _options.TripOnSensorFailure && _sensorFailureStreak >= _options.SensorFailureThreshold;
        bool high = cpuHigh || gpuHigh || sensorFailureHigh;

        if (high)
        {
            _lastHighAt = now;
            _highSince ??= now;
        }
        else
        {
            _highSince = null;
        }

        bool shouldTrip = false;
        if (_options.Enabled && !_tripped && high && _highSince is TimeSpan since && (now - since) > _options.TriggerDelay)
        {
            _tripped = true;
            // 旧版在已经处于 G 模式时不记录「原模式」(没有可恢复的目标)。
            _modeWhenTripped = currentMode == ThermalMode.GMode ? null : currentMode;
            shouldTrip = true;
        }

        bool shouldRestore = false;
        ThermalMode? restoreTo = shouldTrip ? _modeWhenTripped : null;
        if (_tripped && _lastHighAt != TimeSpan.MinValue && (now - _lastHighAt) > _options.ResetDelay)
        {
            _tripped = false;
            shouldRestore = true;
            restoreTo = _modeWhenTripped;
            _modeWhenTripped = null;
        }

        _state = _tripped
            ? FailSafeState.Tripped
            : IsWarning(sample)
                ? FailSafeState.Warning
                : FailSafeState.Idle;

        FailSafeReason reason = shouldTrip
            ? sensorFailureHigh && !cpuHigh && !gpuHigh ? FailSafeReason.SensorFailure : FailSafeReason.Temperature
            : FailSafeReason.None;

        return new FailSafeDecision(_state, shouldTrip, shouldRestore, reason, restoreTo);
    }

    private bool IsWarning(SensorSample sample)
    {
        if (_tripped)
        {
            return false;
        }

        int cpuWarnAt = _options.CpuThresholdC - _options.WarningMarginC;
        int gpuWarnAt = _options.GpuThresholdC - _options.WarningMarginC;

        if (sample.CpuC is int cpu && cpu >= cpuWarnAt)
        {
            return true;
        }

        return sample.GpuC is int gpu && gpu >= gpuWarnAt;
    }
}
