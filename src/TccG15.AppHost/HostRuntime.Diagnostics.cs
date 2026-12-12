using System.Diagnostics;
using System.Globalization;
using System.Text;
using Microsoft.Win32;
using System.Windows;
using System.Windows.Threading;
using TccG15.App.Diagnostics;
using TccG15.App.Hotkeys;
using TccG15.App.Lifecycle;
using TccG15.App.Sampling;
using TccG15.App.Devices;
using TccG15.App.Settings;
using TccG15.App.Startup;
using TccG15.AppHost.Hotkeys;
using TccG15.AppHost.Tray;
using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.History;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Session;
using TccG15.Core.Settings;
using TccG15.Core.Time;
using TccG15.Hardware;
using TccG15.Hardware.Nvml;
using TccG15.Ui;
using TccG15.Ui.ViewModels;
using TccG15.Ui.Views;

namespace TccG15.AppHost;

internal sealed partial class HostRuntime
{
    public bool ExportHistoryCsv(string path, out string? error)    {
        try
        {
            IReadOnlyList<HistorySample> samples = _session.History?.Recent(HistoryCopyForHistoryPage) ?? Array.Empty<HistorySample>();
            var builder = new StringBuilder(samples.Count * 48);
            builder.AppendLine("seconds,cpu_c,gpu_c,cpu_rpm,gpu_rpm,mode");
            foreach (HistorySample sample in samples)
            {
                builder
                    .Append(sample.At.TotalSeconds.ToString("0.###", CultureInfo.InvariantCulture)).Append(',')
                    .Append(sample.CpuC?.ToString(CultureInfo.InvariantCulture) ?? string.Empty).Append(',')
                    .Append(sample.GpuC?.ToString(CultureInfo.InvariantCulture) ?? string.Empty).Append(',')
                    .Append(sample.CpuRpm?.ToString(CultureInfo.InvariantCulture) ?? string.Empty).Append(',')
                    .Append(sample.GpuRpm?.ToString(CultureInfo.InvariantCulture) ?? string.Empty).Append(',')
                    .Append(ThermalModes.ToLegacyName(sample.Mode))
                    .AppendLine();
            }

            File.WriteAllText(path, builder.ToString(), new UTF8Encoding(false));
            error = null;
            _log.Info($"历史已导出:{path}({samples.Count} 点)");
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            error = "写文件失败:" + ex.Message;
            _log.Warn("导出历史失败:" + ex.Message);
            return false;
        }
    }


    private static string TempText(int? value) => value is int v ? $"{v} ℃" : "--";


    public bool ExportSettings(string path, out string? error)
    {
        try
        {
            _store.SaveTo(path, _settings);
            error = null;
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            error = "导出失败:" + ex.Message;
            return false;
        }
    }


    public bool RestartAsAdministrator(out string? error)
    {
        string? exePath = Environment.ProcessPath;
        if (string.IsNullOrEmpty(exePath))
        {
            error = "无法定位当前可执行文件。";
            return false;
        }

        try
        {
            var startInfo = new ProcessStartInfo(exePath)
            {
                UseShellExecute = true,
                Verb = "runas",
                Arguments = _cli.Minimized ? "--minimized" : string.Empty,
            };
            Process.Start(startInfo);
            _restarting = true;
            error = null;
            _ = _dispatcher.BeginInvoke(DispatcherPriority.Normal, new Action(Shutdown));
            return true;
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            error = "提权被拒绝或失败:" + ex.Message;
            return false;
        }
    }


    public bool ImportSettings(string path, out string? error)
    {
        AppSettings? imported = JsonSettingsStore.TryLoadFrom(path, out error);
        if (imported is null)
        {
            return false;
        }

        ApplySettings(imported);
        return true;
    }


    private static (string? Device, string? Bios) ReadSystemIdentity()
    {
        try
        {
            using RegistryKey? key = Registry.LocalMachine.OpenSubKey(@"HARDWARE\DESCRIPTION\System\BIOS");
            if (key is null)
            {
                return (null, null);
            }

            string? manufacturer = key.GetValue("SystemManufacturer") as string;
            string? product = key.GetValue("SystemProductName") as string;
            string? bios = key.GetValue("BIOSVersion") as string;
            string device = string.Join(' ', new[] { manufacturer, product }
                .Where(part => !string.IsNullOrWhiteSpace(part))).Trim();
            return (device.Length == 0 ? null : device, string.IsNullOrWhiteSpace(bios) ? null : bios);
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException or System.Security.SecurityException or IOException)
        {
            return (null, null);
        }
    }

    private static string? ShortGpuName(string? name)
    {
        if (string.IsNullOrWhiteSpace(name))
        {
            return null;
        }

        string shortName = name.Replace("NVIDIA ", string.Empty, StringComparison.OrdinalIgnoreCase)
            .Replace("GeForce ", string.Empty, StringComparison.OrdinalIgnoreCase)
            .Replace(" Laptop GPU", string.Empty, StringComparison.OrdinalIgnoreCase)
            .Trim();
        return shortName.Length == 0 ? name : shortName;
    }

    /// <summary>读 CPU 型号(注册表,无需 WMI/管理员);只保留 "i5-10200H" 这类短名。</summary>

