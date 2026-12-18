using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Linq;
using System.Text;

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

    /// <summary>
    /// 按 CommandLineToArgvW 的反向规则转义:引号前的反斜杠数量要加倍,
    /// 再加一个转义引号;末尾反斜杠也要加倍,否则会吞掉闭合引号。
    /// </summary>
    private static string Quote(string arg)
    {
        if (arg.Length > 0 && arg.IndexOfAny(new[] { ' ', '\t', '"' }) < 0)
        {
            return arg;
        }

        var builder = new StringBuilder(arg.Length + 2);
        builder.Append('"');
        int backslashes = 0;
        foreach (char c in arg)
        {
            if (c == '\\')
            {
                backslashes++;
                continue;
            }

            if (c == '"')
            {
                builder.Append('\\', backslashes * 2 + 1);
                builder.Append('"');
                backslashes = 0;
                continue;
            }

            builder.Append('\\', backslashes);
            backslashes = 0;
            builder.Append(c);
        }

        builder.Append('\\', backslashes * 2);
        builder.Append('"');
        return builder.ToString();
    }
}
