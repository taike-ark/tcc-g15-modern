using System.Diagnostics;

namespace TccG15.Core.Time;

/// <summary>
/// 单调时钟。所有与「多久没读到」「连续多久超温」相关的逻辑都通过它取时间,
/// 这样测试可以用 <see cref="ManualClock"/> 精确推进,而线上用 <see cref="StopwatchClock"/>。
/// </summary>
public interface IClock
{
    TimeSpan Now { get; }
}

/// <summary>基于 <see cref="Stopwatch"/> 的单调时钟,不受系统时间调整影响。</summary>
public sealed class StopwatchClock : IClock
{
    private readonly Stopwatch _stopwatch = Stopwatch.StartNew();

    public TimeSpan Now => _stopwatch.Elapsed;
}

/// <summary>测试用时钟。</summary>
public sealed class ManualClock : IClock
{
    public ManualClock(TimeSpan start = default) => Now = start;

    public TimeSpan Now { get; set; }

    public void Advance(TimeSpan delta) => Now += delta;

    public void AdvanceSeconds(double seconds) => Now += TimeSpan.FromSeconds(seconds);
}
