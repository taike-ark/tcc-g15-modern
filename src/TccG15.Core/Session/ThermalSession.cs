using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.History;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Time;

namespace TccG15.Core.Session;

/// <summary>
/// 采样会话:一个 tick 完成「读硬件 → 失效保护判定 → 必要时切模式 → 写风扇 → 记录历史 → 发布快照」。
/// **不依赖 UI、不创建线程**:由宿主(后台线程/定时器)驱动 <see cref="Tick"/>,
/// 因此可以用假时钟在测试里精确复现时序。
/// </summary>
public sealed class ThermalSession
{
    private readonly AwccDevice _device;
    private readonly IClock _clock;
    private readonly IModeController _modeController;
    private readonly FailSafeStateMachine _failSafe;
    private readonly IReadOnlyList<FanDescriptor> _fans;
    private readonly HistoryBuffer? _history;
    private readonly FanSpeedWriter _fanWriter;
    private readonly ThermalSessionOptions _options;
    private readonly IGpuTemperatureSource? _gpuTemperature;
    // copy-on-write:配置线程整体替换引用,采样线程只读旧快照,不需要锁。
    private volatile IReadOnlyDictionary<int, CurveEvaluator> _curves = new Dictionary<int, CurveEvaluator>();
    private readonly object _sync = new();

    private ThermalSnapshot _latest = ThermalSnapshot.Empty;
    private bool _restorePending;
    private ThermalMode _restoreTarget = ThermalMode.Balanced;
    private TimeSpan _nextRestoreAttempt;
    private Exception? _lastError;
    private long _sequence;
    private int _consecutiveErrors;
    private int _cpuSpeed;
    private int _gpuSpeed;
    private int? _lastGpuTemp;
    private int _gpuReadMisses;

    public ThermalSession(
        AwccDevice device,
        IClock clock,
        IModeController modeController,
        IReadOnlyList<FanDescriptor> fans,
        FailSafeStateMachine failSafe,
        ThermalSessionOptions? options = null,
        IGpuTemperatureSource? gpuTemperature = null)
    {
        _device = device ?? throw new ArgumentNullException(nameof(device));
        _clock = clock ?? throw new ArgumentNullException(nameof(clock));
        _modeController = modeController ?? throw new ArgumentNullException(nameof(modeController));
        _fans = fans ?? throw new ArgumentNullException(nameof(fans));
        _failSafe = failSafe ?? throw new ArgumentNullException(nameof(failSafe));
        _options = options ?? new ThermalSessionOptions();
        _gpuTemperature = gpuTemperature;

        _history = _options.HistoryEnabled ? new HistoryBuffer(_options.HistoryCapacity) : null;
        _fanWriter = new FanSpeedWriter(_device, _clock, _options.FanWriteMinInterval, _options.FanWriteDeadband);

        CpuFan = fans.FirstOrDefault(f => f.Role == FanRole.Cpu);
        GpuFan = fans.FirstOrDefault(f => f.Role == FanRole.Gpu);
    }

    public FanDescriptor? CpuFan { get; }

    public FanDescriptor? GpuFan { get; }

    public HistoryBuffer? History => _history;

    public FailSafeStateMachine FailSafe => _failSafe;

    public FanSpeedWriter FanWriter => _fanWriter;

    /// <summary>连续采样异常次数(宿主用于状态栏/诊断,而不是静默吞掉)。</summary>
    public int ConsecutiveErrors
    {
        get
        {
            lock (_sync)
            {
                return _consecutiveErrors;
            }
        }
    }

    /// <summary>最近一次采样异常(供采样循环转发到 Stats/日志),成功一拍即清空。</summary>
    public Exception? LastError
    {
        get
        {
            lock (_sync)
            {
                return _lastError;
            }
        }
    }

    /// <summary>通道不可用期间有待写回的目标模式。</summary>
    public bool RestorePending
    {
        get
        {
            lock (_sync)
            {
                return _restorePending;
            }
        }
    }

    /// <summary>最近一次快照。UI 线程读它,加锁成本可忽略(1 Hz 写入)。</summary>
    public ThermalSnapshot Latest
    {
        get
        {
            lock (_sync)
            {
                return _latest;
            }
        }
    }

    public void SetCustomSpeeds(int cpuSpeed, int gpuSpeed)
    {
        _cpuSpeed = Math.Clamp(cpuSpeed, 0, 255);
        _gpuSpeed = Math.Clamp(gpuSpeed, 0, 255);
    }

    /// <summary>给某个风扇挂曲线(<c>null</c> 表示取消)。只在 Custom 模式下生效。</summary>
    public void SetCurve(int fanId, FanCurve? curve)
    {
        var next = new Dictionary<int, CurveEvaluator>(_curves);
        if (curve is null)
        {
            next.Remove(fanId);
        }
        else
        {
            next[fanId] = new CurveEvaluator(curve);
        }

        _curves = next;
    }

