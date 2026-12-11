using System.Text;
using System.Windows;
using TccG15.Hardware;

namespace TccG15.AppHost;

internal static class Program
{
    [STAThread]
    public static int Main(string[] args)
    {
        // WinExe 没有控制台:启动阶段的异常必须落盘,否则用户只会看到「双击没反应」。
        try
        {
            return Run(args);
        }
        catch (Exception ex)
        {
            WriteFatalLog(ex);
            MessageBox.Show(
                "TCC-G15 启动失败:" + ex.Message + "\n\n详细信息:%TEMP%\\tccg15-fatal.log",
                "TCC-G15",
                MessageBoxButton.OK,
                MessageBoxImage.Error);
            return 1;
        }
    }

    private static int Run(string[] args)
    {
        CliOptions options = CliOptions.Parse(args);

        if (options.ShowHelp)
        {
            MessageBox.Show(CliOptions.Usage, "TCC-G15", MessageBoxButton.OK, MessageBoxImage.Information);
            return 0;
        }

        if (options.Error is string error)
        {
            MessageBox.Show(error + "\n\n" + CliOptions.Usage, "TCC-G15", MessageBoxButton.OK, MessageBoxImage.Warning);
            return 2;
        }

        // 无界面动作先跑:界面/驱动有问题时也能拿到诊断信息。
        if (options.Diagnostics)
        {
            return DiagnosticsRunner.Run(args, options.DiagnosticsOutput);
        }

        if (options.ExportSettingsPath is string exportPath)
        {
            return DiagnosticsRunner.ExportSettings(exportPath);
        }

        // 启动即尝试提权:普通双击、启动文件夹、旧快捷方式都能拿到可读写硬件的实例。
        // 自启任务本身已经 HighestAvailable,不会再弹 UAC;用户取消则继续只读运行。
        if (ShouldSelfElevate(options) && Elevation.TryRelaunch(args, out _))
        {
            return 0;
        }

        var app = new HostApp(options);
        return app.Run();
    }

    private static bool ShouldSelfElevate(CliOptions options) =>
        !options.Elevated &&
        !options.NoElevate &&
        !options.Simulate &&
        !options.SafeMode &&
        !options.Diagnostics &&
        options.ExportSettingsPath is null &&
        !AdminCheck.IsAdministrator();

    private static void WriteFatalLog(Exception exception)
    {
        try
        {
            string path = Path.Combine(Path.GetTempPath(), "tccg15-fatal.log");
            var builder = new StringBuilder();
            builder.AppendLine($"# {DateTimeOffset.Now:O} 启动失败");
            builder.AppendLine($"进程:{Environment.ProcessPath}");
            builder.AppendLine($"命令行:{string.Join(' ', Environment.GetCommandLineArgs())}");
            builder.AppendLine($"数据目录:{AppPaths.DataDirectory}");
            builder.AppendLine($"APPDATA:{Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData)}");
            builder.AppendLine();
            builder.AppendLine(exception.ToString());
            File.AppendAllText(path, builder.ToString(), new UTF8Encoding(false));
        }
        catch (Exception)
        {
            // 连日志都写不了:只能依赖上面的 MessageBox。
        }
    }
}
