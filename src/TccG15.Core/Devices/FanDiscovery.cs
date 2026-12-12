using TccG15.Core.Protocol;

namespace TccG15.Core.Devices;

/// <summary>
/// 启动时扫描 <c>fanId = 49..99</c>,找出真实存在的风扇及其关联传感器,
/// 算法与上游 <c>AWCCWmiWrapper.GetFanIdsAndRelatedSensorsIds</c> 一致:
/// 先读关联传感器数量,数量 &gt; 0 才算风扇,再逐个读传感器 ID。
/// </summary>
public static class FanDiscovery
{
    /// <summary>单个风扇最多读多少个关联传感器(防御驱动返回垃圾 count 导致死循环)。</summary>
    public const int MaxSensorsPerFan = 16;

    public static IReadOnlyList<FanDescriptor> Discover(AwccDevice device, FanRoleHints? hints = null)
    {
        ArgumentNullException.ThrowIfNull(device);

        var fans = new List<FanDescriptor>(4);
        for (int fanId = AwccIds.FanFirst; fanId <= AwccIds.FanLast; fanId++)
        {
            int? count = device.ReadFanSensorCount(fanId);
            if (count is null or <= 0)
            {
                continue;
            }

            int sensorCount = Math.Min(count.Value, MaxSensorsPerFan);
            var sensors = new List<int>(sensorCount);
            for (int i = 0; i < sensorCount; i++)
            {
                int? sensor = device.ReadFanSensorAt(fanId, i);
                if (sensor is int id && id > 0)
                {
                    sensors.Add(id);
                }
            }

            fans.Add(new FanDescriptor(fans.Count, fanId, sensors, FanRole.Unknown, FanRoleSource.None));
        }

        return FanRoleResolver.Resolve(fans, hints);
    }
}
