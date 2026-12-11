using System.Diagnostics.CodeAnalysis;

namespace TccG15.Core.Protocol;

/// <summary>
/// <c>arg</c> 参数编码器。所有规则逐条对应上游 <c>Backend/AWCCWmiWrapper.py</c>,
/// 任何一位的改动都必须先过 <c>tests/TccG15.Tests/ProtocolTests.cs</c>。
/// </summary>
/// <remarks>
/// 编码形状:
/// <code>
/// 31        24 23        16 15         8 7          0
/// +-----------+-----------+-----------+-----------+
/// |   arg2    |   arg1    |    id     |  selector |
/// +-----------+-----------+-----------+-----------+
/// </code>
/// </remarks>
public static class AwccArg
{
    /// <summary>读传感器温度:<c>(sensorId &amp; 0xFF) &lt;&lt; 8 | 0x04</c>。</summary>
    public static uint SensorTemperature(int sensorId) => Select(RequireSensor(sensorId), 0x04);

    /// <summary>读风扇转速:<c>(fanId &amp; 0xFF) &lt;&lt; 8 | 0x05</c>。</summary>
    public static uint FanRpm(int fanId) => Select(RequireFan(fanId), 0x05);

    /// <summary>读风扇转速百分比:<c>(fanId &amp; 0xFF) &lt;&lt; 8 | 0x06</c>。</summary>
    public static uint FanRpmPercent(int fanId) => Select(RequireFan(fanId), 0x06);

    /// <summary>读风扇关联传感器数量:<c>(fanId &amp; 0xFF) &lt;&lt; 8 | 0x01</c>。</summary>
    public static uint FanSensorCount(int fanId) => Select(RequireFan(fanId), 0x01);

    /// <summary>读风扇第 i 个关联传感器:<c>(i &amp; 0xFF) &lt;&lt; 16 | (fanId &amp; 0xFF) &lt;&lt; 8 | 0x02</c>。</summary>
    public static uint FanSensorAt(int fanId, int sensorIndex)
    {
        if (sensorIndex is < 0 or > 0xFF)
        {
            throw new ArgumentOutOfRangeException(nameof(sensorIndex), sensorIndex, "sensor index must fit in 8 bits (0..255).");
        }

        return ((uint)sensorIndex & 0xFF) << 16 | Select(RequireFan(fanId), 0x02);
    }

    /// <summary>设置热模式:<c>(mode &amp; 0xFF) &lt;&lt; 8 | 0x01</c>。</summary>
    public static uint ThermalModeArg(ThermalMode mode) => Select((uint)mode & 0xFF, 0x01);

    /// <summary>
    /// 设置风扇占空比:<c>(speed &amp; 0xFF) &lt;&lt; 16 | (fanId &amp; 0xFF) &lt;&lt; 8 | 0x02</c>。
    /// 与上游一致:大于 255 的值被截断到 255(不抛异常,固件侧只有 8 位)。
    /// </summary>
    public static uint FanSpeed(int fanId, int speed)
    {
        uint clamped = speed <= 0 ? 0u : speed >= 0xFF ? 0xFFu : (uint)speed;
        return clamped << 16 | Select(RequireFan(fanId), 0x02);
    }

    public static bool TrySensorTemperature(int sensorId, out uint arg)
    {
        if (AwccIds.IsValidSensor(sensorId))
        {
            arg = Select((uint)sensorId, 0x04);
            return true;
        }

        arg = 0;
        return false;
    }

    public static bool TryFanSpeed(int fanId, int speed, out uint arg)
    {
        if (AwccIds.IsValidFan(fanId))
        {
            uint clamped = speed <= 0 ? 0u : speed >= 0xFF ? 0xFFu : (uint)speed;
            arg = clamped << 16 | Select((uint)fanId, 0x02);
            return true;
        }

        arg = 0;
        return false;
    }

    private static uint Select(uint id, uint selector) => ((id & 0xFF) << 8) | selector;

    private static uint RequireSensor(int sensorId)
    {
        if (!AwccIds.IsValidSensor(sensorId))
        {
            ThrowInvalidId(sensorId, AwccIds.SensorFirst, AwccIds.SensorLast, nameof(sensorId));
        }

        return (uint)sensorId;
    }

    private static uint RequireFan(int fanId)
    {
        if (!AwccIds.IsValidFan(fanId))
        {
            ThrowInvalidId(fanId, AwccIds.FanFirst, AwccIds.FanLast, nameof(fanId));
        }

        return (uint)fanId;
    }

    [DoesNotReturn]
    private static void ThrowInvalidId(int value, int first, int last, string name) =>
        throw new ArgumentOutOfRangeException(name, value, $"id must be in range {first}..{last}.");
}
