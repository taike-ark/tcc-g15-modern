using System.Runtime.Versioning;
using System.Text;
using TccG15.Core.Devices;
using TccG15.Hardware;

[assembly: SupportedOSPlatform("windows")]

namespace TccG15.Probe;

/// <summary>
/// 真机探针:只读检查 AWCC WMI 是否可用、风扇与传感器拓扑、方法入参名与延迟。
/// 输出 Markdown,直接贴回 issue/文档即可。
/// 用法:
///   TccG15.Probe.exe               (真实硬件,需要管理员)
///   TccG15.Probe.exe --simulate    (模拟数据,不需要管理员/不需要 Dell 硬件)
///   TccG15.Probe.exe --no-sensors  (跳过 1..48 传感器扫描)
/// </summary>
public static class Program
{
    private const int ExitOk = 0;
    private const int ExitChannelFailed = 1;
    private const int ExitNoFans = 2;

    [SupportedOSPlatform("windows")]
    public static int Main(string[] args)
    {
        Console.OutputEncoding = Encoding.UTF8;

        bool simulate = Array.Exists(args, a => a.Equals("--simulate", StringComparison.OrdinalIgnoreCase));
        bool scanSensors = !Array.Exists(args, a => a.Equals("--no-sensors", StringComparison.OrdinalIgnoreCase));

        if (Array.Exists(args, a => a is "-h" or "--help" or "/?"))
        {
            Console.WriteLine("TccG15.Probe [--simulate] [--no-sensors]");
            return ExitOk;
        }

        bool admin = AdminCheck.IsAdministrator();
        Console.WriteLine($"管理员权限:{(admin ? "是" : "否")}");
        Console.WriteLine($"模式:{(simulate ? "模拟(--simulate)" : "真实硬件")}");
        Console.WriteLine();

        IAwccChannel? channel = null;
        string? error = null;
        try
        {
            if (simulate)
            {
                channel = new SimulatedAwccChannel();
            }
            else
            {
                ComAwccChannel? com = ComAwccChannel.TryOpen(out error);
                if (com is null)
                {
                    Console.Error.WriteLine("打开 WMI 通道失败:" + (error ?? "未知原因"));
                    if (!admin)
                    {
                        Console.Error.WriteLine("提示:请以管理员身份运行(右键 → 以管理员身份运行),或使用 --simulate 先看输出格式。");
                    }

                    return ExitChannelFailed;
                }

                channel = com;
            }

            var inParams = new Dictionary<string, string?>(StringComparer.Ordinal);
            if (channel is ComAwccChannel opened)
            {
                inParams[ComAwccChannel.MethodThermalInformation] = opened.GetInParameterNameForDiagnostics(ComAwccChannel.MethodThermalInformation);
                inParams[ComAwccChannel.MethodFanSensors] = opened.GetInParameterNameForDiagnostics(ComAwccChannel.MethodFanSensors);
                inParams[ComAwccChannel.MethodThermalControl] = opened.GetInParameterNameForDiagnostics(ComAwccChannel.MethodThermalControl);
            }

            ProbeReport report = HardwareProbe.Run(channel, new ProbeOptions
            {
                ScanSensors = scanSensors,
                IsAdministrator = admin,
                InParameterNames = inParams,
            });

            Console.WriteLine(report.ToMarkdown());
            return report.HasFans ? ExitOk : ExitNoFans;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine("探针执行失败:" + ex);
            return ExitChannelFailed;
        }
        finally
        {
            channel?.Dispose();
        }
    }
}
