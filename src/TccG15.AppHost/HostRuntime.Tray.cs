using System.Diagnostics;
using System.Globalization;
using System.Text;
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
using TccG15.Ui.Tray;
using TccG15.Ui.ViewModels;
using TccG15.Ui.Views;

namespace TccG15.AppHost;

internal sealed partial class HostRuntime
{
    private bool RegisterHotkey(int virtualKey, HotkeyModifiers modifiers, bool notify)
    {
        _hotkeyBackend ??= new WindowHotkeyBackend();

        // 统一入口:先释放旧实例,避免旧 service 继续持有宿主回调。
        _hotkey?.Dispose();
        _hotkey = null;

        var service = new HotkeyService(_hotkeyBackend, virtualKey, ToggleModeFromHotkey, modifiers, HotkeyId);

        if (service.TryRegister(out string? error))
        {
            _hotkey = service;
            _lastHotkeyError = null;
            _log.Info($"热键已注册:{modifiers}+0x{virtualKey:X2}。");
            return true;
        }

        _lastHotkeyError = error;
        service.Dispose();
        _log.Warn("热键注册失败:" + error);
        if (notify)
        {
            Notify("快捷键不可用", error ?? "注册失败", warning: true);
        }

        return false;
    }


    private void ToggleModeFromHotkey()
    {
        // 热键在消息窗口线程(UI 线程)触发,可以安全地直接走 UI 路径。
        ThermalMode next = _settings.Mode == ThermalMode.GMode ? ThermalMode.Balanced : ThermalMode.GMode;
        ApplyMode(next);
        Notify(
            "已切换模式",
            $"{UiText.ModeLabel(next)} · CPU {_session.Latest.CpuC?.ToString(CultureInfo.InvariantCulture) ?? "--"} ℃ / " +
            $"GPU {_session.Latest.GpuC?.ToString(CultureInfo.InvariantCulture) ?? "--"} ℃");
    }


    private void CycleMode()
    {
        ThermalMode next = _settings.Mode switch
        {
            ThermalMode.Custom => ThermalMode.Balanced,
            ThermalMode.Balanced => ThermalMode.GMode,
            _ => ThermalMode.Custom,
        };

        ApplyMode(next);
    }


    public string? TrySetHotkey(int virtualKey, int modifiers)
    {
        HotkeyService? previous = _hotkey;
        _hotkey = null;
        previous?.Dispose();

        if (!RegisterHotkey(virtualKey, (HotkeyModifiers)modifiers, notify: false))
        {
            string failure = _lastHotkeyError ?? "注册失败。";

            // 回滚到旧的热键,避免用户「改了却是没有热键」。
            RegisterHotkey(previous?.VirtualKey ?? HotkeyService.DefaultHotkeyVirtualKey,
                previous is null ? HotkeyModifiers.None : previous.Modifiers,
                notify: false);
            return failure;
        }

        _settings = _settings with { HotKeyVk = virtualKey, HotKeyModifiers = modifiers, HotKeyEnabled = true };
        TrySave(_settings);
        _viewModel?.Settings.Apply(_settings);
        return null;
    }


    private void WarnAboutLegacyAutostart()
    {
        if (_settings.LegacyTaskNoticed || !LegacyTaskProbe.Exists())
        {
            return;
        }

        _log.Warn("检测到旧版自启任务 TCC_G15,可能与新版重复常驻。");
        Notify(
            "检测到旧版自启任务",
            "任务计划里还有旧版 TCC_G15。建议在「任务计划程序」中禁用,避免两个程序同时控制风扇。",
            warning: true);

        _settings = _settings with { LegacyTaskNoticed = true };
        TrySave(_settings);
    }

    // ── 启动步骤 ────────────────────────────────────────────────


    private void CreateTray()
    {
        _tray = new TrayService(ThemeManagerIsLight(), _usingSimulator);
        _tray.ShowRequested += (_, _) => ShowWindow("Overview");
        _tray.ToggleWindowRequested += (_, _) => ToggleWindow();
        _tray.CycleModeRequested += (_, _) => CycleMode();
        _tray.MenuRequested += (_, _) => _trayFlyout?.Show();

        _autostartEnabled = AutostartTask.Exists(out _);
        _trayFlyout = new TrayFlyoutController(this, _dispatcher);
        _tray.Update(null, null, null, null, _settings.Mode, null, ThemeManagerIsLight(), "正在采样…");
    }


    TrayStatus ITrayFlyoutHost.GetStatus()
    {
        ThermalSnapshot snapshot = _session.Latest;
        return new TrayStatus(
            snapshot.CpuC,
            snapshot.GpuC,
            snapshot.CpuRpm,
            snapshot.GpuRpm,
            _settings.Mode,
            _settings.CurveEnabled ? _settings.CurvePreset : null,
            UiText.HealthLabel(snapshot.Health),
            _autostartEnabled,
            _usingSimulator);
    }

    void ITrayFlyoutHost.ApplyMode(ThermalMode mode) => ApplyMode(mode);

    void ITrayFlyoutHost.ShowWindow(string page) => ShowWindow(page);

    bool ITrayFlyoutHost.TrySetAutostart(bool enabled, out string? error) =>
        TrySetAutostart(enabled, out error);

    void ITrayFlyoutHost.RequestExit() => RequestExit();

    public bool TrySetAutostart(bool enabled, out string? error)
    {
        string? exePath = Environment.ProcessPath;
        if (string.IsNullOrEmpty(exePath) || !exePath.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
        {
            error = "当前进程不是 .exe,无法注册开机自启。";
            return false;
        }

        bool ok = enabled
            ? AutostartTask.TryCreate(exePath, out string output, AppPaths.DataDirectory)
            : AutostartTask.TryDelete(out output);

        if (!ok)
        {
            error = output;
            _log.Warn($"自启{(enabled ? "启用" : "禁用")}失败:{output}");
            return false;
        }

        _autostartEnabled = enabled;

        _log.Info($"自启已{(enabled ? "启用" : "禁用")}。");
        error = null;
        return true;
    }


}
