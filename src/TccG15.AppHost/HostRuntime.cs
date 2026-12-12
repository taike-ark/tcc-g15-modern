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
using TccG15.Ui.ViewModels;
using TccG15.Ui.Views;

namespace TccG15.AppHost;

/// <summary>
/// 组合根:把 Core/Hardware/App/Ui 装配成一个进程,并承担「生命周期」的全部责任
/// (单实例、配置迁移、采样线程、托盘、热键、退出恢复)。
/// 所有对硬件的写都发生在这里,UI 只读到不可变快照。
/// </summary>
internal sealed class HostRuntime : IShellHost, IModeController, IDisposable
{
    private const int HotkeyId = 1;
    private const int HistoryCopyForOverview = 360;
    private const int HistoryCopyForHistoryPage = 7300;

    private readonly CliOptions _cli;
    private readonly Dispatcher _dispatcher;
    private readonly StopwatchClock _clock = new();
    private readonly Stopwatch _uptime = Stopwatch.StartNew();

    private readonly string _dataDirectory;
    private readonly RollingLog _log;
    private readonly JsonSettingsStore _store;
    private readonly SessionMarker _marker;

    private volatile AppSettings _settings;
    private string _fanCachePath = string.Empty;
    private SingleInstance? _singleInstance;
    private AwccDevice _device = null!;
    private IReadOnlyList<FanDescriptor> _fans = Array.Empty<FanDescriptor>();
    private FailSafeStateMachine _failSafe = null!;
    private ThermalSession _session = null!;
    private NvmlGpu? _gpuTemperature;
    private SamplingLoop? _loop;
    private WindowHotkeyBackend? _hotkeyBackend;
    private HotkeyService? _hotkey;
    private TrayService? _tray;
    private Shell? _shell;
    private ShellViewModel? _viewModel;

    private ThermalSnapshot _pendingSnapshot;
    private IReadOnlyList<HistorySample> _pendingHistory = Array.Empty<HistorySample>();
    private int _uiQueued;
    private long _perfLastLog = System.Diagnostics.Stopwatch.GetTimestamp();

    private int _errorBurst;
    private int _sampleLogIndex;
    private static readonly int[] SampleLogTicks = [3, 10, 20];
    private TimeSpan _lastErrorLogAt = TimeSpan.MinValue;
    private FailSafeState _lastFailSafeState = FailSafeState.Idle;
    private bool _autostartEnabled;
    private bool _allowExit;
    private bool _restarting;
    private bool _safeMode;
    private bool _usingSimulator;
    private bool _administrator;
    private bool _disposed;
    private System.Windows.Application? _application;

    public HostRuntime(CliOptions cli, Dispatcher dispatcher)
    {
        _cli = cli;
        _dispatcher = dispatcher;
        _dataDirectory = AppPaths.DataDirectory;
        _fanCachePath = Path.Combine(_dataDirectory, "fans.json");
        Directory.CreateDirectory(_dataDirectory);

        _log = new RollingLog(Path.Combine(AppPaths.LogDirectory, "app.log"));
        _store = new JsonSettingsStore(AppPaths.SettingsPath);
        _marker = new SessionMarker(AppPaths.SessionMarkerPath);
        _settings = new AppSettings();
    }

    public AppSettings Settings => _settings;

    public bool IsAdministrator => _administrator;

    public bool IsSimulated => _usingSimulator;

    public bool AutostartEnabled => _autostartEnabled;

    public string LogDirectory => AppPaths.LogDirectory;

    public string SettingsPath => _store.Path;

    public ShellViewModel ViewModel => _viewModel ?? throw new InvalidOperationException("UI 尚未创建。");

    public ThermalMode CurrentMode => _settings.Mode;

