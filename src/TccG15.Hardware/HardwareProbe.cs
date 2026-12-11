using System.Diagnostics;
using System.Globalization;
using System.Text;
using TccG15.Core.Devices;
using TccG15.Core.Protocol;
using TccG15.Core.Time;

namespace TccG15.Hardware;

public readonly record struct SensorReading(int SensorId, int? TempC);

/// <summary>探针参数。默认只读:不写模式、不写占空比。</summary>
public sealed class ProbeOptions
{
    /// <summary>是否扫描 1..48 全部传感器(会多 ~48 次只读调用)。</summary>
    public bool ScanSensors { get; init; } = true;

    /// <summary>是否已以管理员运行(仅用于报告展示,不影响探针行为)。</summary>
    public bool IsAdministrator { get; init; }

    /// <summary>方法入参名(由调用方从 COM 层取,拿不到就留空)。</summary>
    public IReadOnlyDictionary<string, string?>? InParameterNames { get; init; }
}

/// <summary>
/// 硬件自检报告。<b>只读</b>:不会写模式、不会写占空比,因此在用户机器上可以放心跑。
/// </summary>
public sealed record ProbeReport(
    bool IsAdministrator,
    bool ChannelOpened,
    string? Error,
    IReadOnlyList<FanDescriptor> Fans,
    IReadOnlyList<SensorReading> SensorScan,
    IReadOnlyDictionary<string, string?> InParameterNames,
    IReadOnlyDictionary<string, double> LatencyMs,
    AwccDeviceStats DeviceStats,
    DateTimeOffset At)
{
    public bool HasFans => Fans.Count > 0;

    public string ToMarkdown()
    {
        var sb = new StringBuilder();
        sb.AppendLine("## TCC-G15 硬件自检报告");
        sb.AppendLine();
        sb.AppendLine($"- 时间:{At:yyyy-MM-dd HH:mm:ss zzz}");
        sb.AppendLine($"- 管理员权限:{(IsAdministrator ? "是" : "**否**(硬件访问会被拒绝)")}");
        sb.AppendLine($"- WMI 通道:{(ChannelOpened ? "已打开" : "**打开失败**")}");
        if (!string.IsNullOrEmpty(Error))
        {
            sb.AppendLine($"- 错误:{Error}");
        }

        sb.AppendLine($"- 读取 / 写入 / 失败:{DeviceStats.Reads} / {DeviceStats.Writes} / {DeviceStats.Failures}");
        sb.AppendLine($"- USTT 平衡补丁(160):{(DeviceStats.UsttBalancedWorks is null ? "未探测(只读模式不会写)" : DeviceStats.UsttBalancedWorks.Value ? "可用" : "不可用,退回 151")}");
        sb.AppendLine();

        sb.AppendLine("### 方法入参名(用于 C# COM 调用)");
        sb.AppendLine();
        sb.AppendLine("| 方法 | 入参名 |");
        sb.AppendLine("|---|---|");
        if (InParameterNames.Count == 0)
        {
            sb.AppendLine("| — | 未采集 |");
        }
        else
        {
            foreach ((string method, string? name) in InParameterNames)
            {
                sb.AppendLine($"| `{method}` | {(string.IsNullOrEmpty(name) ? "未发现(将尝试 arg2/arg/Arg0)" : $"`{name}`")} |");
            }
        }

        sb.AppendLine();
        sb.AppendLine("### 往返延迟");
        sb.AppendLine();
        sb.AppendLine("| 调用 | 中位延迟 |");
        sb.AppendLine("|---|---|");
        if (LatencyMs.Count == 0)
        {
            sb.AppendLine("| — | 未采集 |");
        }
        else
        {
            foreach ((string call, double ms) in LatencyMs)
            {
                sb.AppendLine($"| `{call}` | {ms.ToString("0.00", CultureInfo.InvariantCulture)} ms |");
            }
        }

        sb.AppendLine();
        sb.AppendLine($"### 风扇({Fans.Count} 个)");
        sb.AppendLine();
        if (Fans.Count == 0)
        {
            sb.AppendLine("> 没有发现任何风扇。请确认是否以管理员身份运行,以及机型是否支持。");
        }
        else
        {
            sb.AppendLine("| # | fanId | 角色 | 依据 | 关联传感器 | 首个传感器温度 |");
            sb.AppendLine("|---|---|---|---|---|---|");
            foreach (FanDescriptor fan in Fans)
            {
                string temp = "—";
                if (fan.PrimarySensorId is int sensor)
                {
                    foreach (SensorReading reading in SensorScan)
                    {
                        if (reading.SensorId == sensor && reading.TempC is int t)
                        {
                            temp = $"{t} ℃";
                            break;
                        }
                    }
                }

                sb.AppendLine($"| {fan.Index + 1} | {fan.FanId}(0x{fan.FanId:X2}) | {fan.Role} | {fan.RoleSource} | [{string.Join(", ", fan.SensorIds)}] | {temp} |");
            }
        }

        sb.AppendLine();
        sb.AppendLine("### 传感器扫描(1–48)");
        sb.AppendLine();
        List<SensorReading> valid = SensorScan.Where(s => s.TempC.HasValue).ToList();
        sb.AppendLine($"- 有读数:{valid.Count}/{SensorScan.Count}");
        if (valid.Count > 0)
        {
            sb.AppendLine();
            sb.AppendLine("| sensorId | 温度 |");
            sb.AppendLine("|---|---|");
            foreach (SensorReading reading in valid)
            {
                sb.AppendLine($"| {reading.SensorId} | {reading.TempC} ℃ |");
            }
        }

        return sb.ToString();
    }
}

