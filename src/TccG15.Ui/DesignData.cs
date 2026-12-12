using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.History;
using TccG15.Core.Protocol;
using TccG15.Core.Session;
using TccG15.Core.Settings;
using TccG15.Ui.ViewModels;

namespace TccG15.Ui;

/// <summary>
/// 设计期/截图用数据:不碰硬件、不写文件,只把 ViewModel 填满,让离屏渲染(uisight)
/// 和 XAML 设计器都能看到「有数据的样子」。宿主不可用时 UI 也必须能起来 —— 这份数据验证这一点。
/// </summary>
public static class DesignData
{
    private const double GpuBase = 64;
    private const double CpuBase = 71;

    public static ShellViewModel CreateShellViewModel()
    {
        var host = new DesignShellHost();
        var shell = new ShellViewModel(host);
        shell.SetFanSensors(1, 1);
        shell.SetGpuName("RTX 3050 Ti");
        shell.SetCpuName("i5-10200H");
        shell.SetDeviceInfo("Dell G15 5510", "1.43.0");

        IReadOnlyList<HistorySample> history = BuildHistory(host.Settings);
        ThermalSnapshot snapshot = new(
            300,
            history[^1].At,
            71,
            64,
            2450,
            2180,
            ThermalMode.GMode,
            ChannelHealth.Ok,
            Core.Safety.FailSafeState.Idle,
            60,
            60,
            62,
            58);

        shell.ApplySnapshot(snapshot, history, "1 Hz · 已采样 5 分钟");
        shell.History.Apply(snapshot, history);
        shell.Curve.ApplySnapshot(snapshot);
        return shell;
    }

    private static IReadOnlyList<HistorySample> BuildHistory(AppSettings settings)
    {
        var samples = new List<HistorySample>(300);
        for (int i = 0; i < 300; i++)
        {
            double t = i / 300.0;
            int cpu = (int)Math.Round(CpuBase + (4 * Math.Sin(t * Math.PI * 4)) + (2 * Math.Sin(t * Math.PI * 9)));
            int gpu = (int)Math.Round(GpuBase + (5 * Math.Sin((t * Math.PI * 3) + 0.7)));
            ThermalMode mode = t < 0.35 ? ThermalMode.Balanced : t < 0.55 ? ThermalMode.GMode : ThermalMode.Balanced;
            samples.Add(new HistorySample(
                TimeSpan.FromSeconds(i),
                cpu,
                gpu,
                1800 + ((cpu - 60) * 30),
                1700 + ((gpu - 50) * 30),
                mode));
        }

        _ = settings;
        return samples;
    }

    /// <summary>
    /// 内存版宿主:只记录 UI 的请求,不做任何副作用。截图工具和 XAML 设计器用。
    /// </summary>
    private sealed class DesignShellHost : IShellHost
    {
        private AppSettings _settings = new()
        {
            Mode = ThermalMode.GMode,
            CurveEnabled = true,
            CurvePreset = "性能",
            Theme = ThemePreference.Dark,
        };

        public AppSettings Settings => _settings;

        public bool IsAdministrator => true;

        public bool IsSimulated => true;

        public bool AutostartEnabled => true;

        public string LogDirectory => @"C:\Users\designer\AppData\Roaming\TccG15Modern\logs";

        public string SettingsPath => @"C:\Users\designer\AppData\Roaming\TccG15Modern\settings.json";

        public void ApplyMode(ThermalMode mode) => _settings = _settings with { Mode = mode };

        public void ApplySettings(AppSettings settings) => _settings = settings;

        public void ApplyCurve(FanRole role, FanCurve? curve)
        {
            _ = role;
            _ = curve;
        }

        public string? ApplyCustomCurve(FanCurve cpu, FanCurve gpu)
        {
            _ = cpu;
            _ = gpu;
            return null;
        }

        public bool TrySetAutostart(bool enabled, out string? error)
        {
            _ = enabled;
            error = null;
            return true;
        }

        public string? TrySetHotkey(int virtualKey, int modifiers)
        {
            _ = virtualKey;
            _ = modifiers;
            return null;
        }

        public bool ExportHistoryCsv(string path, out string? error)
        {
            _ = path;
            error = null;
            return true;
        }

        public DiagnosticsModel GetDiagnostics() => new(
            new[]
            {
                new FanDiagnosticRow("CPU", "51", "关联传感器", "1", "2,450", "62", "60"),
                new FanDiagnosticRow("GPU", "50", "关联传感器", "6", "2,180", "58", "60"),
            },
            new[]
            {
                new ChannelDiagnosticRow("WMI 类", @"root\\WMI:AWCCWmiMethodFunction"),
                new ChannelDiagnosticRow("通道健康度", "Ok(模拟后端)"),
                new ChannelDiagnosticRow("读取 / 写入 / 失败", "128 / 4 / 0"),
                new ChannelDiagnosticRow("USTT 均衡补丁(160)", "可用"),
                new ChannelDiagnosticRow("模式", "G 模式"),
                new ChannelDiagnosticRow("管理员", "是"),
            },
            "# 设计期诊断报告(示例数据)",
            "fanId→角色来自关联传感器证据;真机核对后可补 FanRoleHints 表。");

        public bool ExportSettings(string path, out string? error)
        {
            _ = path;
            error = null;
            return true;
        }

        public bool ImportSettings(string path, out string? error)
        {
            _ = path;
            error = null;
            return true;
        }

        public bool RestartAsAdministrator(out string? error)
        {
            error = null;
            return true;
        }

        public void OpenFolder(string path) => _ = path;

        public bool RequestClose() => false;

        public void Shutdown()
        {
        }
    }
}
