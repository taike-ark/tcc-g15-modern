using TccG15.Core.History;
using TccG15.Core.Session;
using TccG15.Ui.Theming;

namespace TccG15.Ui.ViewModels;

public enum HistoryRange
{
    FiveMinutes = 0,
    ThirtyMinutes = 1,
    TwoHours = 2,
}

/// <summary>
/// 温度历史页:把环形缓冲里的采样按「窗口 + 桶平均」压到 ≤ 320 点后交给自绘折线图。
/// 页面不可见时宿主不会调用 <see cref="Apply"/>,所以后台不产生额外开销。
/// </summary>
public sealed class HistoryViewModel : ObservableObject
{
    private const int MaxChartPoints = 320;

    private readonly IShellHost _host;
    private readonly RelayCommand<string> _setRangeCommand;
    private readonly RelayCommand _exportCommand;

    private HistoryRange _range = HistoryRange.FiveMinutes;
    private IReadOnlyList<HistorySample> _samples = Array.Empty<HistorySample>();
    private bool _showCpu = true;
    private bool _showGpu = true;
    private string _summaryCpu = "--";
    private string _summaryGpu = "--";
    private string _status = string.Empty;
    private int _rawCount;

    public HistoryViewModel(IShellHost host)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
        _setRangeCommand = new RelayCommand<string>(parameter =>
        {
            if (parameter is not null && Enum.TryParse(parameter, ignoreCase: true, out HistoryRange range))
            {
                Range = range;
            }
        });

        _exportCommand = new RelayCommand(() => ExportRequested?.Invoke(this, EventArgs.Empty));
    }

    public string Title => "温度历史";

    public RelayCommand<string> SetRangeCommand => _setRangeCommand;

    public RelayCommand ExportCommand => _exportCommand;

    /// <summary>由 View 弹保存对话框,选好路径后调用 <see cref="ExportCsv"/>。</summary>
    public event EventHandler? ExportRequested;

    public HistoryRange Range
    {
        get => _range;
        set
        {
            if (Set(ref _range, value))
            {
                OnPropertyChanged(nameof(Window));
                OnPropertyChanged(nameof(RangeText));
                RefreshFromSource();
            }
        }
    }

    public string RangeText => Range switch
    {
        HistoryRange.ThirtyMinutes => "最近 30 分钟",
        HistoryRange.TwoHours => "最近 2 小时",
        _ => "最近 5 分钟",
    };

    /// <summary>宿主按此点数拷贝历史(留一点余量),避免总拷 7300 点。</summary>
    public int RequiredSamples => Range switch
    {
        HistoryRange.ThirtyMinutes => 1900,
        HistoryRange.TwoHours => 7300,
        _ => 320,
    };

    public TimeSpan Window => Range switch
    {
        HistoryRange.ThirtyMinutes => TimeSpan.FromMinutes(30),
        HistoryRange.TwoHours => TimeSpan.FromHours(2),
        _ => TimeSpan.FromMinutes(5),
    };

    public IReadOnlyList<HistorySample> Samples
    {
        get => _samples;
        private set => Set(ref _samples, value);
    }

    public bool ShowCpu
    {
        get => _showCpu;
        set
        {
            if (Set(ref _showCpu, value))
            {
                RefreshSummary();
            }
        }
    }

    public bool ShowGpu
    {
        get => _showGpu;
        set
        {
            if (Set(ref _showGpu, value))
            {
                RefreshSummary();
            }
        }
    }

    public string SummaryCpu
    {
        get => _summaryCpu;
        private set => Set(ref _summaryCpu, value);
    }

    public string SummaryGpu
    {
        get => _summaryGpu;
        private set => Set(ref _summaryGpu, value);
    }

    public string Status
    {
        get => _status;
        private set => Set(ref _status, value);
    }

    public int RawCount
    {
        get => _rawCount;
        private set
        {
            if (Set(ref _rawCount, value))
            {
                OnPropertyChanged(nameof(PointCountText));
            }
        }
    }

    public string PointCountText => RawCount == 0 ? "暂无采样" : $"{RawCount} 个原始点 → {Samples.Count} 个绘图点";

    private IReadOnlyList<HistorySample> _source = Array.Empty<HistorySample>();

    /// <summary>采样线程每 tick 调一次(<paramref name="all"/> 是完整历史,已按时间升序)。</summary>
    public void Apply(ThermalSnapshot snapshot, IReadOnlyList<HistorySample>? all)
    {
        _ = snapshot;
        if (all is null)
        {
            return;
        }

        _source = all;
        RefreshFromSource();
    }

    public void ExportCsv(string path)
    {
        if (_host.ExportHistoryCsv(path, out string? error))
        {
            Status = $"已导出:{path}";
        }
        else
        {
            Status = error ?? "导出失败。";
        }
    }

    public void RefreshTheme()
    {
        // 图表颜色是 DynamicResource 绑定的,主题切换由视图自动重取;这里只在需要时通知。
        OnPropertyChanged(nameof(RangeText));
    }

    private void RefreshFromSource()
    {
        RawCount = _source.Count;
        if (_source.Count == 0)
        {
            Samples = Array.Empty<HistorySample>();
            SummaryCpu = "--";
            SummaryGpu = "--";
            return;
        }

        Samples = HistorySampling.TakeWindow(_source, Window, MaxChartPoints);
        RefreshSummary();
    }

    private void RefreshSummary()
    {
        (SummaryCpu, _) = Summarize(Samples, static s => s.CpuC);
        (SummaryGpu, _) = Summarize(Samples, static s => s.GpuC);
    }

    private static (string Display, int? Last) Summarize(IReadOnlyList<HistorySample> samples, Func<HistorySample, int?> selector)
    {
        int min = int.MaxValue, max = int.MinValue, sum = 0, count = 0;
        int? last = null;
        foreach (HistorySample sample in samples)
        {
            if (selector(sample) is not int value)
            {
                continue;
            }

            last = value;
            min = Math.Min(min, value);
            max = Math.Max(max, value);
            sum += value;
            count++;
        }

        return count == 0
            ? ("--", last)
            : ($"最低 {min}° · 平均 {sum / count}° · 最高 {max}°", last);
    }

    public System.Windows.Media.Brush CpuBrush => ThemeBrushes.Get(ThemeBrushes.WarnKey);

    public System.Windows.Media.Brush GpuBrush => ThemeBrushes.Get(ThemeBrushes.OkKey);
}