    /// <summary>启动整个运行时并创建主窗口。</summary>
    public void Start(System.Windows.Application application)
    {
        _application = application;
        _safeMode = _cli.SafeMode;
        _administrator = AdminCheck.IsAdministrator();
        _usingSimulator = _cli.Simulate;

        _log.Info($"=== TCC-G15 Modern 启动 (pid {Environment.ProcessId}, admin={_administrator}, autostart={_cli.Autostart}, elevated={_cli.Elevated}, simulate={_usingSimulator}, safe-mode={_safeMode}) ===");
        _log.Info($"程序路径:{Environment.ProcessPath}");
        _log.Info($"数据目录:{_dataDirectory}{(AppPaths.UsedFallback ? "(首选目录不可写,已回退)" : string.Empty)}");

        LoadSettings();
        _log.Info($"[启动打点] 配置 {_uptime.ElapsedMilliseconds} ms");
        AcquireSingleInstance();
        CreateDevice();
        _log.Info($"[启动打点] 硬件 {_uptime.ElapsedMilliseconds} ms");
        CreateSession();
        RestoreDirtyState();


        _viewModel = new ShellViewModel(this);
        string? cpuName = ReadCpuName();
        string? gpuName = ShortGpuName(_gpuTemperature?.Name);
        _viewModel.SetGpuName(gpuName);
        _viewModel.SetCpuName(cpuName);
        _log.Info($"设备:CPU {cpuName ?? "未知"} / GPU {gpuName ?? "未知(仅 AWCC)"}");
        _viewModel.PropertyChanged += OnViewModelPropertyChanged;
        _shell = CreateShell(_viewModel);
        _log.Info($"[启动打点] 窗口 {_uptime.ElapsedMilliseconds} ms");

        CreateTray();
        _log.Info($"[启动打点] 托盘 {_uptime.ElapsedMilliseconds} ms");

        // 热键只注册一次:失败也要能继续跑(旧版写死 F17,被占用时用户毫无感知)。
        ApplyRuntimeSettings(_settings, restartSampling: false);
        if (_settings.HotKeyEnabled && _hotkey is null)
        {
            Notify("快捷键不可用", _lastHotkeyError ?? "注册失败", warning: true);
        }

        StartSampling();

        if (!_cli.Minimized)
        {
            _shell.Show();
            _shell.Activate();
        }

        _log.Info($"启动完成:{_uptime.ElapsedMilliseconds} ms(风扇 {_fans.Count} 个,采样 {_settings.SamplePeriodMs} ms)");

        if (_settings.MigrationSource is not null)
        {
            Notify("已迁移旧版设置", "配置来自旧版 TCC-G15;原注册表键保持不动,随时可以退回去。");
        }

        if (!_administrator && !_usingSimulator)
        {
            Notify("未以管理员身份运行", "温度可能读不到、模式切换会被驱动拒绝。可在「设置」里一键提权重启。");
        }

        WarnAboutLegacyAutostart();
    }

    /// <summary>F6:旧版自启任务只提示一次,避免「双份常驻互相抢硬件」。</summary>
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

    private void LoadSettings()
    {
        AppSettings loaded = _store.Load();
        foreach (SettingsIssue issue in _store.LastLoadIssues)
        {
            _log.Warn($"配置:{issue.Field} - {issue.Message}");
        }

        // 首次运行:尝试迁移旧版 QSettings(只读,不删旧键)。
        if (loaded.MigrationSource is null)
        {
            var legacy = new LegacyQSettingsReader();
            if (legacy.HasLegacyData)
            {
                MigrationResult migrated = SettingsMigrator.FromLegacy(legacy);
                if (migrated.MigratedAnything)
                {
                    loaded = migrated.Settings with { MigrationSource = loaded.MigrationSource ?? "qsettings-1.6.x" };
                    _log.Info($"已从旧版 QSettings 迁移 {migrated.MigratedFields} 个字段。");
                    TrySave(loaded);
                }
                else
                {
                    _log.Info($"检测到旧版 QSettings({legacy.ResolvedPath}),但没有可迁移的字段。");
                }
            }
        }

        if (_cli.ImportSettingsPath is string importPath)
        {
            AppSettings? imported = JsonSettingsStore.TryLoadFrom(importPath, out string? importError);
            if (imported is not null)
            {
                loaded = imported;
                TrySave(loaded);
                _log.Info($"已导入配置:{importPath}");
            }
            else
            {
                _log.Warn("导入配置失败:" + importError);
            }
        }

        _settings = loaded;
    }

    private void AcquireSingleInstance()
    {
        _singleInstance = SingleInstance.TryAcquire();
        if (_singleInstance is null)
        {
            _log.Warn("检测到已有实例在运行,本次启动退出。");
            _ = MessageBox.Show(
                "TCC-G15 已经在运行(托盘区)。",
                "TCC-G15",
                MessageBoxButton.OK,
                MessageBoxImage.Information);
            Environment.Exit(0);
        }
    }

