using System.Collections.Generic;
using System.Linq;

namespace TccG15.Core.Devices;

/// <summary>持久化的风扇拓扑条目:fanId + 关联传感器(按发现顺序)。</summary>
public sealed record FanTopologyEntry(int FanId, IReadOnlyList<int> SensorIds);

/// <summary>
/// 风扇拓扑缓存:冷启动时先校验缓存(每个风扇 1 次 count + N 次 sensor),
/// 命中则跳过 51 个 fanId 的全量扫描;失配再回退全量扫描。
/// </summary>
public static class FanTopologyCache
{
    public static IReadOnlyList<FanTopologyEntry> Capture(IReadOnlyList<FanDescriptor> fans)
    {
        ArgumentNullException.ThrowIfNull(fans);
        var entries = new List<FanTopologyEntry>(fans.Count);
        foreach (FanDescriptor fan in fans)
        {
            entries.Add(new FanTopologyEntry(fan.FanId, fan.SensorIds.ToArray()));
        }

        return entries;
    }

    public static IReadOnlyList<FanDescriptor> Restore(
        IReadOnlyList<FanTopologyEntry> entries,
        FanRoleHints? hints = null)
    {
        ArgumentNullException.ThrowIfNull(entries);
        var fans = new List<FanDescriptor>(entries.Count);
        foreach (FanTopologyEntry entry in entries)
        {
            if (entry.FanId <= 0)
            {
                continue;
            }

            var sensors = new List<int>();
            foreach (int sensor in entry.SensorIds)
            {
                if (sensor > 0)
                {
                    sensors.Add(sensor);
                }
            }

            fans.Add(new FanDescriptor(fans.Count, entry.FanId, sensors, FanRole.Unknown, FanRoleSource.None));
        }

        return FanRoleResolver.Resolve(fans, hints);
    }

    /// <summary>
    /// 用少量只读调用验证缓存是否仍然成立。任何一次读不到都视为不匹配。
    /// </summary>
    public static bool Matches(AwccDevice device, IReadOnlyList<FanTopologyEntry> entries)
    {
        ArgumentNullException.ThrowIfNull(device);
        ArgumentNullException.ThrowIfNull(entries);
        if (entries.Count == 0 || entries.Count > 8)
        {
            return false;
        }

        foreach (FanTopologyEntry entry in entries)
        {
            int? count = device.ReadFanSensorCount(entry.FanId);
            if (count is null or <= 0)
            {
                return false;
            }

            int sensorCount = Math.Min(count.Value, FanDiscovery.MaxSensorsPerFan);
            var actual = new List<int>(sensorCount);
            for (int i = 0; i < sensorCount; i++)
            {
                int? sensor = device.ReadFanSensorAt(entry.FanId, i);
                if (sensor is int id && id > 0)
                {
                    actual.Add(id);
                }
            }

            if (!actual.SequenceEqual(entry.SensorIds.Where(id => id > 0)))
            {
                return false;
            }
        }

        return true;
    }
}
