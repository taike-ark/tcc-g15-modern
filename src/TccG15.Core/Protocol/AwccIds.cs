namespace TccG15.Core.Protocol;

/// <summary>
/// <c>root\WMI:AWCCWmiMethodFunction</c> 上被上游用到的三个方法。
/// 注意:同一个「选择子」在不同方法里含义不同,因此编码必须按方法区分。
/// </summary>
public enum AwccMethod : byte
{
    /// <summary>读传感器/风扇信息。选择子 4=温度、5=RPM、6=RPM%。</summary>
    ThermalInformation = 0,

    /// <summary>读风扇结构信息。选择子 1=关联传感器数、2=第 i 个关联传感器。</summary>
    FanSensors = 1,

    /// <summary>写控制。选择子 1=设置热模式、2=设置风扇占空比。</summary>
    ThermalControl = 2,
}

/// <summary>ID 与选择子常量(与上游 <c>AWCCWmiWrapper.py</c> 完全一致)。</summary>
public static class AwccIds
{
    public const int SensorFirst = 0x01;
    public const int SensorLast = 0x30; // 48
    public const int FanFirst = 0x31;
    public const int FanLast = 0x63; // 99

    /// <summary>上游 <c>wmi-test.py</c> 里开发者标注的 CPU 传感器。</summary>
    public const int KnownCpuSensor = 1;

    /// <summary>上游 <c>wmi-test.py</c> 里开发者标注的 GPU 传感器。</summary>
    public const int KnownGpuSensor = 6;

    public static bool IsValidSensor(int sensorId) => sensorId is >= SensorFirst and <= SensorLast;

    public static bool IsValidFan(int fanId) => fanId is >= FanFirst and <= FanLast;
}