    private void CreateDevice()
    {
        IAwccChannel channel;
        if (_cli.Simulate)
        {
            var simulated = new SimulatedAwccChannel();
            simulated.TemperatureProvider = SimulatedTemperature;
            channel = simulated;
            _log.Info("使用模拟硬件通道(--simulate):温度按正弦波生成。");
        }
        else
        {
            ComAwccChannel? real = ComAwccChannel.TryOpen(out string? error);
            if (real is not null)
            {
                channel = real;
                _log.Info("已打开真实 WMI 通道 root\\WMI:AWCCWmiMethodFunction。");
            }
            else
            {
                channel = new UnavailableAwccChannel(error);
                _log.Error("无法打开 AWCC WMI 通道:" + error);
            }
        }

        _device = new AwccDevice(channel, _clock);

        // AWCC 在部分机型上不提供 GPU 温度(5510/3050 Ti 实测恒为 0),优先用 NVIDIA 驱动侧读数。
        _gpuTemperature = NvmlGpu.TryOpen(out string? nvmlError);
        _log.Info(_gpuTemperature is null
            ? $"GPU 温度源:AWCC({nvmlError})"
            : $"GPU 温度源:NVML({_gpuTemperature.Name ?? "未知型号"})");
        _fans = LoadOrDiscoverFans();
        _log.Info(_fans.Count == 0
            ? "没有发现风扇(驱动缺失或非 Dell 机器)。"
            : "发现 " + string.Join(", ", _fans.Select(f => $"fan{f.FanId}={f.Role}({f.RoleSource})")));
    }

    private IReadOnlyList<FanDescriptor> LoadOrDiscoverFans()
    {
        IReadOnlyList<FanTopologyEntry>? cached = _cli.RescanFans ? null : FanTopologyStore.TryLoad(_fanCachePath);
        if (cached is { Count: > 0 } && FanTopologyCache.Matches(_device, cached))
        {
            _log.Info($"风扇拓扑缓存命中({cached.Count} 个):{_fanCachePath}");
            return FanTopologyCache.Restore(cached);
        }

        IReadOnlyList<FanDescriptor> discovered = FanDiscovery.Discover(_device);
        if (discovered.Count > 0)
        {
            FanTopologyStore.Save(_fanCachePath, FanTopologyCache.Capture(discovered));
            _log.Info($"风扇扫描完成,已缓存 {discovered.Count} 个风扇:{_fanCachePath}");
        }

        return discovered;
    }

    private void CreateSession()
    {
        _failSafe = new FailSafeStateMachine(_clock, SettingsConversions.ToFailSafeOptions(_settings));
        var options = new ThermalSessionOptions
        {
            SamplePeriod = TimeSpan.FromMilliseconds(_settings.SamplePeriodMs),
            HistoryEnabled = _settings.HistoryEnabled,
        };

        _session = new ThermalSession(_device, _clock, this, _fans, _failSafe, options, _gpuTemperature);
        _session.SetCustomSpeeds(_settings.CpuFanSpeed, _settings.GpuFanSpeed);
        ApplyCurvesToSession(_settings);
    }

    /// <summary>上次崩溃/被杀会留下运行标记:先把模式恢复 Balanced,避免风扇被钉在自定义档位。</summary>
    private void RestoreDirtyState()
    {
        if (_marker.TryReadDirty(out ThermalMode previous))
        {
            _log.Warn($"检测到上次未正常退出(标记模式 {ThermalModes.ToLegacyName(previous)}),恢复 Balanced。");
            if (!_safeMode)
            {
                _device.SetMode(ThermalMode.Balanced);
                _settings = _settings with { Mode = ThermalMode.Balanced };
                TrySave(_settings);
            }

            _marker.Clear();
        }

        if (!_safeMode)
        {
            // 按配置应用一次当前模式(避免「配置说 G 模式,硬件却是固件默认」)。
            bool modeWriteOk = _device.SetMode(_settings.Mode);
            _log.Info($"模式写入 {ThermalModes.ToLegacyName(_settings.Mode)}:{(modeWriteOk ? "成功" : "失败")}," +
                      $"USTT(160)={(_device.UsttBalancedWorks is bool works ? (works ? "可用" : "不可用(回退 151)") : "未探测")}");
        }
        else
        {
            _log.Warn("安全模式:不写任何硬件(模式/占空比)。");
        }

        _marker.Begin(_settings.Mode);
    }



    private Shell CreateShell(ShellViewModel viewModel)
    {
        var shell = new Shell();
        shell.Attach(viewModel);

        if (_settings.WindowWidth is int width && _settings.WindowHeight is int height && width >= 960 && height >= 620)
        {
            shell.Width = width;
            shell.Height = height;
        }

        if (_settings.WindowX is int x && _settings.WindowY is int y)
        {
            shell.WindowStartupLocation = WindowStartupLocation.Manual;
            shell.Left = x;
            shell.Top = y;
        }

        shell.Closed += (_, _) =>
        {
            if (!_restarting && !_disposed)
            {
                Shutdown();
            }
        };

        return shell;
    }

