using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.Protocol;
using TccG15.Core.Settings;

namespace TccG15.Ui;

/// <summary>
/// UI 对宿主的**全部**需求(唯一的反向依赖)。实现放在 <c>TccG15.AppHost</c>,
/// 因此 <c>TccG15.Ui</c> 只依赖 <c>Core</c>,硬件/线程/文件系统都不在 UI 里。
/// </summary>
public interface IShellHost
{
    /// <summary>当前生效的配置(UI 读取后复制成可编辑的 ViewModel)。</summary>
    AppSettings Settings { get; }

    bool IsAdministrator { get; }

    /// <summary>是否是模拟后端(<c>--simulate</c>),UI 需要显式标注「演示数据」。</summary>
    bool IsSimulated { get; }

    /// <summary>开机自启任务当前是否存在(宿主缓存,避免 UI 每次查询 schtasks)。</summary>
    bool AutostartEnabled { get; }

    string LogDirectory { get; }

    string SettingsPath { get; }

    /// <summary>切换热模式(写硬件 + 持久化)。失败时宿主负责提示,UI 只按快照更新。</summary>
    void ApplyMode(ThermalMode mode);

    /// <summary>保存配置(宿主负责归一化、落盘,并把受影响的运行时对象重新配置)。</summary>
    void ApplySettings(AppSettings settings);

    /// <summary>把曲线推到采样会话(<c>null</c> 表示清除曲线、回到固定占空比)。</summary>
    void ApplyCurve(FanRole role, FanCurve? curve);

    /// <summary>
    /// 保存 CPU/GPU 两条曲线、启用曲线控制,并切到自定义模式。
    /// 返回 <c>null</c> 表示成功,否则是可直接展示给用户的失败原因。
    /// </summary>
    string? ApplyCustomCurve(FanCurve cpu, FanCurve gpu);

    bool TrySetAutostart(bool enabled, out string? error);

    /// <summary>改热键;<c>null</c> 表示成功,否则是失败原因(例如被其它程序占用)。</summary>
    string? TrySetHotkey(int virtualKey, int modifiers);

    bool ExportHistoryCsv(string path, out string? error);

    /// <summary>组装诊断页数据(风扇表/通道自检/可复制的 Markdown 报告)。</summary>
    DiagnosticsModel GetDiagnostics();

    /// <summary>导出/导入整份配置(JSON,含曲线/阈值/主题/热键)。</summary>
    bool ExportSettings(string path, out string? error);

    bool ImportSettings(string path, out string? error);

    /// <summary>以管理员身份重启自身(非管理员启动时的引导入口)。</summary>
    bool RestartAsAdministrator(out string? error);

    void OpenFolder(string path);

    /// <summary>窗口关闭被请求;返回 <c>true</c> 表示真的退出,<c>false</c> 表示最小化到托盘。</summary>
    bool RequestClose();

    void Shutdown();
}
