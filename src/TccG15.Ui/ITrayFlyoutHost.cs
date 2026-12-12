using TccG15.Core.Protocol;

namespace TccG15.Ui.Tray;

/// <summary>
/// 托盘弹出层对宿主的窄接口。刻意不扩展 <see cref="IShellHost"/>:
/// 该接口已被所有页面 ViewModel 与设计时实现使用,托盘只需要这 5 个能力。
/// </summary>
public interface ITrayFlyoutHost
{
    TrayStatus GetStatus();

    void ApplyMode(ThermalMode mode);

    void ShowWindow(string page);

    bool TrySetAutostart(bool enabled, out string? error);

    void RequestExit();
}
