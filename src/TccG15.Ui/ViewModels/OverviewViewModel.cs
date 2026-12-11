using System.Windows.Media;
using TccG15.Core.Devices;
using TccG15.Core.History;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Session;
using TccG15.Ui.Theming;

namespace TccG15.Ui.ViewModels;

/// <summary>
/// 概览页 ViewModel:把 <see cref="ThermalSnapshot"/> 翻译成界面可绑定的属性。
/// 只做「读快照 → 触发属性通知」,不做 IO,因此可以在 UI 线程被 1 Hz 调用而不掉帧。
/// 颜色**不写死**:全部经 <see cref="ThemeBrushes"/> 按语义键从主题字典取,主题切换即时生效。
/// </summary>
public sealed class OverviewViewModel : ObservableObject
{
    private const int TrendPoints = 12;

    private readonly IShellHost _host;
    private readonly RelayCommand<string> _setModeCommand;

    private int? _cpuTemp;
    private int? _gpuTemp;
    private int? _cpuRpm;
    private int? _gpuRpm;
    private int? _cpuPercent;
    private int? _gpuPercent;
    private int? _cpuSensors;
    private int? _gpuSensors;
    private ThermalMode _mode = ThermalMode.Balanced;
    private string _gpuCardTitle = "GPU";
    private string _cpuCardTitle = "CPU";
    private bool _failSafeEnabled = true;
    private FailSafeState _failSafeState = FailSafeState.Idle;
    private ChannelHealth _health = ChannelHealth.Unknown;
    private bool _deviceUsable = true;
    private IReadOnlyList<double> _cpuTrend = Array.Empty<double>();
    private IReadOnlyList<double> _gpuTrend = Array.Empty<double>();
    private IReadOnlyList<HistorySample> _historySamples = Array.Empty<HistorySample>();