/// <summary>硬件自检:发现风扇、扫传感器、测延迟。<b>不写硬件</b>。</summary>
public static class HardwareProbe
{
    public static ProbeReport Run(IAwccChannel channel, ProbeOptions? options = null)
    {
        ArgumentNullException.ThrowIfNull(channel);
        options ??= new ProbeOptions();

        var device = new AwccDevice(channel, new StopwatchClock());
        var fans = new List<FanDescriptor>();
        var sensors = new List<SensorReading>();
        string? error = null;
        bool opened = channel.IsOpen;

        try
        {
            if (!opened)
            {
                error = "通道未打开。";
            }
            else
            {
                fans.AddRange(FanDiscovery.Discover(device));

                if (options.ScanSensors)
                {
                    for (int id = AwccIds.SensorFirst; id <= AwccIds.SensorLast; id++)
                    {
                        sensors.Add(new SensorReading(id, device.ReadTemperature(id)));
                    }
                }
            }
        }
        catch (Exception ex)
        {
            error = ex.Message;
        }

        Dictionary<string, double> latency = MeasureLatency(channel, fans, sensors);
        Dictionary<string, string?> inParamNames = options.InParameterNames is null
            ? new Dictionary<string, string?>(StringComparer.Ordinal)
            : new Dictionary<string, string?>(options.InParameterNames, StringComparer.Ordinal);

        return new ProbeReport(
            options.IsAdministrator,
            opened,
            error,
            fans,
            sensors,
            inParamNames,
            latency,
            device.SnapshotStats(),
            DateTimeOffset.Now);
    }

    /// <summary>只测读调用,不碰 Thermal_Control(避免改用户的模式)。</summary>
    private static Dictionary<string, double> MeasureLatency(IAwccChannel channel, List<FanDescriptor> fans, List<SensorReading> sensors)
    {
        var result = new Dictionary<string, double>(StringComparer.Ordinal);
        const int iterations = 5;

        int sensorId = AwccIds.KnownCpuSensor;
        foreach (SensorReading reading in sensors)
        {
            if (reading.TempC.HasValue)
            {
                sensorId = reading.SensorId;
                break;
            }
        }

        var samples = new List<double>(iterations);
        for (int i = 0; i < iterations; i++)
        {
            long start = Stopwatch.GetTimestamp();
            channel.TryInvoke(AwccMethod.ThermalInformation, AwccArg.SensorTemperature(sensorId), out _);
            samples.Add(Stopwatch.GetElapsedTime(start).TotalMilliseconds);
        }

        result[$"Thermal_Information(sensor {sensorId})"] = Median(samples);

        if (fans.Count > 0)
        {
            int fanId = fans[0].FanId;
            samples.Clear();
            for (int i = 0; i < iterations; i++)
            {
                long start = Stopwatch.GetTimestamp();
                channel.TryInvoke(AwccMethod.FanSensors, AwccArg.FanSensorCount(fanId), out _);
                samples.Add(Stopwatch.GetElapsedTime(start).TotalMilliseconds);
            }

            result[$"GetFanSensors(fan {fanId})"] = Median(samples);
        }

        return result;
    }

    private static double Median(List<double> values)
    {
        if (values.Count == 0)
        {
            return 0;
        }

        var sorted = new List<double>(values);
        sorted.Sort();
        return sorted[sorted.Count / 2];
    }
}
