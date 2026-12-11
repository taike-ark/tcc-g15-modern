using TccG15.Core.Settings;

namespace TccG15.Ui.ViewModels;

/// <summary>
/// 设置页:所有可编辑项先落到本 ViewModel,「保存」时才一次性交给宿主
/// (宿主负责归一化 → 落盘 → 重新配置运行时对象)。这样滑块拖动不会每秒写盘。
/// </summary>
public sealed class SettingsViewModel : ObservableObject
{
    private readonly IShellHost _host;
    private readonly ShellViewModel _shell;
    private readonly RelayCommand _saveCommand;
    private readonly RelayCommand _revertCommand;
    private readonly RelayCommand _openLogCommand;

    private bool _failSafeEnabled;
    private double _cpuThreshold;
    private double _gpuThreshold;
    private int _triggerDelaySeconds;
    private int _resetDelaySeconds;
    private bool _tripOnSensorFailure;
    private bool _notifyOnFailSafe;
    private bool _minimizeOnClose;
    private bool _glassEnabled;
    private bool _motionEnabled;
    private bool _autostart;
    private bool _hotkeyEnabled;
    private bool _curveEnabled;
    private int _samplePeriodMs;
    private string _status = string.Empty;
    private bool _waitingForHotkey;

    public SettingsViewModel(IShellHost host, ShellViewModel shell)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
        _shell = shell ?? throw new ArgumentNullException(nameof(shell));

        _saveCommand = new RelayCommand(Save);
        _revertCommand = new RelayCommand(() => Apply(_host.Settings));
        _openLogCommand = new RelayCommand(() => _host.OpenFolder(_host.LogDirectory));

