using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.Session;
using TccG15.Core.Settings;

namespace TccG15.Ui.ViewModels;

/// <summary>
/// 风扇曲线页:左侧选风扇,右侧可拖拽编辑;预设一键套用;保存前用 <see cref="FanCurve.Validate"/> 校验。
/// 曲线只在 Custom 模式下生效(与旧版「自定义模式才写占空比」的语义一致)。
/// </summary>
public sealed class CurveViewModel : ObservableObject
{
    private readonly IShellHost _host;
    private readonly RelayCommand<string> _selectFanCommand;
    private readonly RelayCommand<string> _applyPresetCommand;
    private readonly RelayCommand _saveCommand;
    private readonly RelayCommand _revertCommand;

    private FanRole _selectedFan = FanRole.Cpu;
    private IReadOnlyList<CurvePoint> _points;
    private CurvePoint[] _savedCpu;
    private CurvePoint[] _savedGpu;
    private string _status = "拖动节点调整曲线;右键节点删除,左键空白加点。";
    private string _selectedPreset = "均衡";
    private double _currentTemp = double.NaN;
    private bool _isDirty;
    private bool _curveEnabled;

    public CurveViewModel(IShellHost host)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));

        AppSettings settings = host.Settings;
        _curveEnabled = settings.CurveEnabled;
        _savedCpu = ToArray(SettingsConversions.ForRole(settings, FanRole.Cpu).Points);
        _savedGpu = ToArray(SettingsConversions.ForRole(settings, FanRole.Gpu).Points);
        _selectedPreset = settings.CurvePreset;
        _points = _savedCpu;

        _selectFanCommand = new RelayCommand<string>(parameter =>
        {
            if (parameter is not null && Enum.TryParse(parameter, ignoreCase: true, out FanRole role) &&
                role is FanRole.Cpu or FanRole.Gpu)
            {
                SelectedFan = role;
            }
        });

        _applyPresetCommand = new RelayCommand<string>(parameter =>
        {
            if (parameter is null)
            {
                return;
            }

            FanCurve preset = SettingsConversions.PresetCurve(parameter);
            SelectedPreset = preset.Name;
            Points = ToArray(preset.Points);
            Status = $"已套用「{preset.Name}」预设,记得保存。";
            IsDirty = true;
        });

        _saveCommand = new RelayCommand(() => Save());
        _revertCommand = new RelayCommand(() => Revert());
    }

    public string Title => "风扇曲线";

    public RelayCommand<string> SelectFanCommand => _selectFanCommand;

    public RelayCommand<string> ApplyPresetCommand => _applyPresetCommand;

    public RelayCommand SaveCommand => _saveCommand;

    public RelayCommand RevertCommand => _revertCommand;

    public bool IsCpuSelected
    {
        get => _selectedFan == FanRole.Cpu;
        set
        {
            if (value)
            {
                SelectedFan = FanRole.Cpu;
            }
        }
    }

    public bool IsGpuSelected
    {
        get => _selectedFan == FanRole.Gpu;
        set
        {
            if (value)
            {
                SelectedFan = FanRole.Gpu;
            }
        }
    }

    public FanRole SelectedFan
    {
        get => _selectedFan;
        set
        {
            if (!Set(ref _selectedFan, value))
            {
                return;
            }

            Points = value == FanRole.Cpu ? _savedCpu : _savedGpu;
            IsDirty = false;
            OnPropertyChanged(nameof(IsCpuSelected));
            OnPropertyChanged(nameof(IsGpuSelected));
            OnPropertyChanged(nameof(FanTitle));
            OnPropertyChanged(nameof(FanSubtitle));
            Status = "已切换到 " + FanTitle + " 风扇。";
        }
    }

    public string FanTitle => _selectedFan == FanRole.Cpu ? "CPU 风扇" : "GPU 风扇";

    public string FanSubtitle => "曲线只在「自定义」模式下生效;失效保护始终优先。";

    /// <summary>绑定到 <c>CurveEditor.Points</c>(双向)。</summary>
    public IReadOnlyList<CurvePoint> Points
    {
        get => _points;
        set
        {
            var normalized = ToArray(FanCurve.Normalize(value));
            if (normalized.Length == _points.Count && normalized.SequenceEqual(_points))
            {
                return;
            }

            if (Set(ref _points, normalized))
            {
                IsDirty = true;
            }
        }
    }

    public string SelectedPreset
    {
        get => _selectedPreset;
        private set
        {
            if (Set(ref _selectedPreset, value))
            {
                OnPropertyChanged(nameof(PresetText));
            }
        }
    }

    public string PresetText => $"预设:{SelectedPreset}";

    public bool IsDirty
    {
        get => _isDirty;
        private set
        {
            if (Set(ref _isDirty, value))
            {
                OnPropertyChanged(nameof(SaveButtonText));
            }
        }
    }

    public string SaveButtonText => IsDirty ? "保存曲线" : "曲线已保存";

    public bool CurveEnabled
    {
        get => _curveEnabled;
        private set
        {
            if (Set(ref _curveEnabled, value))
            {
                OnPropertyChanged(nameof(CurveStateText));
            }
        }
    }

    public string CurveStateText => CurveEnabled
        ? "曲线已启用:切到「自定义」模式后按曲线自动调速"
        : "曲线未启用:当前使用固定占空比(行为与旧版一致)";

    public string Status
    {
        get => _status;
        private set => Set(ref _status, value);
    }

    /// <summary>当前温度(画一条竖线,让用户看到「现在在曲线上的哪一点」)。</summary>
    public double CurrentTemp
    {
        get => _currentTemp;
        private set => Set(ref _currentTemp, value);
    }

    public string CurrentSpeedText
    {
        get
        {
            if (double.IsNaN(CurrentTemp))
            {
                return "当前温度不可用";
            }

            int speed = new CurveEvaluator(new FanCurve("preview", _points)).Interpolate((int)CurrentTemp);
            return $"当前 {CurrentTemp:0} ℃ → {speed * 100 / 255}%";
        }
    }

    /// <summary>每 tick 更新当前温度指针(由宿主在曲线页可见时调用)。</summary>
    public void ApplySnapshot(ThermalSnapshot snapshot)
    {
        int? temp = _selectedFan == FanRole.Cpu ? snapshot.CpuC : snapshot.GpuC;
        CurrentTemp = temp is int t ? t : double.NaN;
        OnPropertyChanged(nameof(CurrentSpeedText));
    }

    public void Apply(AppSettings settings)
    {
        CurveEnabled = settings.CurveEnabled;
        _savedCpu = ToArray(SettingsConversions.ForRole(settings, FanRole.Cpu).Points);
        _savedGpu = ToArray(SettingsConversions.ForRole(settings, FanRole.Gpu).Points);
        Points = _selectedFan == FanRole.Cpu ? _savedCpu : _savedGpu;
        SelectedPreset = settings.CurvePreset;
        IsDirty = false;
    }

    public void RefreshTheme()
    {
        // 曲线颜色全部是 DynamicResource,视图会自动重取。
        OnPropertyChanged(nameof(PresetText));
    }

    private void Save()
    {
        string? error = FanCurve.Validate(_points);
        if (error is not null)
        {
            Status = "无法保存:" + error;
            return;
        }

        FanCurve curve = new(_selectedFan == FanRole.Cpu ? "CPU 自定义" : "GPU 自定义", _points);
        _host.ApplyCurve(_selectedFan, curve);

        if (_selectedFan == FanRole.Cpu)
        {
            _savedCpu = ToArray(curve.Points);
        }
        else
        {
            _savedGpu = ToArray(curve.Points);
        }

        IsDirty = false;
        Status = "已保存 " + FanTitle + " 曲线(" + curve.Points.Count + " 个节点)。";
    }

    private void Revert()
    {
        Points = _selectedFan == FanRole.Cpu ? _savedCpu : _savedGpu;
        IsDirty = false;
        Status = "已还原到上次保存的曲线。";
    }

    private static CurvePoint[] ToArray(IReadOnlyList<CurvePoint> points)
    {
        var array = new CurvePoint[points.Count];
        for (int i = 0; i < points.Count; i++)
        {
            array[i] = points[i];
        }

        return array;
    }
}
