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
    private readonly Dictionary<int, CurveEvaluator> _curves = new();
    private readonly object _sync = new();

    private ThermalSnapshot _latest = ThermalSnapshot.Empty;
    private long _sequence;
    private int _consecutiveErrors;
    private int _cpuSpeed;
    private int _gpuSpeed;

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

    public void SetCustomSpeeds(int cpuSpeed, int gpuSpeed)
    {
        _cpuSpeed = Math.Clamp(cpuSpeed, 0, 255);
        _gpuSpeed = Math.Clamp(gpuSpeed, 0, 255);
    }

    /// <summary>给某个风扇挂曲线(<c>null</c> 表示取消)。只在 Custom 模式下生效。</summary>
    public void SetCurve(int fanId, FanCurve? curve)
    {
        if (curve is null)
        {
            _curves.Remove(fanId);
            return;
        }

        _curves[fanId] = new CurveEvaluator(curve);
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
            // 优先驱动侧(NVML)的独显温度:部分机型 AWCC 的 GPU 传感器恒为 0。
            int? gpuTemp = _gpuTemperature?.ReadTemperature() ?? ReadFanTemperature(GpuFan);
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
                failSafe = _failSafe.Tick(new SensorSample(cpuTemp, gpuTemp), mode);
            }
            else
            {
                _failSafe.Reset();
                failSafe = new FailSafeDecision(FailSafeState.Idle, false, false, FailSafeReason.None, null);
            }
            if (failSafe.ShouldTrip && _modeController.TryApplyMode(ThermalMode.GMode))
            {
                mode = ThermalMode.GMode;
            }
            else if (failSafe.ShouldRestore && failSafe.ModeToRestore is ThermalMode restoreTo
                     && _modeController.TryApplyMode(restoreTo))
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
                failSafe.State,
                CpuFan is null ? null : cpuCommanded,
                GpuFan is null ? null : gpuCommanded,
                cpuPercent,
                gpuPercent);

            _history?.Add(new HistorySample(_clock.Now, cpuTemp, gpuTemp, cpuRpm, gpuRpm, mode));

            lock (_sync)
            {
                _latest = snapshot;
                _consecutiveErrors = 0;
            }

            return snapshot;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            lock (_sync)
            {
                _consecutiveErrors++;
            }

            return Latest;
        }
    }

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
        if (tempC is int temp && _curves.TryGetValue(fan.FanId, out CurveEvaluator? evaluator))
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
