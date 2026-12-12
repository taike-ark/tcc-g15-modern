using TccG15.Core.History;
using TccG15.Core.Session;
using TccG15.Core.Protocol;
using TccG15.Core.Settings;
using TccG15.Ui.Theming;

namespace TccG15.Ui.ViewModels;

public enum AppPage
{
    Overview = 0,
    Curve = 1,
    History = 2,
    Settings = 3,
    Diagnostics = 4,
}

/// <summary>尚未实现的页面的占位(诚实地显示「下一步」,而不是假装有数据)。</summary>
public sealed class PlaceholderViewModel(string title, string detail) : ObservableObject
{
    public string Title { get; } = title;

    public string Detail { get; } = detail;
}

/// <summary>
/// 外壳 ViewModel:导航、状态栏、主题,以及把一次快照分发到各页面。
/// 一个快照进来只更新**当前可见页**和自己的状态栏,避免后台页面白跑绑定。
/// </summary>
public sealed class ShellViewModel : ObservableObject
{
    private readonly IShellHost _host;
    private readonly RelayCommand<string> _navigateCommand;
    private readonly RelayCommand _closeCommand;
    private readonly RelayCommand _cycleModeCommand;
    private readonly RelayCommand _openCustomCommand;

    private AppPage _page = AppPage.Overview;
    private ThemePreference _theme;
    private string _statusLeft = "正在启动…";
    private string _statusRight = string.Empty;
    private string _failSafeStatus = "失效保护:未知";
    private string _healthStatus = "设备:未知";
    private string _samplingStatus = "采样:未启动";
    private bool _deviceUsable = true;

    public ShellViewModel(IShellHost host)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
        _theme = host.Settings.Theme;
        Overview = new OverviewViewModel(host);
        History = new HistoryViewModel(host);
        Curve = new CurveViewModel(host);
        Settings = new SettingsViewModel(host, this);
        Diagnostics = new DiagnosticsViewModel(host);

        _navigateCommand = new RelayCommand<string>(parameter =>
        {
            if (parameter is not null && Enum.TryParse(parameter, ignoreCase: true, out AppPage page))
            {
                CurrentPageKey = page;
            }
        });

        _closeCommand = new RelayCommand(() => _host.RequestClose());
        _openCustomCommand = new RelayCommand(() => CustomCurveRequested?.Invoke(this, EventArgs.Empty));

        _cycleModeCommand = new RelayCommand(() =>
        {
            ThermalMode next = Overview.Mode == ThermalMode.GMode ? ThermalMode.Balanced : ThermalMode.GMode;
            _host.ApplyMode(next);
        });

