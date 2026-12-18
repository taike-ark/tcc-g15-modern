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

/// <summary>
/// 组合根:把 Core/Hardware/App/Ui 装配成一个进程,并承担「生命周期」的全部责任
/// (单实例、配置迁移、采样线程、托盘、热键、退出恢复)。
/// 所有对硬件的写都发生在这里,UI 只读到不可变快照。
/// </summary>
internal sealed partial class HostRuntime : IShellHost, IModeController, ITrayFlyoutHost, IDisposable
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
    private TrayFlyoutController? _trayFlyout;
    private Shell? _shell;
    private ShellViewModel? _viewModel;

    private ThermalSnapshot _pendingSnapshot = ThermalSnapshot.Empty;
    private ThermalSnapshot _lastPublishedSnapshot = ThermalSnapshot.Empty;
    private int _snapshotSequence;
    private IReadOnlyList<HistorySample> _pendingHistory = Array.Empty<HistorySample>();
    private int _uiQueued;
    private long _perfLastLog = System.Diagnostics.Stopwatch.GetTimestamp();

    private int _errorBurst;
    private bool _samplingWarningActive;
    private bool _lastRestorePending;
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
        _viewModel.SetFanSensors(
            _fans.FirstOrDefault(f => f.Role == FanRole.Cpu)?.SensorIds.Count,
            _fans.FirstOrDefault(f => f.Role == FanRole.Gpu)?.SensorIds.Count);
        (string? deviceName, string? biosVersion) = ReadSystemIdentity();
        _viewModel.SetDeviceInfo(deviceName, biosVersion);
        _log.Info($"设备:{deviceName ?? "未知"} / BIOS {biosVersion ?? "未知"} / CPU {cpuName ?? "未知"} / GPU {gpuName ?? "未知(仅 AWCC)"}");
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

        _settings = ClampWindowToScreen(loaded);
    }

    private AppSettings ClampWindowToScreen(AppSettings settings)
    {
        if (settings.WindowX is not int x || settings.WindowY is not int y)
        {
            return settings;
        }

        int width = settings.WindowWidth ?? 1080;
        int height = settings.WindowHeight ?? 680;
        double left = SystemParameters.VirtualScreenLeft;
        double top = SystemParameters.VirtualScreenTop;
        double right = left + SystemParameters.VirtualScreenWidth;
        double bottom = top + SystemParameters.VirtualScreenHeight;
        bool intersects = x < right && (x + width) > left && y < bottom && (y + height) > top;
        if (intersects)
        {
            return settings;
        }

        _log.Warn($"窗口位置 ({x},{y}) 不在任何屏幕内,已改为居中。");
        return settings with { WindowX = null, WindowY = null };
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

        // AWCC 在部分机型上不提供 GPU 温度(该机型/RTX 30 系 Laptop 实测恒为 0),优先用 NVIDIA 驱动侧读数。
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

        if (!_marker.Begin(_settings.Mode))
        {
            _log.Warn("写入运行标记失败,崩溃后的模式恢复能力将受影响。");
        }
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
        // seqlock:写期间为奇数版本,UI 读到奇数或版本变化就重读,避免 13 字段撕裂。
        Interlocked.Increment(ref _snapshotSequence);
        _pendingSnapshot = snapshot;
        Interlocked.Increment(ref _snapshotSequence);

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

    private ThermalSnapshot ReadPendingSnapshot()
    {
        // 有界自旋:写入线程若在两次 Increment 之间被长时间挂起,不能把 UI 线程永久卡住。
        for (int attempt = 0; attempt < 8; attempt++)
        {
            int before = Volatile.Read(ref _snapshotSequence);
            if ((before & 1) != 0)
            {
                Thread.SpinWait(1);
                continue;
            }

            ThermalSnapshot snapshot = _pendingSnapshot;
            int after = Volatile.Read(ref _snapshotSequence);
            if (before == after)
            {
                _lastPublishedSnapshot = snapshot;
                return snapshot;
            }
        }

        return _lastPublishedSnapshot;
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
        ThermalSnapshot snapshot = ReadPendingSnapshot();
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

        int consecutiveErrors = _session.ConsecutiveErrors;
        bool restorePending = _session.RestorePending;
        if (consecutiveErrors > 0)
        {
            samplingText += $" · 采样异常(连续 {consecutiveErrors} 次)";
            if (consecutiveErrors >= 3 && !_samplingWarningActive)
            {
                _samplingWarningActive = true;
                _log.Warn($"采样连续失败 {consecutiveErrors} 次:风扇控制已失去数据基础。");
            }
        }
        else if (_samplingWarningActive)
        {
            _samplingWarningActive = false;
            _log.Info("采样已恢复。");
        }

        if (restorePending)
        {
            samplingText += " · 待恢复模式";
        }
        else if (_lastRestorePending)
        {
            _log.Info("通道恢复,目标模式已写回硬件。");
        }

        _lastRestorePending = restorePending;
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

    public bool TryApplyMode(ThermalMode mode, bool userInitiated = true)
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
        if (userInitiated)
        {
            // 只有用户主动切换才取消「复位时恢复原模式」;失效保护内部写 G 模式不能取消。
            _failSafe.NotifyUserModeChanged(mode);
        }
        if (!_marker.Begin(mode))
        {
            _log.Warn("写入运行标记失败,崩溃后的模式恢复能力将受影响。");
        }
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
            // 关闭时必须真正释放并置空,否则「关→开」会因为字段仍非 null 而永远不再注册。
            _hotkey?.Dispose();
            _hotkey = null;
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

    private string? _lastHotkeyError;

    public void OpenFolder(string path)
    {
        try
        {
            Directory.CreateDirectory(path);
            var info = new ProcessStartInfo("explorer.exe")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
            };
            info.ArgumentList.Add(path);
            Process.Start(info);
        }
        catch (Exception ex) when (ex is IOException or System.ComponentModel.Win32Exception)
        {
            _log.Warn("打开目录失败:" + ex.Message);
        }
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

        // 每一步独立保护:前面的清理失败(文件 IO、COM、托盘)不能跳过
        // 关键的「恢复 Balanced」,也不能阻止 finally 里的进程退出。
        void Step(Action action, string label)
        {
            try
            {
                action();
            }
            catch (Exception ex) when (ex is not OutOfMemoryException)
            {
                _log.Warn($"退出清理失败({label}):{ex.Message}");
            }
        }

        Step(() =>
        {
            _loop?.Stop();
            _loop?.Dispose();
            _loop = null;
        }, "采样循环");
        Step(() =>
        {
            _hotkey?.Dispose();
            _hotkey = null;
        }, "热键");
        Step(() =>
        {
            _hotkeyBackend?.Dispose();
            _hotkeyBackend = null;
        }, "热键后端");
        Step(() => TccG15.Ui.Theming.ThemeManager.StopWatching(), "主题监听");
        Step(() =>
        {
            _tray?.Dispose();
            _tray = null;
        }, "托盘");
        Step(SaveWindowGeometry, "保存窗口位置");

        // 退出恢复:不能把风扇留在自定义占空比上。单独保护,并只在恢复成功后清标记;
        // 失败则留下 session.marker,下次启动 RestoreDirtyState 会再试 Balanced。
        bool restored = true;
        if (!_safeMode)
        {
            try
            {
                restored = _device.SetMode(ThermalMode.Balanced);
                if (!restored)
                {
                    _log.Error("退出恢复 Balanced 失败(驱动拒绝写入),保留运行标记。");
                }
            }
            catch (Exception ex) when (ex is not OutOfMemoryException)
            {
                restored = false;
                _log.Error("退出恢复 Balanced 异常:" + ex);
            }
        }

        if (restored)
        {
            Step(_marker.Clear, "清除运行标记");
        }
        else
        {
            _log.Warn("恢复未成功,保留运行标记;下次启动会重试 Balanced。");
        }

        Step(() => _session.History?.Clear(), "清理历史");
        Step(() => _device.Dispose(), "释放硬件通道");
        Step(() =>
        {
            _gpuTemperature?.Dispose();
            _gpuTemperature = null;
        }, "释放 NVML");
        Step(() =>
        {
            _singleInstance?.Dispose();
            _singleInstance = null;
        }, "释放单实例");

        try
        {
            _log.Info($"=== 退出完成(运行 {_uptime.Elapsed:hh\\:mm\\:ss}) ===");
            _log.Dispose();
        }
        catch (Exception)
        {
            // 日志释放失败不能挡住进程退出。
        }

        _application?.Shutdown();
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