    /// <summary>
    /// 执行一次采样。任何异常都被吞掉并计入 <see cref="ConsecutiveErrors"/>——
    /// 采样循环必须活下去,不能因为一次 COM 抖动让应用退出或让失效保护停摆。
    /// </summary>
    public ThermalSnapshot Tick()
    {
        try
        {
            int? cpuTemp = ReadFanTemperature(CpuFan);
            int? gpuTemp = ReadGpuTemperature();
            int? cpuRpm = CpuFan is null ? null : _device.ReadFanRpm(CpuFan.FanId);
            int? gpuRpm = GpuFan is null ? null : _device.ReadFanRpm(GpuFan.FanId);
            int? cpuPercent = CpuFan is null ? null : _device.ReadFanRpmPercent(CpuFan.FanId);
            int? gpuPercent = GpuFan is null ? null : _device.ReadFanRpmPercent(GpuFan.FanId);

            ThermalMode mode = _modeController.CurrentMode;

            // 通道不可用(未提权/驱动缺失)不是「过热」:既不该累计传感器失败,也不该触发失效保护。
            // 否则非管理员启动会每 8 秒误判一次「高温」,在日志里刷「切换模式失败」。
            FailSafeDecision failSafe;
            bool deviceUsable = _device.Health is ChannelHealth.Ok or ChannelHealth.Degraded;
            if (deviceUsable)
            {
                // 通道恢复:把「不可用期间 UI 仍显示的模式」写回硬件,消除界面与设备脱节。
                // 失败按 5 秒退避,避免每个 Tick 都打一次 COM 写。
                if (_restorePending && _clock.Now >= _nextRestoreAttempt)
                {
                    if (_modeController.TryApplyMode(_restoreTarget, userInitiated: false))
                    {
                        lock (_sync)
                        {
                            _restorePending = false;
                        }
                    }
                    else
                    {
                        _nextRestoreAttempt = _clock.Now + TimeSpan.FromSeconds(5);
                    }
                }

                failSafe = _failSafe.Tick(new SensorSample(cpuTemp, gpuTemp), mode);
            }
            else
            {
                lock (_sync)
                {
                    _restorePending = true;
                    _restoreTarget = _modeController.CurrentMode;
                    _nextRestoreAttempt = _clock.Now;
                }

                _failSafe.Reset();
                failSafe = new FailSafeDecision(FailSafeState.Idle, false, false, FailSafeReason.None, null);
            }
            if (failSafe.ShouldTrip)
            {
                if (_modeController.TryApplyMode(ThermalMode.GMode, userInitiated: false))
                {
                    mode = ThermalMode.GMode;
                }
                else
                {
                    // 写失败不能让状态机停在 Tripped:否则 UI 说已保护,实际没切;
                    // 回滚后重新计时,下一轮高温会再次尝试。
                    _failSafe.CancelTrip();
                }
            }
            else if (failSafe.ShouldRestore && failSafe.ModeToRestore is ThermalMode restoreTo
                     && _modeController.TryApplyMode(restoreTo, userInitiated: false))
            {
                mode = restoreTo;
            }

            int cpuCommanded = _cpuSpeed;
            int gpuCommanded = _gpuSpeed;

            if (mode == ThermalMode.Custom)
            {
                if (CpuFan is not null)
                {
                    cpuCommanded = CommandFan(CpuFan, cpuTemp, _cpuSpeed);
                }

                if (GpuFan is not null)
                {
                    gpuCommanded = CommandFan(GpuFan, gpuTemp, _gpuSpeed);
                }
            }

            var snapshot = new ThermalSnapshot(
                ++_sequence,
                _clock.Now,
                cpuTemp,
                gpuTemp,
                cpuRpm,
                gpuRpm,
                mode,
                _device.Health,
                _failSafe.State,
                CpuFan is null ? null : cpuCommanded,
                GpuFan is null ? null : gpuCommanded,
                cpuPercent,
                gpuPercent);

            _history?.Add(new HistorySample(_clock.Now, cpuTemp, gpuTemp, cpuRpm, gpuRpm, mode));

            lock (_sync)
            {
                _latest = snapshot;
                _consecutiveErrors = 0;
                _lastError = null;
            }

            return snapshot;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            lock (_sync)
            {
                _consecutiveErrors++;
                _lastError = ex;
            }

            return Latest;
        }
    }

    private const int GpuFallbackAfterMisses = 3;

    /// <summary>
    /// GPU 温度:NVML 优先,偶发读失败时先沿用上一次有效值(最多 3 拍);
    /// 超过后再回退 AWCC,但 AWCC 的 0℃ 在本机是「无数据」,不能当真实温度。
    /// </summary>
    private int? ReadGpuTemperature()
    {
        if (_gpuTemperature is null)
        {
            return SanitizeAwccGpu(ReadFanTemperature(GpuFan));
        }

        int? value = _gpuTemperature.ReadTemperature();
        if (value is int temp)
        {
            _lastGpuTemp = temp;
            _gpuReadMisses = 0;
            return temp;
        }

        _gpuReadMisses++;
        if (_gpuReadMisses < GpuFallbackAfterMisses)
        {
            return _lastGpuTemp;
        }

        return SanitizeAwccGpu(ReadFanTemperature(GpuFan));
    }

    private static int? SanitizeAwccGpu(int? value) =>
        value is int temp && temp > 0 ? temp : null;

    private int? ReadFanTemperature(FanDescriptor? fan)
    {
        if (fan?.PrimarySensorId is not int sensorId)
        {
            return null;
        }

        return _device.ReadTemperature(sensorId);
    }

    /// <summary>Custom 模式:有曲线用曲线,没曲线用固定占空比;写入走限流器。</summary>
    private int CommandFan(FanDescriptor fan, int? tempC, int fallbackSpeed)
    {
        int target = fallbackSpeed;
        IReadOnlyDictionary<int, CurveEvaluator> curves = _curves;
        if (tempC is int temp && curves.TryGetValue(fan.FanId, out CurveEvaluator? evaluator))
        {
            target = evaluator.Evaluate(temp);
        }

        FanWriteOutcome outcome = _fanWriter.Write(fan.FanId, target);
        return outcome switch
        {
            FanWriteOutcome.Applied => target,
            FanWriteOutcome.Coalesced or FanWriteOutcome.Throttled => _fanWriter.TryGetLast(fan.FanId, out int last) ? last : target,
            _ => fallbackSpeed,
        };
    }
}
