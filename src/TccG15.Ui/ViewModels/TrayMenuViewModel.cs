using System.Threading.Tasks;
using System.Windows.Media;
using TccG15.Core.Protocol;
using TccG15.Ui.Theming;
using TccG15.Ui.Tray;

namespace TccG15.Ui.ViewModels;

/// <summary>
/// 托盘右键弹出层:状态摘要 + 模式切换 + 快捷导航 + 自启/退出。
/// 只在菜单打开期间存在;命令直接走 <see cref="ITrayFlyoutHost"/>。
/// </summary>
public sealed class TrayMenuViewModel : ObservableObject
{
    private readonly ITrayFlyoutHost _host;
    private readonly RelayCommand _showWindowCommand;
    private readonly RelayCommand _curveCommand;
    private readonly RelayCommand _historyCommand;
    private readonly RelayCommand _customModeCommand;
    private readonly RelayCommand _balancedModeCommand;
    private readonly RelayCommand _gModeCommand;
    private readonly RelayCommand _exitCommand;

    private TrayStatus _status = TrayStatus.Empty;
    private bool _autostart;
    private string _statusMessage = string.Empty;
    private int _autostartVersion;

    public TrayMenuViewModel(ITrayFlyoutHost host)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
        _showWindowCommand = new RelayCommand(() => _host.ShowWindow("Overview"));
        _curveCommand = new RelayCommand(() => _host.ShowWindow("Curve"));
        _historyCommand = new RelayCommand(() => _host.ShowWindow("History"));
        _customModeCommand = new RelayCommand(() => SetMode(ThermalMode.Custom));
        _balancedModeCommand = new RelayCommand(() => SetMode(ThermalMode.Balanced));
        _gModeCommand = new RelayCommand(() => SetMode(ThermalMode.GMode));
        _exitCommand = new RelayCommand(_host.RequestExit);
    }

    public RelayCommand ShowWindowCommand => _showWindowCommand;

    public RelayCommand CurveCommand => _curveCommand;

    public RelayCommand HistoryCommand => _historyCommand;

    public RelayCommand CustomModeCommand => _customModeCommand;

    public RelayCommand BalancedModeCommand => _balancedModeCommand;

    public RelayCommand GModeCommand => _gModeCommand;

    public RelayCommand ExitCommand => _exitCommand;

    public string CpuText => FormatTemperature(_status.CpuC);

    public string GpuText => FormatTemperature(_status.GpuC);

    public Brush CpuBrush => ThemeBrushes.ForTemperature(_status.CpuC, isCpu: true);

    public Brush GpuBrush => ThemeBrushes.ForTemperature(_status.GpuC, isCpu: false);

    public string CpuDetail => _status.CpuRpm is int cpuRpm ? $"{cpuRpm:N0} RPM" : "-- RPM";

    public string GpuDetail => _status.GpuRpm is int gpuRpm ? $"{gpuRpm:N0} RPM" : "-- RPM";

    public string HealthText => _status.Health ?? "状态未知";

    public Brush HealthBrush => _status.CpuC is null && _status.GpuC is null
        ? ThemeBrushes.Get(ThemeBrushes.WarnKey)
        : ThemeBrushes.Get(ThemeBrushes.OkKey);

    public string CurveText => string.IsNullOrWhiteSpace(_status.CurveName)
        ? "固定占空比"
        : $"曲线 · {_status.CurveName}";

    public bool Simulated => _status.Simulated;

    public bool IsCustom => _status.Mode == ThermalMode.Custom;

    public bool IsBalanced => _status.Mode == ThermalMode.Balanced;

    public bool IsGMode => _status.Mode == ThermalMode.GMode;

    public bool Autostart
    {
        get => _autostart;
        set
        {
            if (_autostart == value)
            {
                return;
            }

            // 乐观更新让开关立刻滑动;schtasks 在后台跑,失败再回滚。
            _autostart = value;
            int version = ++_autostartVersion;
            _statusMessage = value ? "正在启用开机自启…" : "正在禁用开机自启…";
            OnPropertyChanged(nameof(Autostart));
            OnPropertyChanged(nameof(StatusMessage));
            OnPropertyChanged(nameof(HasStatusMessage));
            _ = ApplyAutostartAsync(value, version);
        }
    }

    private async Task ApplyAutostartAsync(bool enabled, int version)
    {
        (bool ok, string? error) = await Task.Run(() =>
        {
            bool success = _host.TrySetAutostart(enabled, out string? failure);
            return (success, failure);
        });

        if (version != _autostartVersion)
        {
            return;
        }

        if (!ok)
        {
            _autostart = !enabled;
        }

        _statusMessage = ok
            ? (enabled ? "已启用开机自启。" : "已禁用开机自启。")
            : "自启设置失败:" + (error ?? "未知原因");
        OnPropertyChanged(nameof(Autostart));
        OnPropertyChanged(nameof(StatusMessage));
        OnPropertyChanged(nameof(HasStatusMessage));
    }

    public string StatusMessage => _statusMessage;

    public bool HasStatusMessage => _statusMessage.Length > 0;

    public void Apply(TrayStatus status)
    {
        _status = status ?? TrayStatus.Empty;
        _autostart = _status.Autostart;
        _statusMessage = string.Empty;
        OnPropertyChanged(null);
    }

    private void SetMode(ThermalMode mode)
    {
        _host.ApplyMode(mode);
        Apply(_host.GetStatus());
    }

    private static string FormatTemperature(int? tempC) =>
        tempC is int value ? $"{value} ℃" : "-- ℃";
}