    public DiagnosticsModel GetDiagnostics()
    {
        ThermalSnapshot snapshot = _session.Latest;
        var fans = new List<FanDiagnosticRow>(_fans.Count);
        foreach (FanDescriptor fan in _fans)
        {
            bool isCpu = fan.Role == FanRole.Cpu;
            fans.Add(new FanDiagnosticRow(
                fan.DisplayName,
                fan.FanId.ToString(CultureInfo.InvariantCulture),
                RoleSourceText(fan.RoleSource),
                fan.SensorIds.Count == 0 ? "--" : string.Join(", ", fan.SensorIds),
                (isCpu ? snapshot.CpuRpm : snapshot.GpuRpm)?.ToString("N0", CultureInfo.InvariantCulture) ?? "--",
                (isCpu ? snapshot.CpuFanPercent : snapshot.GpuFanPercent)?.ToString(CultureInfo.InvariantCulture) ?? "--",
                (isCpu ? snapshot.CpuFanSpeed : snapshot.GpuFanSpeed)?.ToString(CultureInfo.InvariantCulture) ?? "--"));
        }

        AwccDeviceStats stats = _device.SnapshotStats();
        var channel = new List<ChannelDiagnosticRow>
        {
            new("WMI 类", @"root\WMI:AWCCWmiMethodFunction"),
            new("通道健康度", $"{stats.Health}({(_usingSimulator ? "模拟后端" : "真实硬件")})"),
            new("读取 / 写入 / 失败", $"{stats.Reads} / {stats.Writes} / {stats.Failures}"),
            new("USTT 均衡补丁(160)", stats.UsttBalancedWorks is bool works ? (works ? "可用(优先使用 160)" : "不可用(回退 151)") : "尚未探测"),
            new("GPU 温度源", _gpuTemperature is null ? "AWCC(驱动侧不可用)" : $"NVML · {_gpuTemperature.Name ?? "NVIDIA GPU"}"),
            new("当前模式", ThermalModes.ToLegacyName(_settings.Mode)),
            new("失效保护", _settings.FailSafeEnabled ? $"启用({_settings.TriggerDelaySeconds}s 触发 / {_settings.ResetDelaySeconds}s 复位)" : "已关闭"),
            new("管理员权限", _administrator ? "是" : "否(写操作可能被拒绝)"),
            new("安全模式", _safeMode ? "开(--safe-mode,只读)" : "关"),
            new("配置 / 日志", $"{_store.Path} · {LogDirectory}"),
        };

        string hint = _fans.Count == 0
            ? "没有发现风扇:驱动缺失、非 Dell 机器,或需要管理员权限。可用 --simulate 演示。"
            : "fanId→角色来自「关联传感器证据 > 机型提示表」;若显示「Fan N」说明证据不足,请把本页报告贴回以便补表。";

        var builder = new StringBuilder(2048);
        builder.AppendLine("# TCC-G15 Modern 诊断报告(界面)");
        builder.AppendLine();
        builder.AppendLine($"- 时间:{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss zzz}");
        builder.AppendLine($"- 版本:{GetType().Assembly.GetName().Version?.ToString(3) ?? "0.0.0"} · 模拟:{_usingSimulator} · 安全模式:{_safeMode}");
        builder.AppendLine($"- 机型:{_viewModel?.DeviceText ?? "未知"} · {_viewModel?.BiosText ?? "BIOS 未知"}");
        builder.AppendLine($"- CPU/GPU:{FormatTemperature(snapshot.CpuC)} / {FormatTemperature(snapshot.GpuC)}");
        builder.AppendLine($"- 模式:{ThermalModes.ToLegacyName(snapshot.Mode)} · 失效保护:{snapshot.FailSafeState}");
        builder.AppendLine();
        builder.AppendLine("| 风扇 | fanId | 角色依据 | 传感器 | RPM | 转速% | 占空比 |");
        builder.AppendLine("|---|---|---|---|---|---|---|");
        foreach (FanDiagnosticRow row in fans)
        {
            builder.AppendLine($"| {row.Name} | {row.FanId} | {row.RoleSource} | {row.Sensors} | {row.Rpm} | {row.Percent} | {row.Commanded} |");
        }

        builder.AppendLine();
        builder.AppendLine("## 通道");
        builder.AppendLine();
        foreach (ChannelDiagnosticRow row in channel)
        {
            builder.AppendLine($"- {row.Name}:{row.Value}");
        }

        return new DiagnosticsModel(fans, channel, builder.ToString(), hint);
    }

    /// <summary>把 NVML 的 "NVIDIA GeForce RTX 3050 Ti Laptop GPU" 压成适合卡片标题的短名。</summary>

    private static string? ReadCpuName()
    {
        try
        {
            if (Microsoft.Win32.Registry.GetValue(
                    @"HKEY_LOCAL_MACHINE\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                    "ProcessorNameString",
                    null) is not string raw || string.IsNullOrWhiteSpace(raw))
            {
                return null;
            }

            // "12th Gen Intel(R) Core(TM) i5-12400  2.50 GHz" → "i5-12400"
            var match = System.Text.RegularExpressions.Regex.Match(
                raw, @"(i[3579]-[0-9]{3,5}[A-Za-z]{0,3}|Ryzen\s+\d+\s+\w+)", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
            return match.Success ? match.Value : raw.Trim();
        }
        catch (Exception ex) when (ex is System.Security.SecurityException or UnauthorizedAccessException or IOException)
        {
            return null;
        }
    }


    private static string FormatTemperature(int? value) => value is int v ? $"{v} ℃" : "--";


    private static string RoleSourceText(FanRoleSource source) => source switch
    {
        FanRoleSource.Sensor => "关联传感器",
        FanRoleSource.Hint => "机型提示表",
        FanRoleSource.Conflict => "证据冲突",
        _ => "未知",
    };


}
