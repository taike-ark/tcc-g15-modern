using TccG15.Core.Protocol;

namespace TccG15.Core.History;

/// <summary>一个历史采样点。全部为可空值:读不到就是 <c>null</c>,不伪造 0。</summary>
public readonly record struct HistorySample(
    TimeSpan At,
    int? CpuC,
    int? GpuC,
    int? CpuRpm,
    int? GpuRpm,
    ThermalMode Mode);

/// <summary>
/// 固定容量环形缓冲。1 Hz 采样、2 小时容量 = 7200 点 × 32 字节 ≈ 230 KB,
/// 写入零分配(<see cref="Add"/> 只移动下标)。
/// </summary>
public sealed class HistoryBuffer
{
    public const int DefaultCapacity = 7200;

    private readonly object _sync = new();
    private readonly HistorySample[] _items;
    private int _head;
    private int _count;

    public HistoryBuffer(int capacity = DefaultCapacity)
    {
        if (capacity <= 0)
        {
            throw new ArgumentOutOfRangeException(nameof(capacity), capacity, "capacity must be positive.");
        }

        _items = new HistorySample[capacity];
    }

    public int Capacity => _items.Length;

    public int Count
    {
        get
        {
            lock (_sync)
            {
                return _count;
            }
        }
    }

    public void Clear()
    {
        lock (_sync)
        {
            _head = 0;
            _count = 0;
        }
    }

    public void Add(in HistorySample sample)
    {
        lock (_sync)
        {
            _items[_head] = sample;
            _head = (_head + 1) % _items.Length;
            if (_count < _items.Length)
            {
                _count++;
            }
        }
    }

    /// <summary>按时间升序枚举(最旧 → 最新)。</summary>
    public IEnumerable<HistorySample> Enumerate()
    {
        lock (_sync)
        {
            return RecentLocked(_count);
        }
    }

    public bool TryGetLatest(out HistorySample sample)
    {
        lock (_sync)
        {
            if (_count == 0)
            {
                sample = default;
                return false;
            }

            int index = (_head - 1 + _items.Length) % _items.Length;
            sample = _items[index];
            return true;
        }
    }

    /// <summary>
    /// 取最近 <paramref name="max"/> 个点(时间升序)。内部加锁,采样线程与 UI 线程可并发调用。
    /// </summary>
    public HistorySample[] Recent(int max)
    {
        lock (_sync)
        {
            return RecentLocked(max);
        }
    }

    private HistorySample[] RecentLocked(int max)
    {
        if (max <= 0 || _count == 0)
        {
            return Array.Empty<HistorySample>();
        }

        int take = Math.Min(max, _count);
        var result = new HistorySample[take];
        int first = (_head - take + (_items.Length * 2)) % _items.Length;
        for (int i = 0; i < take; i++)
        {
            result[i] = _items[(first + i) % _items.Length];
        }

        return result;
    }

    /// <summary>
    /// 按时间桶降采样(取每桶平均,缺值跳过)。用于 24 小时视图把 7200 点压到 ≤ 1440 点。
    /// </summary>
    public IReadOnlyList<HistorySample> Downsample(TimeSpan bucket, TimeSpan now)
    {
        if (bucket <= TimeSpan.Zero || Count == 0)
        {
            return Array.Empty<HistorySample>();
        }

        var result = new List<HistorySample>();
        TimeSpan bucketStart = TimeSpan.MinValue;
        int cpuSum = 0, cpuN = 0, gpuSum = 0, gpuN = 0, cpuRpmSum = 0, cpuRpmN = 0, gpuRpmSum = 0, gpuRpmN = 0;
        ThermalMode mode = ThermalMode.Balanced;
        TimeSpan bucketTime = default;
        _ = now;

        HistorySample[] snapshot = Recent(int.MaxValue);
        foreach (HistorySample s in snapshot)
        {
            TimeSpan slot = TimeSpan.FromTicks(s.At.Ticks - (s.At.Ticks % bucket.Ticks));
            if (bucketStart == TimeSpan.MinValue || slot != bucketStart)
            {
                if (cpuN > 0 || gpuN > 0 || cpuRpmN > 0 || gpuRpmN > 0 || result.Count > 0)
                {
                    result.Add(new HistorySample(
                        bucketTime,
                        cpuN > 0 ? cpuSum / cpuN : null,
                        gpuN > 0 ? gpuSum / gpuN : null,
                        cpuRpmN > 0 ? cpuRpmSum / cpuRpmN : null,
                        gpuRpmN > 0 ? gpuRpmSum / gpuRpmN : null,
                        mode));
                }

                bucketStart = slot;
                bucketTime = s.At;
                cpuSum = cpuN = gpuSum = gpuN = 0;
                cpuRpmSum = cpuRpmN = gpuRpmSum = gpuRpmN = 0;
            }

            mode = s.Mode;
            if (s.CpuC is int c) { cpuSum += c; cpuN++; }
            if (s.GpuC is int g) { gpuSum += g; gpuN++; }
            if (s.CpuRpm is int cr) { cpuRpmSum += cr; cpuRpmN++; }
            if (s.GpuRpm is int gr) { gpuRpmSum += gr; gpuRpmN++; }
        }

        if (cpuN > 0 || gpuN > 0)
        {
            result.Add(new HistorySample(
                bucketTime,
                cpuN > 0 ? cpuSum / cpuN : null,
                gpuN > 0 ? gpuSum / gpuN : null,
                cpuRpmN > 0 ? cpuRpmSum / cpuRpmN : null,
                gpuRpmN > 0 ? gpuRpmSum / gpuRpmN : null,
                mode));
        }

        return result;
    }
}
