using TccG15.Core.Session;
using TccG15.Core.Time;

namespace TccG15.App.Sampling;

public readonly record struct SamplingLoopStats(
    long Ticks,
    long Errors,
    TimeSpan? LastTickAt,
    TimeSpan? LastGap)
{
    public bool IsHealthy(long maxErrors = 0) => Errors <= maxErrors;
}

/// <summary>
/// 采样线程:固定周期驱动 <see cref="ThermalSession.Tick"/>,并维护看门狗。
/// 设计要点:
/// 1. **永不退出**:tick 抛异常只计数,循环继续(调用方通过 <see cref="Stats"/> 决定是否提示);
/// 2. **只依赖 Core**,不碰 UI;UI 通过 <see cref="ThermalSession.Latest"/> 读快照;
/// 3. 停止是可等待的(<see cref="Stop"/> 会 join,超时 2 s),避免退出时留下半死线程。
/// </summary>
public sealed class SamplingLoop : IDisposable
{
    private readonly ThermalSession _session;
    private readonly TimeSpan _period;
    private readonly Action<ThermalSnapshot>? _onSnapshot;
    private readonly Action<Exception>? _onError;
    private readonly IClock _clock;
    private readonly ManualResetEventSlim _stopped = new(false);
    private readonly Thread _thread;

    private long _ticks;
    private long _errors;
    private volatile int _lastSessionErrors;
    private long _lastTickAtTicks = -1;
    private long _lastGapTicks = -1;
    private int _running;
    private int _stopRequested;
    private bool _disposed;

    public SamplingLoop(
        ThermalSession session,
        TimeSpan period,
        Action<ThermalSnapshot>? onSnapshot = null,
        Action<Exception>? onError = null,
        IClock? clock = null)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
        if (period <= TimeSpan.Zero)
        {
            throw new ArgumentOutOfRangeException(nameof(period), period, "period must be positive.");
        }

        _period = period;
        _onSnapshot = onSnapshot;
        _onError = onError;
        _clock = clock ?? new StopwatchClock();
        Watchdog = new Watchdog(_clock, period);

        _thread = new Thread(Run)
        {
            IsBackground = true,
            Name = "TccG15.SamplingLoop",
            Priority = ThreadPriority.AboveNormal,
        };
    }

    public Watchdog Watchdog { get; }

    public TimeSpan Period => _period;

    public bool IsRunning => Volatile.Read(ref _running) == 1;

    public SamplingLoopStats Stats => new(
        Interlocked.Read(ref _ticks),
        Interlocked.Read(ref _errors),
        ToNullableTimeSpan(Interlocked.Read(ref _lastTickAtTicks)),
        ToNullableTimeSpan(Interlocked.Read(ref _lastGapTicks)));

    /// <summary>启动采样线程。**单次使用**:停止后不能再启动(宿主只创建一个循环)。</summary>
    public void Start()
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (Volatile.Read(ref _stopRequested) == 1)
        {
            throw new InvalidOperationException("sampling loop was stopped and cannot be restarted.");
        }

        if (Interlocked.CompareExchange(ref _running, 1, 0) != 0)
        {
            return;
        }

        _thread.Start();
    }

    /// <summary>执行一次 tick(公开给测试与「立即刷新」使用)。</summary>
    public void TickOnce()
    {
        TimeSpan startedAt = _clock.Now;
        try
        {
            ThermalSnapshot snapshot = _session.Tick();
            Interlocked.Increment(ref _ticks);
            Interlocked.Exchange(ref _lastTickAtTicks, startedAt.Ticks);
            Interlocked.Exchange(ref _lastGapTicks, (_clock.Now - startedAt).Ticks);
            Watchdog.Beat();

            _onSnapshot?.Invoke(snapshot);

            // ThermalSession 为保活会吞掉异常;这里把它的连续失败同步到 Stats.Errors,
            // 让 _onError / 看门狗诊断链路不再形同虚设。
            int sessionErrors = _session.ConsecutiveErrors;
            if (sessionErrors > 0 && sessionErrors > _lastSessionErrors)
            {
                Interlocked.Increment(ref _errors);
                try
                {
                    _onError?.Invoke(_session.LastError ?? new InvalidOperationException("采样连续失败。"));
                }
                catch
                {
                    // 错误回调本身抛异常也不能把采样线程带走。
                }
            }

            _lastSessionErrors = sessionErrors;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            Interlocked.Increment(ref _errors);
            try
            {
                _onError?.Invoke(ex);
            }
            catch
            {
                // 错误回调本身抛异常也不能把采样线程带走。
            }
        }
    }

    private static TimeSpan? ToNullableTimeSpan(long ticks) => ticks < 0 ? null : TimeSpan.FromTicks(ticks);

    private void Run()
    {
        try
        {
            while (!_stopped.Wait(_period))
            {
                if (!IsRunning)
                {
                    break;
                }

                TickOnce();
            }
        }
        catch (ObjectDisposedException)
        {
            // Dispose 与卡住的线程竞争:安全退出,不再访问已释放的事件。
        }
        finally
        {
            Interlocked.Exchange(ref _running, 0);
        }
    }

    public void Stop()
    {
        Interlocked.Exchange(ref _stopRequested, 1);
        if (Interlocked.Exchange(ref _running, 0) == 0)
        {
            _stopped.Set();
            return;
        }

        _stopped.Set();
        _thread.Join(TimeSpan.FromSeconds(2));
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        Stop();
        _disposed = true;
        // Join 超时说明后台线程可能仍卡在 COM 调用里;此时释放事件会让 Wait() 抛
        // ObjectDisposedException。宁可让这个事件随进程退出,也不要把进程带走。
        if (!_thread.IsAlive)
        {
            _stopped.Dispose();
        }
    }
}
