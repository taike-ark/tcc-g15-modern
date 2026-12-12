using TccG15.Core.Time;

namespace TccG15.App.Sampling;

/// <summary>
/// 看门狗:记录「最近一次心跳」,用于判断采样线程是否卡死。
/// COM 调用没有原生超时,一旦个别调用挂住,时钟停摆就是唯一可靠的信号。
/// </summary>
public sealed class Watchdog
{
    private readonly IClock _clock;
    private readonly TimeSpan _period;
    private readonly int _stallFactor;
    private TimeSpan? _lastBeat;

    public Watchdog(IClock clock, TimeSpan period, int stallFactor = 3)
    {
        if (period <= TimeSpan.Zero)
        {
            throw new ArgumentOutOfRangeException(nameof(period), period, "period must be positive.");
        }

        _clock = clock ?? throw new ArgumentNullException(nameof(clock));
        _period = period;
        _stallFactor = Math.Max(2, stallFactor);
    }

    public TimeSpan StallThreshold => _period * _stallFactor;

    public TimeSpan? SinceLastBeat => _lastBeat is null ? null : _clock.Now - _lastBeat.Value;

    public bool HasBeat => _lastBeat is not null;

    public bool IsStalled
    {
        get
        {
            if (_lastBeat is null)
            {
                return true;
            }

            return (_clock.Now - _lastBeat.Value) > StallThreshold;
        }
    }

    public void Beat() => _lastBeat = _clock.Now;

    public void Reset() => _lastBeat = null;
}
