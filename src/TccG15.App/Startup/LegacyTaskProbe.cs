using System.Diagnostics;

namespace TccG15.App.Startup;

/// <summary>
/// 旧版自启任务检测(F6):旧版任务名是 <c>TCC_G15</c>,与新版 <c>TCC-G15-Modern</c> 并存
/// 会导致双份常驻(两个进程抢 AWCC)。这里只**查询**,不动用户的任务。
/// </summary>
public static class LegacyTaskProbe
{
    public const string LegacyTaskName = "TCC_G15";

    public static bool Exists()
    {
        var info = new ProcessStartInfo("schtasks.exe", $"/query /tn \"{LegacyTaskName}\"")
        {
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
                return false;
            }

            _ = process.StandardOutput.ReadToEnd();
            _ = process.StandardError.ReadToEnd();
            process.WaitForExit(10_000);
            return process.ExitCode == 0;
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            return false;
        }
    }
}
