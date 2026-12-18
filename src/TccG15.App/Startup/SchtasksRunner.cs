using System.ComponentModel;
using System.Diagnostics;
using System.Threading.Tasks;

namespace TccG15.App.Startup;

/// <summary>
/// 运行系统目录下的 schtasks.exe,以异步方式同时读取 stdout/stderr 并带超时。
/// 避免「先 ReadToEnd(stdout) 再 ReadToEnd(stderr)」在管道缓冲满时互相等待的死锁。
/// </summary>
internal static class SchtasksRunner
{
    public static bool Run(string arguments, int timeoutMs, out string output)
    {
        string exe = Path.Combine(Environment.SystemDirectory, "schtasks.exe");
        var info = new ProcessStartInfo(exe)
        {
            Arguments = arguments,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };

        try
        {
            using Process? process = Process.Start(info);
            if (process is null)
            {
                output = "无法启动 schtasks.exe";
                return false;
            }

            Task<string> stdoutTask = process.StandardOutput.ReadToEndAsync();
            Task<string> stderrTask = process.StandardError.ReadToEndAsync();
            if (!process.WaitForExit(timeoutMs))
            {
                try
                {
                    process.Kill(entireProcessTree: true);
                }
                catch (Exception ex) when (ex is Win32Exception or InvalidOperationException or NotSupportedException)
                {
                    // 进程可能恰好在超时瞬间退出。
                }

                process.WaitForExit();
                output = $"schtasks 超时({timeoutMs} ms)";
                return false;
            }

            process.WaitForExit();
            string stdout = stdoutTask.GetAwaiter().GetResult();
            string stderr = stderrTask.GetAwaiter().GetResult();
            output = string.IsNullOrWhiteSpace(stderr) ? stdout : stderr;
            return process.ExitCode == 0;
        }
        catch (Exception ex) when (ex is Win32Exception or InvalidOperationException)
        {
            output = $"调用 schtasks 失败:{ex.Message}";
            return false;
        }
    }
}