    public OverviewViewModel(IShellHost host)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
        _setModeCommand = new RelayCommand<string>(parameter =>
        {
            if (parameter is not null && Enum.TryParse(parameter, ignoreCase: true, out ThermalMode mode))
            {
                _host.ApplyMode(mode);
            }
        });
    }

    public RelayCommand<string> SetModeCommand => _setModeCommand;

    /// <summary>不改变模式,只让分段控件重新取一次绑定值(自定义弹窗取消后恢复显示)。</summary>
    public void RefreshMode() => OnPropertyChanged(nameof(Mode));

    public string Title => "概览";

    public string GpuCardTitle
    {
        get => _gpuCardTitle;
        private set => Set(ref _gpuCardTitle, value);
    }

    /// <summary>启动时由宿主注入实际显卡型号(NVML);拿不到时只显示「GPU」。</summary>
    public void SetGpuName(string? name) =>
        GpuCardTitle = string.IsNullOrWhiteSpace(name) ? "GPU" : "GPU · " + name;

    public string CpuCardTitle
    {
        get => _cpuCardTitle;
        private set => Set(ref _cpuCardTitle, value);
    }

    /// <summary>启动时由宿主注入实际 CPU 型号(注册表 ProcessorNameString);拿不到时只显示「CPU」。</summary>
    public void SetCpuName(string? name) =>
        CpuCardTitle = string.IsNullOrWhiteSpace(name) ? "CPU" : "CPU · " + name;

    public int? CpuTemp
    {
        get => _cpuTemp;
        private set
        {
            if (Set(ref _cpuTemp, value))
            {
                RaiseTemperatureDerived(nameof(CpuTemp));
            }
        }
    }

    public int? GpuTemp
    {
        get => _gpuTemp;
        private set
        {
            if (Set(ref _gpuTemp, value))
            {
                RaiseTemperatureDerived(nameof(GpuTemp));
            }
        }
    }

    public int? CpuRpm
    {
        get => _cpuRpm;
        private set
        {
            if (Set(ref _cpuRpm, value))
            {
                OnPropertyChanged(nameof(CpuRpmText));
            }
        }
    }

    public int? GpuRpm
    {
        get => _gpuRpm;
        private set
        {
            if (Set(ref _gpuRpm, value))
            {
                OnPropertyChanged(nameof(GpuRpmText));
            }
        }
    }

    public int? CpuPercent
    {
        get => _cpuPercent;
        private set
        {
            if (Set(ref _cpuPercent, value))
            {
                OnPropertyChanged(nameof(CpuPercentText));
                OnPropertyChanged(nameof(CpuHasPercent));
            }
        }
    }

    public int? GpuPercent
    {
        get => _gpuPercent;
        private set
        {
            if (Set(ref _gpuPercent, value))
            {
                OnPropertyChanged(nameof(GpuPercentText));
                OnPropertyChanged(nameof(GpuHasPercent));
            }
        }
    }

    public int? CpuSensors
    {
        get => _cpuSensors;
        private set
        {
            if (Set(ref _cpuSensors, value))
            {
                OnPropertyChanged(nameof(CpuSensorsText));
            }
        }
    }

    public int? GpuSensors
    {
        get => _gpuSensors;
        private set
        {
            if (Set(ref _gpuSensors, value))
            {
                OnPropertyChanged(nameof(GpuSensorsText));
            }
        }
    }

    public ThermalMode Mode
    {
        get => _mode;
        private set
        {
            if (Set(ref _mode, value))
            {
                OnPropertyChanged(nameof(ModeText));
                OnPropertyChanged(nameof(ModeBrush));
            }
        }
    }

    public bool FailSafeEnabled
    {
        get => _failSafeEnabled;
        set
        {
            if (Set(ref _failSafeEnabled, value))
            {
                OnPropertyChanged(nameof(FailSafeStateText));
                OnPropertyChanged(nameof(FailSafeBrush));
                OnPropertyChanged(nameof(FailSafeDescription));
            }
        }
    }

    public FailSafeState FailSafeState
    {
        get => _failSafeState;
        private set
        {
            if (Set(ref _failSafeState, value))
            {
                OnPropertyChanged(nameof(FailSafeStateText));
                OnPropertyChanged(nameof(FailSafeBrush));
            }
        }
    }

    public ChannelHealth Health
    {
        get => _health;
        private set
        {
            if (Set(ref _health, value))
            {
                OnPropertyChanged(nameof(HealthText));
            }
        }
    }

    public bool DeviceUsable
    {
        get => _deviceUsable;
        private set => Set(ref _deviceUsable, value);
    }

    public IReadOnlyList<double> CpuTrend
    {
        get => _cpuTrend;
        private set => Set(ref _cpuTrend, value);
    }

    public IReadOnlyList<double> GpuTrend
    {
        get => _gpuTrend;
        private set => Set(ref _gpuTrend, value);
    }

    /// <summary>概览页底部「最近 5 分钟」折线图的数据(已降采样到 ≤ 180 点)。</summary>
    public IReadOnlyList<HistorySample> HistorySamples
    {
        get => _historySamples;
        private set => Set(ref _historySamples, value);
    }

    /// <summary>GPU 卡上的显示文本(读不到时显示 "--" 而不是 0,避免误导)。</summary>
    public string GpuTempText => GpuTemp is int g ? g.ToString() : "--";

    public string CpuTempText => CpuTemp is int c ? c.ToString() : "--";

    /// <summary>圆环进度:读不到就是 0,而不是画满。</summary>
    public double GpuGaugeValue => GpuTemp ?? 0;

    public double CpuGaugeValue => CpuTemp ?? 0;

    public double GaugeMaximum => 100;

    public Brush GpuTempBrush => ThemeBrushes.ForTemperature(GpuTemp, isCpu: false);

    public Brush CpuTempBrush => ThemeBrushes.ForTemperature(CpuTemp, isCpu: true);

    public string GpuStatusText => ThemeBrushes.StatusText(GpuTemp, isCpu: false);

    public string CpuStatusText => ThemeBrushes.StatusText(CpuTemp, isCpu: true);

    public string GpuRpmText => GpuRpm is int g ? $"{g:N0} RPM" : "-- RPM";

    public string CpuRpmText => CpuRpm is int c ? $"{c:N0} RPM" : "-- RPM";

    public bool GpuHasPercent => GpuPercent is int p && p > 0;

    public bool CpuHasPercent => CpuPercent is int p && p > 0;

    /// <summary>固件返回的选择子 6:多数机型是 0..100,少数给 0..255,这里统一换算成百分比显示。</summary>
    public string GpuPercentText => GpuPercent is int p ? $"{NormalizePercent(p)}%" : "--%";

    public string CpuPercentText => CpuPercent is int p ? $"{NormalizePercent(p)}%" : "--%";

    public string GpuSensorsText => GpuSensors is int s && s > 0 ? $"{s} 个传感器" : "--";

    public string CpuSensorsText => CpuSensors is int s && s > 0 ? $"{s} 个传感器" : "--";

    public string ModeText => UiText.ModeLabel(Mode);

    public Brush ModeBrush => ThemeBrushes.ForMode(Mode);

    public string HealthText => Health switch
    {
        ChannelHealth.Ok => "通道正常",
        ChannelHealth.Degraded => "通道不稳定",
        ChannelHealth.Unavailable => "设备不可用",
        _ => "通道未知",
    };

    public string FailSafeStateText => !FailSafeEnabled
        ? "已关闭"
        : FailSafeState switch
        {
            FailSafeState.Tripped => "已触发 · 强制 G 模式",
            FailSafeState.Warning => "预警 · 接近阈值",
            _ => "已启用",
        };

    public Brush FailSafeBrush => !FailSafeEnabled
        ? ThemeBrushes.Get(ThemeBrushes.TextSecondaryKey)
        : FailSafeState switch
        {
            FailSafeState.Tripped => ThemeBrushes.Get(ThemeBrushes.DangerKey),
            FailSafeState.Warning => ThemeBrushes.Get(ThemeBrushes.WarnKey),
            _ => ThemeBrushes.Get(ThemeBrushes.OkKey),
        };

    public string FailSafeDescription => FailSafeEnabled
        ? "CPU ≥ 阈值或 GPU ≥ 阈值持续若干秒时,自动切到 G 模式"
        : "已关闭:温度超限时不会自动切模式";

    /// <summary>采样线程每 tick 调一次(由宿主切回 UI 线程后调用)。</summary>
    public void Apply(ThermalSnapshot snapshot, IReadOnlyList<HistorySample>? history = null)
    {
        GpuTemp = snapshot.GpuC;
        CpuTemp = snapshot.CpuC;
        GpuRpm = snapshot.GpuRpm;
        CpuRpm = snapshot.CpuRpm;
        GpuPercent = snapshot.GpuFanPercent;
        CpuPercent = snapshot.CpuFanPercent;
        Mode = snapshot.Mode;
        DeviceUsable = snapshot.IsDeviceUsable;
        Health = snapshot.Health;
        FailSafeState = snapshot.FailSafeState;

        if (history is { Count: > 0 })
        {
            CpuTrend = BuildTrend(history, static s => s.CpuC);
            GpuTrend = BuildTrend(history, static s => s.GpuC);
            HistorySamples = HistorySampling.TakeWindow(history, TimeSpan.FromMinutes(5), 180);
        }
    }

    /// <summary>风扇的关联传感器数量(由宿主启动时发现一次)。</summary>
    public void SetFanSensors(int? cpuSensors, int? gpuSensors)
    {
        CpuSensors = cpuSensors;
        GpuSensors = gpuSensors;
    }

    /// <summary>主题切换后重取一次画刷(颜色本身来自字典,这里只是让绑定重新求值)。</summary>
    public void RefreshTheme()
    {
        OnPropertyChanged(nameof(GpuTempBrush));
        OnPropertyChanged(nameof(CpuTempBrush));
        OnPropertyChanged(nameof(FailSafeBrush));
        OnPropertyChanged(nameof(ModeBrush));
    }

    private void RaiseTemperatureDerived(string _)
    {
        OnPropertyChanged(nameof(GpuTempText));
        OnPropertyChanged(nameof(CpuTempText));
        OnPropertyChanged(nameof(GpuGaugeValue));
        OnPropertyChanged(nameof(CpuGaugeValue));
        OnPropertyChanged(nameof(GpuTempBrush));
        OnPropertyChanged(nameof(CpuTempBrush));
        OnPropertyChanged(nameof(GpuStatusText));
        OnPropertyChanged(nameof(CpuStatusText));
    }

    private static int NormalizePercent(int raw) => raw switch
    {
        <= 0 => 0,
        <= 100 => raw,
        _ => (int)Math.Round(raw * 100.0 / 255.0),
    };

    private static IReadOnlyList<double> BuildTrend(IReadOnlyList<HistorySample> history, Func<HistorySample, int?> selector)
    {
        int start = Math.Max(0, history.Count - (TrendPoints * 5));
        var values = new List<double>(TrendPoints);
        int step = Math.Max(1, (history.Count - start) / TrendPoints);
        for (int i = start; i < history.Count; i += step)
        {
            if (selector(history[i]) is int value)
            {
                values.Add(value);
            }
        }

        if (values.Count == 0)
        {
            return Array.Empty<double>();
        }

        // 只保留最后 TrendPoints 个,保证 Sparkline 的 12 根柱都有意义。
        if (values.Count > TrendPoints)
        {
            values.RemoveRange(0, values.Count - TrendPoints);
        }

        return values;
    }
}