        _glassEnabled = host.Settings.GlassEnabled;
        _motionEnabled = host.Settings.MotionEnabled;
        Overview.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName == nameof(OverviewViewModel.Mode))
            {
                OnPropertyChanged(nameof(FabTooltip));
                OnPropertyChanged(nameof(FabGlow));
            }
        };
    }

    public OverviewViewModel Overview { get; }

    public HistoryViewModel History { get; }

    public CurveViewModel Curve { get; }

    public SettingsViewModel Settings { get; }

    public DiagnosticsViewModel Diagnostics { get; }

    public RelayCommand<string> NavigateCommand => _navigateCommand;

    public RelayCommand CloseCommand => _closeCommand;

    /// <summary>悬浮操作按钮：在「均衡 ↔ G 模式」之间切换(与全局热键语义一致)。</summary>
    public RelayCommand CycleModeCommand => _cycleModeCommand;

    /// <summary>打开「自定义风扇曲线」二级弹窗(不直接切模式,应用成功后才切)。</summary>
    public RelayCommand OpenCustomCommand => _openCustomCommand;

    /// <summary>Shell 负责弹窗的显示与结果处理;ViewModel 只发请求。</summary>
    public event EventHandler? CustomCurveRequested;

    /// <summary>弹窗需要宿主能力(应用曲线/切模式)。</summary>
    public IShellHost Host => _host;

    public string FabTooltip => Overview.Mode == ThermalMode.GMode ? "切回均衡模式" : "开启 G 模式";

    /// <summary>FAB 图标颜色跟随模式(G 模式橙、其余主色蓝)。</summary>
    public System.Windows.Media.Brush FabGlow => Overview.Mode == ThermalMode.GMode
        ? Theming.ThemeBrushes.Get(Theming.ThemeBrushes.GModeKey)
        : Theming.ThemeBrushes.Get(Theming.ThemeBrushes.AccentKey);

    public string AppName => UiText.AppName;

    public string AppSubtitle => UiText.AppSubtitle;

    public string VersionText => "v" + (typeof(ShellViewModel).Assembly.GetName().Version?.ToString(3) ?? "0.0.0");

    private string _deviceText = "设备未知";

    private string _biosText = "BIOS 未知";

    public string DeviceText => _deviceText;

    public string BiosText => _biosText;

    public bool IsSimulated => _host.IsSimulated;

    private bool _glassEnabled = true;
    private bool _motionEnabled = true;

    /// <summary>玻璃拟态开关(设置页可关,关闭后回退实色卡片)。</summary>
    public bool GlassEnabled
    {
        get => _glassEnabled;
        private set => Set(ref _glassEnabled, value);
    }

    /// <summary>动效开关(弹簧过渡/滑入/悬浮)。</summary>
    public bool MotionEnabled
    {
        get => _motionEnabled;
        private set => Set(ref _motionEnabled, value);
    }

    public bool IsAdministrator => _host.IsAdministrator;

    public string SimulatedBadge => "模拟后端";

    public bool DeviceUsable
    {
        get => _deviceUsable;
        private set => Set(ref _deviceUsable, value);
    }

    /// <summary>导航选中态(字符串便于 XAML 用 ConverterParameter 比较)。</summary>
    public AppPage CurrentPageKey
    {
        get => _page;
        set
        {
            if (Set(ref _page, value))
            {
                OnPropertyChanged(nameof(CurrentPage));
                OnPropertyChanged(nameof(PageTitle));
                _ = value;
            }
        }
    }

    public object CurrentPage => _page switch
    {
        AppPage.Overview => Overview,
        AppPage.Curve => Curve,
        AppPage.History => History,
        AppPage.Settings => Settings,
        AppPage.Diagnostics => Diagnostics,
        _ => new PlaceholderViewModel("未实现", "这个页面还没有接线。"),
    };

    public string PageTitle => _page switch
    {
        AppPage.Overview => Overview.Title,
        AppPage.Curve => Curve.Title,
        AppPage.History => History.Title,
        AppPage.Settings => Settings.Title,
        AppPage.Diagnostics => Diagnostics.Title,
        _ => "TCC-G15",
    };

    public ThemePreference Theme
    {
        get => _theme;
        set
        {
            if (Set(ref _theme, value))
            {
                OnPropertyChanged(nameof(ThemeName));
                ThemeChanged?.Invoke(this, value);
            }
        }
    }

    public string ThemeName => Theme switch
    {
        ThemePreference.Light => "浅色",
        ThemePreference.Dark => "深色",
        _ => "跟随系统",
    };

    public event EventHandler<ThemePreference>? ThemeChanged;

    public string StatusLeft
    {
        get => _statusLeft;
        private set => Set(ref _statusLeft, value);
    }

    public string StatusRight
    {
        get => _statusRight;
        private set => Set(ref _statusRight, value);
    }

    public string HealthStatus
    {
        get => _healthStatus;
        private set => Set(ref _healthStatus, value);
    }

    public string SamplingStatus
    {
        get => _samplingStatus;
        private set => Set(ref _samplingStatus, value);
    }

    public string FailSafeStatus
    {
        get => _failSafeStatus;
        private set => Set(ref _failSafeStatus, value);
    }

    /// <summary>采样线程每 tick 调一次(宿主已切回 UI 线程)。</summary>
    public void ApplySnapshot(ThermalSnapshot snapshot, IReadOnlyList<HistorySample>? history, string samplingText)
    {
        DeviceUsable = snapshot.IsDeviceUsable;
        Overview.Apply(snapshot, history);
        if (_page == AppPage.History)
        {
            History.Apply(snapshot, history);
        }
        else if (_page == AppPage.Curve)
        {
            Curve.ApplySnapshot(snapshot);
        }
        else if (_page == AppPage.Diagnostics)
        {
            Diagnostics.ApplySnapshot(snapshot);
        }

        HealthStatus = UiText.HealthLabel(snapshot.Health);
        SamplingStatus = samplingText;
        FailSafeStatus = snapshot.FailSafeState switch
        {
            Core.Safety.FailSafeState.Tripped => "失效保护:已触发",
            Core.Safety.FailSafeState.Warning => "失效保护:预警",
            _ => "失效保护:正常",
        };
        StatusLeft = $"{HealthStatus} · {samplingText}";
        StatusRight = $"{Overview.ModeText} · {FailSafeStatus}";
    }

    public void SetFanSensors(int? cpuSensors, int? gpuSensors) => Overview.SetFanSensors(cpuSensors, gpuSensors);

    /// <summary>宿主启动时告诉 UI 实际显卡型号(NVML),用于概览卡片标题。</summary>
    public void SetGpuName(string? name) => Overview.SetGpuName(name);

    /// <summary>宿主启动时告诉 UI 实际 CPU 型号,用于概览卡片标题。</summary>
    public void SetCpuName(string? name) => Overview.SetCpuName(name);

    /// <summary>宿主读取 SMBIOS/注册表后告诉 UI 真实机型与 BIOS。</summary>
    public void SetDeviceInfo(string? device, string? bios)
    {
        if (!string.IsNullOrWhiteSpace(device))
        {
            _deviceText = device;
            OnPropertyChanged(nameof(DeviceText));
        }

        if (!string.IsNullOrWhiteSpace(bios))
        {
            _biosText = "BIOS " + bios;
            OnPropertyChanged(nameof(BiosText));
        }
    }

    public void RefreshTheme()
    {
        Overview.RefreshTheme();
        Curve.RefreshTheme();
        History.RefreshTheme();
    }

    /// <summary>宿主保存/归一化配置后,把生效值推回各页面(滑块可能被夹取)。</summary>
    public void ApplySettings(AppSettings settings)
    {
        Settings.Apply(settings);
        Curve.Apply(settings);
        Overview.FailSafeEnabled = settings.FailSafeEnabled;
        GlassEnabled = settings.GlassEnabled;
        MotionEnabled = settings.MotionEnabled;
    }

    /// <summary>窗口关闭按钮:交给宿主决定(返回 <c>true</c> 才真的退出)。</summary>
    public bool RequestClose() => _host.RequestClose();
}
