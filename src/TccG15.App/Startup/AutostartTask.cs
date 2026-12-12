using System.Diagnostics;
using System.Security;

namespace TccG15.App.Startup;

/// <summary>
/// 开机自启(任务计划)。
/// 与旧版的关键差异:旧版就地把打包资源里的 <c>tcc_g15_task.xml</c> 改写成真实路径
/// (多安装/换路径后会指向旧 exe,自启静默失效,见 docs/07 §4.5)。
/// 新版**只从模板生成**一份 XML 到 <c>%TEMP%</c>,不改任何资源文件,并在创建后校验。
/// </summary>
public static class AutostartTask
{
    public const string TaskName = "TCC-G15-Modern";
    public const string Description = "TCC-G15 Modern autostart (github.com/AlexIII/tcc-g15, GPLv3)";
    public const string DefaultArguments = "--autostart --minimized";

    /// <summary>生成任务计划 XML。路径会做 XML 转义;非 <c>.exe</c> 路径抛异常(旧版此时返回 -100)。</summary>
    public static string BuildTaskXml(string exePath, string arguments = DefaultArguments)
    {
        if (string.IsNullOrWhiteSpace(exePath))
        {
            throw new ArgumentException("exe path is empty", nameof(exePath));
        }

        if (!exePath.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
        {
            throw new ArgumentException("autorun requires a .exe path (PyInstaller 脚本路径无法直接注册)", nameof(exePath));
        }

        string command = SecurityElement.Escape(exePath);
        string args = SecurityElement.Escape(arguments);

        return $"""
<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{SecurityElement.Escape(Description)}</Description>
    <URI>\{TaskName}</URI>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>true</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{command}"</Command>
      <Arguments>{args}</Arguments>
    </Exec>
  </Actions>
</Task>
""";
    }

    /// <summary>把生成的 XML 写到指定目录(默认 <c>%TEMP%</c>),返回路径。</summary>
    public static string WriteTaskXml(string exePath, string arguments = DefaultArguments, string? directory = null)
    {
        string targetDir = directory ?? System.IO.Path.GetTempPath();
        Directory.CreateDirectory(targetDir);
        string path = System.IO.Path.Combine(targetDir, $"tcc-g15-task-{Environment.ProcessId}.xml");
        File.WriteAllText(path, BuildTaskXml(exePath, arguments), System.Text.Encoding.Unicode);
        return path;
    }

    /// <summary>创建/覆盖任务计划。需要管理员权限。</summary>
    public static bool TryCreate(string exePath, out string output)
    {
        string xmlPath;
        try
        {
            xmlPath = WriteTaskXml(exePath);
        }
        catch (Exception ex)
        {
            output = $"生成任务 XML 失败:{ex.Message}";
            return false;
        }

        try
        {
            // schtasks 的成功提示是本地化的(中文“成功: 成功创建计划任务…”),不能拿 "SUCCESS" 比较;只看退出码。
            return RunSchtasks($"/create /xml \"{xmlPath}\" /tn \"{TaskName}\" /f", out output);
        }
        finally
        {
            try
            {
                File.Delete(xmlPath);
            }
            catch (IOException)
            {
                // 临时文件删不掉不影响功能。
            }
        }
    }

    public static bool TryDelete(out string output) => RunSchtasks($"/delete /tn \"{TaskName}\" /f", out output);

    public static bool Exists(out string output) => RunSchtasks($"/query /tn \"{TaskName}\"", out output);

    private static bool RunSchtasks(string arguments, out string output)
    {
        var info = new ProcessStartInfo("schtasks.exe")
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

            string stdout = process.StandardOutput.ReadToEnd();
            string stderr = process.StandardError.ReadToEnd();
            process.WaitForExit(15_000);
            output = string.IsNullOrWhiteSpace(stderr) ? stdout : stderr;
            return process.ExitCode == 0;
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            output = $"调用 schtasks 失败:{ex.Message}";
            return false;
        }
    }
}