        Apply(host.Settings);
    }

    public string Title => "设置";

    public RelayCommand SaveCommand => _saveCommand;

    public RelayCommand RevertCommand => _revertCommand;

    public RelayCommand OpenLogCommand => _openLogCommand;

    public bool IsAdministrator => _host.IsAdministrator;

    public bool IsSimulated => _host.IsSimulated;

    public string SettingsPathText => _host.SettingsPath;

    public string LogPathText => _host.LogDirectory;

    public string PrivilegeText => IsAdministrator
        ? "已以管理员身份运行(硬件读写可用)"
        : "当前不是管理员:温度可读,但切模式/写风扇会被驱动拒绝";

    public bool FailSafeEnabled
    {
        get => _failSafeEnabled;
        set => Set(ref _failSafeEnabled, value);
    }

    public double CpuThreshold
    {
        get => _cpuThreshold;
        set
        {
            if (Set(ref _cpuThreshold, Math.Round(value)))
            {
                OnPropertyChanged(nameof(CpuThresholdText));
            }
        }
    }

    public double GpuThreshold
    {
        get => _gpuThreshold;
        set
        {
            if (Set(ref _gpuThreshold, Math.Round(value)))
            {
                OnPropertyChanged(nameof(GpuThresholdText));
            }
        }
    }

    public string CpuThresholdText => $"{CpuThreshold:0} ℃";

    public string GpuThresholdText => $"{GpuThreshold:0} ℃";

    public int TriggerDelaySeconds
    {
        get => _triggerDelaySeconds;
        set
        {
            if (Set(ref _triggerDelaySeconds, value))
            {
                OnPropertyChanged(nameof(DelayText));
            }
        }
    }

    public int ResetDelaySeconds
    {
        get => _resetDelaySeconds;
        set
        {
            if (Set(ref _resetDelaySeconds, value))
            {
                OnPropertyChanged(nameof(DelayText));
            }
        }
    }

    public string DelayText => $"连续 {TriggerDelaySeconds} 秒超限触发,降温后 {ResetDelaySeconds} 秒复位";

    public bool TripOnSensorFailure
    {
        get => _tripOnSensorFailure;
        set => Set(ref _tripOnSensorFailure, value);
    }

    public bool NotifyOnFailSafe
    {
        get => _notifyOnFailSafe;
        set => Set(ref _notifyOnFailSafe, value);
    }

    public bool MinimizeOnClose
    {
        get => _minimizeOnClose;
        set => Set(ref _minimizeOnClose, value);
    }

    /// <summary>玻璃拟态外观(背景模糊/折射/边缘光)。</summary>
    public bool GlassEnabled
    {
        get => _glassEnabled;
        set => Set(ref _glassEnabled, value);
    }

    /// <summary>界面动效(弹簧动画/滑入/悬浮)。</summary>
    public bool MotionEnabled
    {
        get => _motionEnabled;
        set => Set(ref _motionEnabled, value);
    }

    public bool Autostart
    {
        get => _autostart;
        set
        {
            if (_autostart == value)
            {
                return;
            }

            if (_host.TrySetAutostart(value, out string? error))
            {
                _autostart = value;
                OnPropertyChanged();
                Status = value ? "已启用开机自启(任务计划 TCC-G15-Modern)。" : "已禁用开机自启。";
            }
            else
            {
                OnPropertyChanged();
                Status = "自启设置失败:" + (error ?? "未知原因");
            }
        }
    }

    public bool HotkeyEnabled
    {
        get => _hotkeyEnabled;
        set => Set(ref _hotkeyEnabled, value);
    }

    public bool CurveEnabled
    {
        get => _curveEnabled;
        set => Set(ref _curveEnabled, value);
    }

    public int SamplePeriodMs
    {
        get => _samplePeriodMs;
        set
        {
            if (Set(ref _samplePeriodMs, value))
            {
                OnPropertyChanged(nameof(SamplePeriodText));
            }
        }
    }

    public string SamplePeriodText => $"{SamplePeriodMs} ms(每秒 {1000.0 / SamplePeriodMs:0.#} 次采样)";

    public ThemePreference Theme
    {
        get => _shell.Theme;
        set
        {
            if (_shell.Theme == value)
            {
                return;
            }

            _shell.Theme = value;
            OnPropertyChanged();
            OnPropertyChanged(nameof(ThemeText));
            PersistTheme();
        }
    }

    public string ThemeText => _shell.ThemeName;

    public string HotkeyText => UiText.HotkeyName(HotKeyVk, HotKeyModifiers);

    public int HotKeyVk => _host.Settings.HotKeyVk;

    public int HotKeyModifiers => _host.Settings.HotKeyModifiers;

    /// <summary>正在等用户按键(录制状态),View 据此切换提示。</summary>
    public bool WaitingForHotkey
    {
        get => _waitingForHotkey;
        private set
        {
            if (Set(ref _waitingForHotkey, value))
            {
                OnPropertyChanged(nameof(HotkeyPrompt));
            }
        }
    }

    public string HotkeyPrompt => WaitingForHotkey ? "请按键…(Esc 取消)" : HotkeyText;

    public string Status
    {
        get => _status;
        private set => Set(ref _status, value);
    }

    public void BeginHotkeyCapture() => WaitingForHotkey = true;

    public void CancelHotkeyCapture()
    {
        WaitingForHotkey = false;
        Status = "已取消快捷键录制。";
    }

    /// <summary>录制结束:交给宿主注册;失败时保留旧值并给出原因。</summary>
    public void ApplyHotkey(int virtualKey, int modifiers)
    {
        WaitingForHotkey = false;
        string? error = _host.TrySetHotkey(virtualKey, modifiers);
        if (error is null)
        {
            Status = $"快捷键已改为 {UiText.HotkeyName(virtualKey, modifiers)}。";
            OnPropertyChanged(nameof(HotkeyText));
            OnPropertyChanged(nameof(HotkeyPrompt));
        }
        else
        {
            Status = "快捷键未生效:" + error;
        }
    }

    public void ExportSettings(string path)
    {
        Status = _host.ExportSettings(path, out string? error) ? $"已导出到 {path}" : error ?? "导出失败。";
    }

    public void ImportSettings(string path)
    {
        Status = _host.ImportSettings(path, out string? error) ? $"已从 {path} 导入配置。" : error ?? "导入失败。";
        Apply(_host.Settings);
    }

    public void RefreshTypedSettings()
    {
        Apply(_host.Settings);
    }

    public void RestartAsAdministrator()
    {
        Status = _host.RestartAsAdministrator(out string? error)
            ? "正在以管理员身份重启…"
            : "提权失败:" + (error ?? "未知原因");
    }

    /// <summary>宿主推送「已生效的配置」后刷新界面(归一化后的值可能与输入不同)。</summary>
    public void Apply(AppSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);

        FailSafeEnabled = settings.FailSafeEnabled;
        CpuThreshold = settings.CpuThresholdC;
        GpuThreshold = settings.GpuThresholdC;
        TriggerDelaySeconds = settings.TriggerDelaySeconds;
        ResetDelaySeconds = settings.ResetDelaySeconds;
        TripOnSensorFailure = settings.TripOnSensorFailure;
        NotifyOnFailSafe = settings.NotifyOnFailSafe;
        MinimizeOnClose = settings.MinimizeOnClose ?? true;
        GlassEnabled = settings.GlassEnabled;
        MotionEnabled = settings.MotionEnabled;
        HotkeyEnabled = settings.HotKeyEnabled;
        CurveEnabled = settings.CurveEnabled;
        SamplePeriodMs = settings.SamplePeriodMs;
        _autostart = _host.AutostartEnabled;
        OnPropertyChanged(nameof(Autostart));
        OnPropertyChanged(nameof(HotKeyVk));
        OnPropertyChanged(nameof(HotKeyModifiers));
        OnPropertyChanged(nameof(HotkeyText));
        OnPropertyChanged(nameof(HotkeyPrompt));
    }

    private void Save()
    {
        AppSettings current = _host.Settings;
        AppSettings updated = current with
        {
            FailSafeEnabled = FailSafeEnabled,
            CpuThresholdC = (int)CpuThreshold,
            GpuThresholdC = (int)GpuThreshold,
            TriggerDelaySeconds = TriggerDelaySeconds,
            ResetDelaySeconds = ResetDelaySeconds,
            TripOnSensorFailure = TripOnSensorFailure,
            NotifyOnFailSafe = NotifyOnFailSafe,
            MinimizeOnClose = MinimizeOnClose,
            GlassEnabled = GlassEnabled,
            MotionEnabled = MotionEnabled,
            HotKeyEnabled = HotkeyEnabled,
            CurveEnabled = CurveEnabled,
            SamplePeriodMs = SamplePeriodMs,
            Theme = _shell.Theme,
        };

        _host.ApplySettings(updated);
        Status = "设置已保存并生效。";
    }

    private void PersistTheme()
    {
        // 主题是「所见即所得」的:切换立刻落盘,不需要点保存。
        _host.ApplySettings(_host.Settings with { Theme = _shell.Theme });
    }
}