    private void CreateTray()
    {
        _tray = new TrayService(ThemeManagerIsLight(), _usingSimulator);
        _tray.ShowRequested += (_, _) => ShowWindow("Overview");
        _tray.ToggleWindowRequested += (_, _) => ToggleWindow();
        _tray.CycleModeRequested += (_, _) => CycleMode();
        _tray.ModeRequested += (_, mode) => ApplyMode(mode);
        _tray.PageRequested += (_, page) => ShowWindow(page);
        _tray.ExitRequested += (_, _) => RequestExit();
        _tray.AutostartRequested += (_, enabled) =>
        {
            if (!TrySetAutostart(enabled, out string? error))
            {
                Notify("开机自启设置失败", error ?? "未知原因", warning: true);
            }
        };
        _tray.MenuOpened += (_, _) => _viewModel?.History.Apply(_session.Latest, _session.History?.Recent(HistoryCopyForHistoryPage));

        _autostartEnabled = AutostartTask.Exists(out _);
        _tray.SetAutostart(_autostartEnabled);
        _tray.Update(null, null, null, null, _settings.Mode, null, ThemeManagerIsLight(), "正在采样…");
    }

    private void StartSampling()
    {
        _loop = new SamplingLoop(
            _session,
            TimeSpan.FromMilliseconds(_settings.SamplePeriodMs),
            OnSnapshot,
            OnSamplingError,
            _clock);

        _loop.Start();
        _log.Info($"采样线程已启动,周期 {_settings.SamplePeriodMs} ms。");
    }

    private void RestartSampling()
    {
        SamplingLoop? old = _loop;
        _loop = null;
        old?.Stop();
        old?.Dispose();
        StartSampling();
    }

    // ── 采样回调(后台线程) ─────────────────────────────────────

