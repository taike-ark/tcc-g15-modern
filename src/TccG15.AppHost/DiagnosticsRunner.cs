using System.Text;
using TccG15.App.Settings;
using TccG15.Core.Devices;
using TccG15.Core.Settings;
using TccG15.Hardware;

namespace TccG15.AppHost;

/// <summary>
/// 无界面命令行动作:<c>--diagnostics</c>(生成诊断报告)与 <c>--export-settings</c>(导出配置)。
/// 放在 UI 启动之前执行,这样即使界面起不来也能排查问题。
/// </summary>
internal static class DiagnosticsRunner
{
    public static int Run(string[] args, string? outputPath = null)
    {
        string dataDirectory = AppPaths.DataDirectory;
        Directory.CreateDirectory(dataDirectory);

        var reader = new LegacyQSettingsReader();
        IAwccChannel channel;
        bool simulated = Array.Exists(args, a =>
            a.Equals("--simulate", StringComparison.OrdinalIgnoreCase) ||
            a.Equals("--sim", StringComparison.OrdinalIgnoreCase));

        string? channelError = null;
        if (simulated)
        {
            channel = new SimulatedAwccChannel();
        }
        else
        {
            IAwccChannel? real = ComAwccChannel.TryOpen(out channelError);
            channel = real ?? new UnavailableAwccChannel(channelError);
        }

        ComAwccChannel? comChannel = channel as ComAwccChannel;
        ProbeReport report = HardwareProbe.Run(channel, new ProbeOptions
        {
            IsAdministrator = AdminCheck.IsAdministrator(),
            InParameterNames = comChannel is null
                ? null
                : new Dictionary<string, string?>(StringComparer.Ordinal)
                {
                    [ComAwccChannel.MethodThermalInformation] = comChannel.GetInParameterNameForDiagnostics(ComAwccChannel.MethodThermalInformation),
                    [ComAwccChannel.MethodFanSensors] = comChannel.GetInParameterNameForDiagnostics(ComAwccChannel.MethodFanSensors),
                    [ComAwccChannel.MethodThermalControl] = comChannel.GetInParameterNameForDiagnostics(ComAwccChannel.MethodThermalControl),
                },
        });

        var builder = new StringBuilder(4096);
        builder.AppendLine("# TCC-G15 Modern 诊断报告");
        builder.AppendLine();
        builder.AppendLine($"- 时间:{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss zzz}");
        builder.AppendLine($"- 版本:{typeof(DiagnosticsRunner).Assembly.GetName().Version?.ToString(3) ?? "0.0.0"}");
        builder.AppendLine($"- 程序:{Environment.ProcessPath}");
        builder.AppendLine($"- 管理员:{AdminCheck.IsAdministrator()}");
        builder.AppendLine($"- 模拟后端:{simulated}");
        builder.AppendLine($"- 通道错误:{(string.IsNullOrEmpty(channelError) ? "无" : channelError)}");
        builder.AppendLine($"- 通道最后错误:{(string.IsNullOrEmpty(comChannel?.LastError) ? "无" : comChannel.LastError)}");
        builder.AppendLine($"- 旧版 QSettings:{(reader.HasLegacyData ? reader.ResolvedPath : "未检测到")}");
        builder.AppendLine();
        builder.AppendLine(report.ToMarkdown());

        // 注意:探测计数在 report 里(它直接调用通道);这里不再重复输出 device 统计,
        // 否则会写成「读取 0」这种自相矛盾的数据。
        string reportPath = ResolveReportPath(outputPath, dataDirectory);
        File.WriteAllText(reportPath, builder.ToString(), new UTF8Encoding(false));
        channel.Dispose();

        // 无控制台(WinExe):把结果路径回显到剪贴板并打开日志目录,方便用户直接粘贴到 issue。
        try
        {
            System.Windows.Clipboard.SetText(reportPath);
        }
        catch (Exception)
        {
            // 剪贴板可能被占用,忽略。
        }

        Console.WriteLine(reportPath);
        return 0;
    }

    public static int ExportSettings(string path)
    {
        try
        {
            var store = new JsonSettingsStore(AppPaths.SettingsPath);
            AppSettings settings = store.Load();
            store.SaveTo(path, settings);
            Console.WriteLine($"已导出:{path}");
            return 0;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            Console.Error.WriteLine("导出失败:" + ex.Message);
            return 1;
        }
    }

    /// <summary>
    /// 报告路径:<c>--diagnostics-out</c> 可以给目录(自动加文件名)或完整 .md 路径;
    /// 未指定时落在数据目录。提权运行时用它把报告写到调用方能读到的地方。
    /// </summary>
    private static string ResolveReportPath(string? outputPath, string dataDirectory)
    {
        string fileName = $"diagnostics-{DateTime.Now:yyyyMMdd-HHmmss}.md";
        if (string.IsNullOrWhiteSpace(outputPath))
        {
            Directory.CreateDirectory(dataDirectory);
            return Path.Combine(dataDirectory, fileName);
        }

        string full = Path.GetFullPath(outputPath);
        if (full.EndsWith(".md", StringComparison.OrdinalIgnoreCase))
        {
            string? directory = Path.GetDirectoryName(full);
            if (!string.IsNullOrEmpty(directory))
            {
                Directory.CreateDirectory(directory);
            }

            return full;
        }

        Directory.CreateDirectory(full);
        return Path.Combine(full, fileName);
    }
}
