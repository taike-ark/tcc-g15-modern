using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Linq;

namespace TccG15.AppHost;

/// <summary>以管理员身份重启自身（UAC）。只用于「启动时自动提权」和「一键提权重启」。</summary>
internal static class Elevation
{
    /// <summary>
    /// 用 <c>runas</c> 重新拉起当前 exe。返回 <c>false</c> 表示用户取消了 UAC 或系统拒绝，
    /// 调用方可以继续以只读模式运行。
    /// </summary>
    public static bool TryRelaunch(string[] args, out string? error)
    {
        string? exe = Environment.ProcessPath;
        if (string.IsNullOrEmpty(exe) || !exe.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
        {
            error = "当前进程不是 .exe,无法提权重启。";
            return false;
        }

        var forwarded = new List<string>(args.Length + 1);
        foreach (string arg in args)
        {
            if (!string.Equals(arg, "--elevated", StringComparison.OrdinalIgnoreCase))
            {
                forwarded.Add(arg);
            }
        }

        forwarded.Add("--elevated");

        var info = new ProcessStartInfo(exe)
        {
            UseShellExecute = true,
            Verb = "runas",
            Arguments = JoinArguments(forwarded),
        };

        try
        {
            Process.Start(info);
            error = null;
            return true;
        }
        catch (Win32Exception ex)
        {
            // 1223 = 用户在 UAC 上点了取消。
            error = ex.Message;
            return false;
        }
        catch (InvalidOperationException ex)
        {
            error = ex.Message;
            return false;
        }
    }

    private static string JoinArguments(IEnumerable<string> args) =>
        string.Join(' ', args.Select(Quote));

    private static string Quote(string arg) =>
        arg.Contains(' ') || arg.Contains('"')
            ? "\"" + arg.Replace("\"", "\\\"", StringComparison.Ordinal) + "\""
            : arg;
}