    private void OnSnapshot(ThermalSnapshot snapshot)
    {
        _pendingSnapshot = snapshot;

        if (Interlocked.Exchange(ref _uiQueued, 1) == 0)
        {
            _dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(UpdateUi));
        }
    }

    private int CurrentHistoryCopySize(ShellViewModel viewModel)
    {
        if (_shell is not { IsVisible: true })
        {
            return 0;
        }

        return viewModel.CurrentPageKey == AppPage.History
            ? Math.Max(HistoryCopyForOverview, viewModel.History.RequiredSamples)
            : HistoryCopyForOverview;
    }

    private IReadOnlyList<HistorySample> RecentCurrentHistory()
    {
        ShellViewModel? viewModel = _viewModel;
        int size = viewModel is null ? HistoryCopyForOverview : CurrentHistoryCopySize(viewModel);
        return size > 0 ? _session.History?.Recent(size) ?? Array.Empty<HistorySample>() : Array.Empty<HistorySample>();
    }

    private void LogPerf(long uiStarted)
    {
        if (!_cli.Perf)
        {
            return;
        }

        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        if (System.Diagnostics.Stopwatch.GetElapsedTime(_perfLastLog, now).TotalSeconds < 10)
        {
            return;
        }

        _perfLastLog = now;
        double uiMs = System.Diagnostics.Stopwatch.GetElapsedTime(uiStarted, now).TotalMilliseconds;
        using var process = System.Diagnostics.Process.GetCurrentProcess();
        double glassAvg = TccG15.Ui.Controls.GlassBackdrop.SnapshotCount > 0
            ? TccG15.Ui.Controls.GlassBackdrop.TotalSnapshotMilliseconds / TccG15.Ui.Controls.GlassBackdrop.SnapshotCount
            : 0;
        _log.Info(
            $"[perf] ui={uiMs:0.0}ms glassLast={TccG15.Ui.Controls.GlassBackdrop.LastSnapshotMilliseconds:0.0}ms " +
            $"glassN={TccG15.Ui.Controls.GlassBackdrop.SnapshotCount} " +
            $"glassAvg={glassAvg:0.0}ms hist={_pendingHistory.Count} pts " +
            $"ws={process.WorkingSet64 / 1048576}MB gc0={GC.CollectionCount(0)} " +
            $"gc1={GC.CollectionCount(1)} gc2={GC.CollectionCount(2)} " +
            $"cpu={process.TotalProcessorTime.TotalSeconds:0.0}s");
    }

    private void UpdateUi()
    {
        Interlocked.Exchange(ref _uiQueued, 0);

        long uiStarted = System.Diagnostics.Stopwatch.GetTimestamp();
        ThermalSnapshot snapshot = _pendingSnapshot;
        ShellViewModel? viewModel = _viewModel;
        if (viewModel is null)
        {
            return;
        }

        // 历史快照在 UI 线程按「当前页所需点数」取,采样线程不再做无谓的大块拷贝。
        int copySize = CurrentHistoryCopySize(viewModel);
        _pendingHistory = copySize > 0
            ? _session.History?.Recent(copySize) ?? Array.Empty<HistorySample>()
            : Array.Empty<HistorySample>();

        string samplingText = _loop is { IsRunning: true } loop
            ? $"{1000.0 / loop.Period.TotalMilliseconds:0.#} Hz · 已采样 {loop.Stats.Ticks} 次"
            : "采样未运行";

        if (_loop?.Watchdog.IsStalled == true)
        {
            samplingText = "采样线程无响应(看门狗)";
        }

        viewModel.ApplySnapshot(snapshot, _pendingHistory, samplingText);
        LogPerf(uiStarted);

        // 采样快照点:3/10/20 tick 各记一行(真机支持/排障用,验证占空比是否真的改变了转速)。
        if (_loop is { } sampleLoop)
        {
            long ticks = sampleLoop.Stats.Ticks;
            while (_sampleLogIndex < SampleLogTicks.Length && ticks >= SampleLogTicks[_sampleLogIndex])
            {
                _log.Info(
                    $"采样 tick {ticks}:CPU {FormatSample(snapshot.CpuC, snapshot.CpuRpm, snapshot.CpuFanPercent)}," +
                    $"GPU {FormatSample(snapshot.GpuC, snapshot.GpuRpm, snapshot.GpuFanPercent)}," +
                    $"模式 {ThermalModes.ToLegacyName(snapshot.Mode)},通道 {snapshot.Health}," +
                    $"占空比 CPU {snapshot.CpuFanSpeed?.ToString(CultureInfo.InvariantCulture) ?? "--"} / GPU {snapshot.GpuFanSpeed?.ToString(CultureInfo.InvariantCulture) ?? "--"}");
                _sampleLogIndex++;
            }
        }

        _tray?.Update(
            snapshot.CpuC,
            snapshot.GpuC,
            snapshot.CpuRpm,
            snapshot.GpuRpm,
            snapshot.Mode,
            _settings.CurveEnabled ? _settings.CurvePreset : null,
            ThemeManagerIsLight(),
            UiText.HealthLabel(snapshot.Health));

        if (snapshot.FailSafeState == FailSafeState.Tripped && _lastFailSafeState != FailSafeState.Tripped)
        {
            if (_settings.NotifyOnFailSafe)
            {
                Notify(
                    "失效保护已触发",
                    $"温度超限,已强制切到 G 模式(CPU {TempText(snapshot.CpuC)} / GPU {TempText(snapshot.GpuC)})。",
                    warning: true);
            }

            _log.Warn($"失效保护触发:CPU {TempText(snapshot.CpuC)} / GPU {TempText(snapshot.GpuC)}。");
        }
        else if (_lastFailSafeState == FailSafeState.Tripped && snapshot.FailSafeState != FailSafeState.Tripped)
        {
            if (_settings.NotifyOnFailSafe)
            {
                Notify("失效保护已复位", $"温度回落,已恢复到 {UiText.ModeLabel(snapshot.Mode)} 模式。");
            }

            _log.Info("失效保护复位。");
        }

        _lastFailSafeState = snapshot.FailSafeState;
    }

    private static string FormatSample(int? temp, int? rpm, int? percent) =>
        $"{temp?.ToString(CultureInfo.InvariantCulture) ?? "--"}℃/{rpm?.ToString("N0", CultureInfo.InvariantCulture) ?? "--"}RPM/{percent?.ToString(CultureInfo.InvariantCulture) ?? "--"}%";

    private void OnSamplingError(Exception error)
    {
        TimeSpan now = _clock.Now;
        _errorBurst++;

        // 采样本该永不失败;真失败时别刷爆日志:前 5 次逐条记,之后每 60 s 一条。
        bool shouldLog = _errorBurst <= 5 || (now - _lastErrorLogAt) > TimeSpan.FromSeconds(60);
        if (!shouldLog)
        {
            return;
        }

        _lastErrorLogAt = now;
        _log.Error($"采样异常(第 {_errorBurst} 次):{error.GetType().Name}: {error.Message}");
    }

    private void OnViewModelPropertyChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(ShellViewModel.CurrentPage) && _viewModel?.CurrentPageKey == AppPage.History)
        {
            _viewModel.History.Apply(_session.Latest, _session.History?.Recent(_viewModel.History.RequiredSamples));
        }
    }

    // ── IModeController(采样线程也会调用) ──────────────────────

    public bool TryApplyMode(ThermalMode mode)
    {
        if (_safeMode)
        {
            _log.Warn($"安全模式:拒绝切换模式 {mode}。");
            return false;
        }

        bool ok = _device.SetMode(mode);
        if (!ok)
        {
            _log.Warn($"切换模式失败:{mode}(通道 {_device.Health})。");
            return false;
        }

        _settings = _settings with { Mode = mode };
        _failSafe.NotifyUserModeChanged(mode);
        _marker.Begin(mode);
        TrySave(_settings);
        _log.Info($"模式切换为 {ThermalModes.ToLegacyName(mode)}。");
        return true;
    }

    // ── IShellHost ──────────────────────────────────────────

    public void ApplyMode(ThermalMode mode)
    {
        // 自定义模式的语义是「按曲线调速」：任何入口切到 Custom 都保证曲线控制已启用。
        if (mode == ThermalMode.Custom && !_settings.CurveEnabled)
        {
            ApplySettings(_settings with { CurveEnabled = true });
        }

        if (TryApplyMode(mode))
        {
            _viewModel?.ApplySnapshot(_session.Latest, RecentCurrentHistory(), "手动切换");
            _tray?.SetModeChecks(mode);
        }
        else
        {
            Notify("模式切换失败", _safeMode ? "当前处于安全模式(只读)。" : "驱动拒绝了写入,请检查是否以管理员身份运行。", warning: true);
        }
    }

    public void ApplySettings(AppSettings settings)
    {
        SettingsNormalizationResult normalized = SettingsNormalizer.Normalize(settings);
        foreach (SettingsIssue issue in normalized.Issues)
        {
            _log.Warn($"配置被修正:{issue.Field} - {issue.Message}");
        }

        AppSettings previous = _settings;
        _settings = normalized.Settings;
        TrySave(_settings);
        ApplyRuntimeSettings(_settings, restartSampling: previous.SamplePeriodMs != _settings.SamplePeriodMs);
        _viewModel?.ApplySettings(_settings);
        _viewModel?.ApplySnapshot(_session.Latest, RecentCurrentHistory(), "设置已生效");
        _log.Info("设置已保存并应用。");
    }

    private void ApplyRuntimeSettings(AppSettings settings, bool restartSampling)
    {
        _failSafe.Configure(SettingsConversions.ToFailSafeOptions(settings));
        _session.SetCustomSpeeds(settings.CpuFanSpeed, settings.GpuFanSpeed);
        ApplyCurvesToSession(settings);

        if (_viewModel is not null && _viewModel.Theme != settings.Theme)
        {
            _viewModel.Theme = settings.Theme;
        }

        if (settings.HotKeyEnabled)
        {
            if (_hotkey is null || _hotkey.VirtualKey != settings.HotKeyVk || (int)_hotkey.Modifiers != settings.HotKeyModifiers)
            {
                RegisterHotkey(settings.HotKeyVk, (HotkeyModifiers)settings.HotKeyModifiers, notify: false);
            }
        }
        else
        {
            _hotkey?.Unregister();
        }

        if (restartSampling)
        {
            RestartSampling();
            _log.Info($"采样周期改为 {settings.SamplePeriodMs} ms。");
        }
    }

    private void ApplyCurvesToSession(AppSettings settings)
    {
        foreach (FanDescriptor fan in _fans)
        {
            if (fan.Role is not (FanRole.Cpu or FanRole.Gpu))
            {
                continue;
            }

            if (!settings.CurveEnabled)
            {
                _session.SetCurve(fan.FanId, null);
                continue;
            }

            FanCurve curve = SettingsConversions.ForRole(settings, fan.Role);
            _session.SetCurve(fan.FanId, curve);
        }
    }

    public string? ApplyCustomCurve(FanCurve cpu, FanCurve gpu)
    {
        ArgumentNullException.ThrowIfNull(cpu);
        ArgumentNullException.ThrowIfNull(gpu);

        if (_safeMode)
        {
            return "当前处于安全模式(只读),无法切换到自定义模式。";
        }

        AppSettings updated = _settings with
        {
            CurveEnabled = true,
            CpuCurve = SettingsConversions.ToPoints(cpu),
            GpuCurve = SettingsConversions.ToPoints(gpu),
        };

        ApplySettings(updated);

        if (!TryApplyMode(ThermalMode.Custom))
        {
            _log.Warn("自定义模式写入失败:曲线已保存,但驱动拒绝切换。");
            return "曲线已保存,但驱动拒绝切到自定义模式。可稍后重试,或先改用均衡/G 模式。";
        }

        _viewModel?.ApplySnapshot(_session.Latest, RecentCurrentHistory(), "自定义曲线已生效");
        _tray?.SetModeChecks(ThermalMode.Custom);

        ThermalSnapshot latest = _session.Latest;
        _log.Info(
            $"自定义曲线已生效:CPU {DutyText(latest.CpuC, updated, FanRole.Cpu)} / " +
            $"GPU {DutyText(latest.GpuC, updated, FanRole.Gpu)}。");
        return null;
    }

    private static string DutyText(int? tempC, AppSettings settings, FanRole role)
    {
        if (tempC is not int temp)
        {
            return "--";
        }

        FanCurve curve = SettingsConversions.ForRole(settings, role);
        int duty = new CurveEvaluator(curve).Interpolate(temp);
        return $"{temp}℃→{duty * 100 / 255}%";
    }

    public void ApplyCurve(FanRole role, FanCurve? curve)
    {
        AppSettings updated = curve is null
            ? _settings with { CurveEnabled = false }
            : role == FanRole.Cpu
                ? _settings with { CurveEnabled = true, CpuCurve = SettingsConversions.ToPoints(curve) }
                : _settings with { CurveEnabled = true, GpuCurve = SettingsConversions.ToPoints(curve) };

        _settings = updated;
        TrySave(updated);
        ApplyCurvesToSession(updated);
        _viewModel?.ApplySettings(updated);
        _log.Info($"曲线已保存({role}):{(curve is null ? "清除" : curve.Points.Count + " 个节点")}。");
    }

    public bool TrySetAutostart(bool enabled, out string? error)
    {
        string? exePath = Environment.ProcessPath;
        if (string.IsNullOrEmpty(exePath) || !exePath.EndsWith(".exe", StringComparison.OrdinalIgnoreCase))
        {
            error = "当前进程不是 .exe,无法注册开机自启。";
            return false;
        }

        bool ok = enabled
            ? AutostartTask.TryCreate(exePath, out string output)
            : AutostartTask.TryDelete(out output);

        if (!ok)
        {
            error = output;
            _log.Warn($"自启{(enabled ? "启用" : "禁用")}失败:{output}");
            return false;
        }

        _autostartEnabled = enabled;
        _tray?.SetAutostart(enabled);
        _log.Info($"自启已{(enabled ? "启用" : "禁用")}。");
        error = null;
        return true;
    }

    public string? TrySetHotkey(int virtualKey, int modifiers)
    {
        HotkeyService? previous = _hotkey;
        _hotkey = null;
        previous?.Dispose();

        if (!RegisterHotkey(virtualKey, (HotkeyModifiers)modifiers, notify: false))
        {
            // 回滚到旧的热键,避免用户「改了却是没有热键」。
            RegisterHotkey(previous?.VirtualKey ?? HotkeyService.DefaultHotkeyVirtualKey,
                previous is null ? HotkeyModifiers.None : previous.Modifiers,
                notify: false);
            return _lastHotkeyError ?? "注册失败。";
        }

        _settings = _settings with { HotKeyVk = virtualKey, HotKeyModifiers = modifiers, HotKeyEnabled = true };
        TrySave(_settings);
        _viewModel?.Settings.Apply(_settings);
        return null;
    }

    private string? _lastHotkeyError;

    private bool RegisterHotkey(int virtualKey, HotkeyModifiers modifiers, bool notify)
    {
        _hotkeyBackend ??= new WindowHotkeyBackend();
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

    private static string RoleSourceText(FanRoleSource source) => source switch
    {
        FanRoleSource.Sensor => "关联传感器",
        FanRoleSource.Hint => "机型提示表",
        FanRoleSource.Conflict => "证据冲突",
        _ => "未知",
    };

    private static string FormatTemperature(int? value) => value is int v ? $"{v} ℃" : "--";

    private static string TempText(int? value) => value is int v ? $"{v} ℃" : "--";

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

    public void OpenFolder(string path)
    {
        try
        {
            Directory.CreateDirectory(path);
            Process.Start(new ProcessStartInfo("explorer.exe", $"\"{path}\"") { UseShellExecute = true });
        }
        catch (Exception ex) when (ex is IOException or System.ComponentModel.Win32Exception)
        {
            _log.Warn("打开目录失败:" + ex.Message);
        }
    }

    public bool RequestClose()
    {
        if (_allowExit)
        {
            return true;
        }

        bool? preference = _settings.MinimizeOnClose;
        if (preference is null)
        {
            preference = AskMinimizePreference();
            _settings = _settings with { MinimizeOnClose = preference };
            TrySave(_settings);
        }

        if (preference == true)
        {
            _dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(() =>
            {
                SaveWindowGeometry();
                _shell?.Hide();
                _tray?.ShowBalloon("TCC-G15 仍在运行", "采样与失效保护继续在后台工作;从托盘图标可以重新打开。");
            }));
            return false;
        }

        return true;
    }

    private bool? AskMinimizePreference()
    {
        MessageBoxResult result = MessageBox.Show(
            "关闭窗口时最小化到托盘(后台继续监控温度)?\n\n选「否」则关闭窗口即退出程序。",
            "TCC-G15",
            MessageBoxButton.YesNoCancel,
            MessageBoxImage.Question);

        return result switch
        {
            MessageBoxResult.Yes => true,
            MessageBoxResult.No => false,
            _ => true,
        };
    }

    public void Shutdown()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        _allowExit = true;
        _log.Info("正在退出…");

        try
        {
            _loop?.Stop();
            _loop?.Dispose();
            _loop = null;

            _hotkey?.Dispose();
            _hotkey = null;
            _hotkeyBackend?.Dispose();
            _hotkeyBackend = null;

            _tray?.Dispose();
            _tray = null;

            SaveWindowGeometry();

            // 退出恢复:不能把风扇留在自定义占空比上(旧版也没有做到,新版必须做)。
            if (!_safeMode)
            {
                _device.SetMode(ThermalMode.Balanced);
            }

            _marker.Clear();
            _session.History?.Clear();
            _device.Dispose();
            _gpuTemperature?.Dispose();
            _gpuTemperature = null;
            _singleInstance?.Dispose();
            _singleInstance = null;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            _log.Error("退出清理异常:" + ex);
        }
        finally
        {
            _log.Info($"=== 退出完成(运行 {_uptime.Elapsed:hh\\:mm\\:ss}) ===");
            _log.Dispose();
            _application?.Shutdown();
        }
    }

    public void ShowWindow(string page)
    {
        if (_shell is null)
        {
            return;
        }

        if (_viewModel is not null && Enum.TryParse(page, ignoreCase: true, out AppPage parsed))
        {
            _viewModel.CurrentPageKey = parsed;
        }

        _shell.Show();
        _shell.WindowState = _shell.WindowState == WindowState.Minimized ? WindowState.Normal : _shell.WindowState;
        _shell.Activate();
        _shell.Topmost = true;
        _shell.Topmost = false;
        _shell.Focus();
    }

    private void ToggleWindow()
    {
        if (_shell is null)
        {
            return;
        }

        if (_shell.IsVisible && _shell.WindowState != WindowState.Minimized)
        {
            _shell.Hide();
        }
        else
        {
            ShowWindow(_viewModel?.CurrentPageKey.ToString() ?? "Overview");
        }
    }

    private void RequestExit()
    {
        _allowExit = true;
        _shell?.AllowClose();
        _dispatcher.BeginInvoke(DispatcherPriority.Normal, new Action(() =>
        {
            _shell?.Close();
            Shutdown();
        }));
    }

    private void SaveWindowGeometry()
    {
        if (_shell is null)
        {
            return;
        }

        (double left, double top, double width, double height) = _shell.CurrentBounds;
        _settings = _settings with
        {
            WindowX = (int)Math.Round(left),
            WindowY = (int)Math.Round(top),
            WindowWidth = (int)Math.Round(width),
            WindowHeight = (int)Math.Round(height),
        };
        TrySave(_settings);
    }

    private void TrySave(AppSettings settings)
    {
        try
        {
            _store.Save(settings);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            _log.Warn("保存配置失败:" + ex.Message);
        }
    }

    /// <summary>给宿主层(未处理异常兜底)用的日志入口。</summary>
    public void LogError(string message) => _log.Error(message);

    private void Notify(string title, string message, bool warning = false)
    {
        if (_tray is not null)
        {
            _tray.ShowBalloon(title, message, warning);
        }
    }

    private static bool ThemeManagerIsLight()
    {
        try
        {
            return TccG15.Ui.Theming.ThemeManager.IsSystemLight();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            return false;
        }
    }

    private int? SimulatedTemperature(int sensorId)
    {
        double phase = _clock.Now.TotalSeconds / 90.0;
        return sensorId switch
        {
            1 => (int)Math.Round(62 + (11 * Math.Sin(phase))),
            6 => (int)Math.Round(55 + (9 * Math.Sin(phase + 0.8))),
            _ => null,
        };
    }

    public void Dispose()
    {
        if (!_disposed)
        {
            Shutdown();
        }
    }
}
