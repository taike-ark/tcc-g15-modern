using TccG15.Core.History;

namespace TccG15.Ui.ViewModels;

/// <summary>
/// 历史采样的「取窗口 + 降采样」公共逻辑:概览页迷你图和历史页大图都用它,
/// 保证两处对同一段时间的显示口径一致。降采样保留**温度峰值**(不丢尖峰)+ 转速平均。
/// </summary>
public static class HistorySampling
{
    public static IReadOnlyList<HistorySample> TakeWindow(
        IReadOnlyList<HistorySample> source,
        TimeSpan window,
        int maxPoints)
    {
        if (source.Count == 0 || window <= TimeSpan.Zero || maxPoints <= 0)
        {
            return Array.Empty<HistorySample>();
        }

        TimeSpan now = source[^1].At;
        TimeSpan from = now - window;
        var filtered = new List<HistorySample>(Math.Min(source.Count, maxPoints * 2));
        foreach (HistorySample sample in source)
        {
            if (sample.At >= from)
            {
                filtered.Add(sample);
            }
        }

        return filtered.Count <= maxPoints ? filtered : Downsample(filtered, maxPoints);
    }

    public static IReadOnlyList<HistorySample> Downsample(IReadOnlyList<HistorySample> samples, int maxPoints)
    {
        if (samples.Count <= maxPoints || maxPoints <= 0)
        {
            return samples;
        }

        int bucketSize = (int)Math.Ceiling(samples.Count / (double)maxPoints);
        var result = new List<HistorySample>(maxPoints + 1);
        for (int start = 0; start < samples.Count; start += bucketSize)
        {
            int end = Math.Min(samples.Count, start + bucketSize);
            int cpuRpmSum = 0, cpuRpmN = 0, gpuRpmSum = 0, gpuRpmN = 0;
            int? cpuPeak = null, gpuPeak = null;
            for (int i = start; i < end; i++)
            {
                HistorySample s = samples[i];
                if (s.CpuC is int c)
                {
                    cpuPeak = cpuPeak is null ? c : Math.Max(cpuPeak.Value, c);
                }

                if (s.GpuC is int g)
                {
                    gpuPeak = gpuPeak is null ? g : Math.Max(gpuPeak.Value, g);
                }

                if (s.CpuRpm is int cr)
                {
                    cpuRpmSum += cr;
                    cpuRpmN++;
                }

                if (s.GpuRpm is int gr)
                {
                    gpuRpmSum += gr;
                    gpuRpmN++;
                }
            }

            result.Add(new HistorySample(
                samples[start].At,
                cpuPeak,
                gpuPeak,
                cpuRpmN > 0 ? cpuRpmSum / cpuRpmN : null,
                gpuRpmN > 0 ? gpuRpmSum / gpuRpmN : null,
                samples[end - 1].Mode));
        }

        return result;
    }
}
