using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.Settings;

namespace TccG15.Ui.ViewModels;

/// <summary>
/// 「自定义」二级弹窗:同时编辑 CPU/GPU 两条「温度 → 转速」曲线。
/// 应用时保存两条曲线、启用曲线控制并切到自定义模式;取消则什么也不改。
/// </summary>
public sealed class CustomCurveViewModel : ObservableObject
{
    private readonly IShellHost _host;
    private readonly RelayCommand<string> _presetCommand;
    private CurvePoint[] _cpuPoints;
    private CurvePoint[] _gpuPoints;
    private string _status;
    private string _selectedPreset;

    public CustomCurveViewModel(IShellHost host, int? cpuTemp, int? gpuTemp)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));

        AppSettings settings = host.Settings;
        _cpuPoints = ToArray(SettingsConversions.ForRole(settings, FanRole.Cpu).Points);
        _gpuPoints = ToArray(SettingsConversions.ForRole(settings, FanRole.Gpu).Points);
        _selectedPreset = settings.CurvePreset;
        _status = "拖动节点调整曲线;右键节点删除,左键空白处加点。应用后立即按曲线调速。";

        CpuTemp = cpuTemp ?? double.NaN;
        GpuTemp = gpuTemp ?? double.NaN;

        _presetCommand = new RelayCommand<string>(name =>
        {
            if (name is null)
            {
                return;
            }

            FanCurve preset = SettingsConversions.PresetCurve(name);
            CpuPoints = ToArray(preset.Points);
            GpuPoints = ToArray(preset.Points);
            SelectedPreset = preset.Name;
            Status = $"已套用「{preset.Name}」预设,点「应用」立即生效。";
            OnPropertyChanged(nameof(PresetText));
        });
    }

    public string Title => "自定义风扇曲线";

    public string Subtitle => "风扇转速随温度变化的曲线:温度越高,转速越高。两条曲线可分别调整。";

    public RelayCommand<string> PresetCommand => _presetCommand;

    /// <summary>CPU 曲线(双向绑定到 CurveEditor)。</summary>
    public IReadOnlyList<CurvePoint> CpuPoints
    {
        get => _cpuPoints;
        set
        {
            var normalized = ToArray(FanCurve.Normalize(value));
            if (_cpuPoints.SequenceEqual(normalized))
            {
                return;
            }

            _cpuPoints = normalized;
            OnPropertyChanged();
            OnPropertyChanged(nameof(CpuOutputText));
        }
    }

    /// <summary>GPU 曲线(双向绑定到 CurveEditor)。</summary>
    public IReadOnlyList<CurvePoint> GpuPoints
    {
        get => _gpuPoints;
        set
        {
            var normalized = ToArray(FanCurve.Normalize(value));
            if (_gpuPoints.SequenceEqual(normalized))
            {
                return;
            }

            _gpuPoints = normalized;
            OnPropertyChanged();
            OnPropertyChanged(nameof(GpuOutputText));
        }
    }

    public double CpuTemp { get; }

    public double GpuTemp { get; }

    public string CpuOutputText => Output(CpuTemp, _cpuPoints);

    public string GpuOutputText => Output(GpuTemp, _gpuPoints);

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

    public string PresetText => "当前预设:" + SelectedPreset;

    public string Status
    {
        get => _status;
        private set => Set(ref _status, value);
    }

    /// <summary>应用:校验两条曲线,保存并启用,然后切到自定义模式。失败时把原因写进 Status。</summary>
    public bool TryApply(out string? error)
    {
        error = FanCurve.Validate(_cpuPoints);
        if (error is null)
        {
            error = FanCurve.Validate(_gpuPoints);
        }

        if (error is not null)
        {
            Status = "无法应用:" + error;
            return false;
        }

        error = _host.ApplyCustomCurve(
            new FanCurve("CPU 自定义", _cpuPoints),
            new FanCurve("GPU 自定义", _gpuPoints));

        if (error is not null)
        {
            Status = error;
            return false;
        }

        return true;
    }

    private static string Output(double temp, IReadOnlyList<CurvePoint> points)
    {
        if (double.IsNaN(temp))
        {
            return "当前温度不可用";
        }

        int speed = new CurveEvaluator(new FanCurve("preview", points)).Interpolate((int)Math.Round(temp));
        return $"当前 {temp:0} ℃ → {speed * 100 / 255}%";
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
