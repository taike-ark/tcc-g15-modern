using TccG15.Core.Devices;
using TccG15.Core.Time;

namespace TccG15.Core.Session;

public enum FanWriteOutcome
{
    /// <summary>已写入硬件。</summary>
    Applied = 0,

    /// <summary>目标值与上次相同(或差在死区内),无需再写。</summary>
    Coalesced = 1,

    /// <summary>距上次写入太近,本次跳过(限流)。</summary>
    Throttled = 2,

    /// <summary>设备拒绝(风扇不存在/通道降级)。</summary>
    Failed = 3,
}

/// <summary>
/// 风扇占空比写入器:限流 + 去重 + 死区。
/// 目的只有一个——**不要为了 UI 的滑动事件去刷硬件**:
/// 硬件写是「贵」操作,而且频繁写占空比会让固件策略反复横跳。
/// </summary>
public sealed class FanSpeedWriter
{
    private readonly AwccDevice _device;
    private readonly IClock _clock;
    private readonly TimeSpan _minInterval;
    private readonly int _deadband;
    private readonly Dictionary<int, (TimeSpan At, int Speed)> _lastWrite = new();

    public FanSpeedWriter(AwccDevice device, IClock clock, TimeSpan minInterval, int deadband = 3)
    {
        _device = device ?? throw new ArgumentNullException(nameof(device));
        _clock = clock ?? throw new ArgumentNullException(nameof(clock));
        _minInterval = minInterval < TimeSpan.Zero ? TimeSpan.Zero : minInterval;
        _deadband = Math.Max(0, deadband);
    }

    public int AppliedCount { get; private set; }

    public int SkippedCount { get; private set; }

    public FanWriteOutcome Write(int fanId, int speed)
    {
        TimeSpan now = _clock.Now;

        if (_lastWrite.TryGetValue(fanId, out (TimeSpan At, int Speed) previous))
        {
            if (Math.Abs(previous.Speed - speed) < _deadband)
            {
                SkippedCount++;
                return FanWriteOutcome.Coalesced;
            }

            if ((now - previous.At) < _minInterval)
            {
                SkippedCount++;
                return FanWriteOutcome.Throttled;
            }
        }

        if (!_device.SetFanSpeed(fanId, speed))
        {
            return FanWriteOutcome.Failed;
        }

        _lastWrite[fanId] = (now, speed);
        AppliedCount++;
        return FanWriteOutcome.Applied;
    }

    public bool TryGetLast(int fanId, out int speed)
    {
        if (_lastWrite.TryGetValue(fanId, out (TimeSpan At, int Speed) entry))
        {
            speed = entry.Speed;
            return true;
        }

        speed = 0;
        return false;
    }

    public void Forget(int fanId) => _lastWrite.Remove(fanId);
}
