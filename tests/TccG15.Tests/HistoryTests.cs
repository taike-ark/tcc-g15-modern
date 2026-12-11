using TccG15.Core.History;
using TccG15.Core.Protocol;

namespace TccG15.Tests;

public sealed class HistoryTests
{
    private static HistorySample Sample(int seconds, int? cpu = 50, int? gpu = 45, ThermalMode mode = ThermalMode.Balanced) =>
        new(TimeSpan.FromSeconds(seconds), cpu, gpu, 1000, 900, mode);

    [Fact]
    public void AddsAndReportsLatest()
    {
        var buffer = new HistoryBuffer(10);
        buffer.Add(Sample(0));
        buffer.Add(Sample(1, 60, 50));

        Assert.Equal(2, buffer.Count);
        Assert.True(buffer.TryGetLatest(out HistorySample latest));
        Assert.Equal(60, latest.CpuC ?? 0);
    }

    [Fact]
    public void OverflowKeepsNewestInOrder()
    {
        var buffer = new HistoryBuffer(3);
        for (int i = 0; i < 5; i++)
        {
            buffer.Add(Sample(i, i, i));
        }

        Assert.Equal(3, buffer.Count);
        List<HistorySample> items = buffer.Enumerate().ToList();
        Assert.Equal(3, items.Count);
        Assert.Equal(2, items[0].CpuC ?? -1);
        Assert.Equal(4, items[^1].CpuC ?? -1);
    }

    [Fact]
    public void ClearResetsBuffer()
    {
        var buffer = new HistoryBuffer(4);
        buffer.Add(Sample(0));
        buffer.Clear();
        Assert.Equal(0, buffer.Count);
        Assert.False(buffer.TryGetLatest(out _));
    }

    [Fact]
    public void DownsampleAggregatesPerBucket()
    {
        var buffer = new HistoryBuffer(100);
        buffer.Add(Sample(0, 40, 40));
        buffer.Add(Sample(10, 60, 50));
        buffer.Add(Sample(59, 50, 45));
        buffer.Add(Sample(70, 80, 70));
        buffer.Add(Sample(75, 90, 75));

        IReadOnlyList<HistorySample> buckets = buffer.Downsample(TimeSpan.FromMinutes(1), TimeSpan.FromSeconds(75));
        Assert.Equal(2, buckets.Count);
        Assert.Equal(50, buckets[0].CpuC ?? -1);
        Assert.Equal(85, buckets[1].CpuC ?? -1);
    }

    [Fact]
    public void MissingValuesAreNotCountedAsZero()
    {
        var buffer = new HistoryBuffer(10);
        buffer.Add(Sample(0, null, 40));
        buffer.Add(Sample(30, null, 50));

        IReadOnlyList<HistorySample> buckets = buffer.Downsample(TimeSpan.FromMinutes(1), TimeSpan.FromSeconds(31));
        Assert.Equal(1, buckets.Count);
        Assert.Null(buckets[0].CpuC);
        Assert.Equal(45, buckets[0].GpuC ?? -1);
    }

    [Fact]
    public void InvalidCapacityIsRejected()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new HistoryBuffer(0));
    }

    [Fact]
    public void FullBufferAllocatesNothingPerAdd()
    {
        var buffer = new HistoryBuffer(64);
        for (int i = 0; i < 64; i++)
        {
            buffer.Add(Sample(i));
        }

        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 10_000; i++)
        {
            buffer.Add(Sample(i));
        }

        long delta = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.True(delta == 0, $"Add() must not allocate once full, allocated {delta} bytes");
    }

    [Fact]
    public void RecentReturnsLastSamplesInOrderAfterWrap()
    {
        var buffer = new HistoryBuffer(5);
        for (int i = 0; i < 8; i++)
        {
            buffer.Add(Sample(i, i, i));
        }

        HistorySample[] recent = buffer.Recent(3);
        Assert.Equal(3, recent.Length);
        Assert.Equal(5, recent[0].CpuC ?? -1);
        Assert.Equal(6, recent[1].CpuC ?? -1);
        Assert.Equal(7, recent[2].CpuC ?? -1);
    }

    [Fact]
    public void RecentToleratesSmallBuffer()
    {
        var buffer = new HistoryBuffer(10);
        buffer.Add(Sample(1, 1, 1));
        buffer.Add(Sample(2, 2, 2));

        HistorySample[] recent = buffer.Recent(50);
        Assert.Equal(2, recent.Length);
        Assert.Equal(2, recent[^1].CpuC ?? -1);

        Assert.Equal(0, buffer.Recent(0).Length);
        Assert.Equal(0, new HistoryBuffer(4).Recent(10).Length);
    }
}
