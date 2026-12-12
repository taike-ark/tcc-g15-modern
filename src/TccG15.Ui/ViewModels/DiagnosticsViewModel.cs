using TccG15.Core.Session;

namespace TccG15.Ui.ViewModels;

/// <summary>
/// 诊断页:风扇表 + 通道自检 + 一键复制 Markdown 报告(方便贴 issue)。
/// 数据由宿主在一次刷新里组装好(见 <see cref="IShellHost.GetDiagnostics"/>),
/// 避免 UI 直接碰硬件/日志。
/// </summary>
public sealed class DiagnosticsViewModel : ObservableObject
{
    private readonly IShellHost _host;
    private readonly RelayCommand _refreshCommand;

    private IReadOnlyList<FanDiagnosticRow> _fans = Array.Empty<FanDiagnosticRow>();
    private IReadOnlyList<ChannelDiagnosticRow> _channel = Array.Empty<ChannelDiagnosticRow>();
    private string _report = string.Empty;
    private string _hint = string.Empty;
    private string _status = string.Empty;

    public DiagnosticsViewModel(IShellHost host)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
        _refreshCommand = new RelayCommand(Refresh);
        Refresh();
    }

    public string Title => "诊断";

    public RelayCommand RefreshCommand => _refreshCommand;

    /// <summary>由 View 调用(复制到剪贴板后回显状态)。</summary>
    public event EventHandler? CopyRequested;

    public IReadOnlyList<FanDiagnosticRow> Fans
    {
        get => _fans;
        private set => Set(ref _fans, value);
    }

    public IReadOnlyList<ChannelDiagnosticRow> Channel
    {
        get => _channel;
        private set => Set(ref _channel, value);
    }

    public string Report
    {
        get => _report;
        private set => Set(ref _report, value);
    }

    public string Hint
    {
        get => _hint;
        private set => Set(ref _hint, value);
    }

    public string Status
    {
        get => _status;
        private set => Set(ref _status, value);
    }

    public string LogPath => _host.LogDirectory;

    public string SettingsPath => _host.SettingsPath;

    public void Refresh()
    {
        DiagnosticsModel model = _host.GetDiagnostics();
        Fans = model.Fans;
        Channel = model.Channel;
        Report = model.ReportMarkdown;
        Hint = model.Hint;
        Status = "已刷新 " + DateTime.Now.ToString("HH:mm:ss");
    }

    /// <summary>采样线程每 tick 调用一次,只更新风扇实时值,不做全量刷新。</summary>
    public void ApplySnapshot(ThermalSnapshot snapshot)
    {
        if (Fans.Count == 0)
        {
            return;
        }

        var updated = new List<FanDiagnosticRow>(Fans.Count);
        foreach (FanDiagnosticRow row in Fans)
        {
            bool isCpu = row.Name.Contains("CPU", StringComparison.Ordinal);
            string rpm = isCpu
                ? snapshot.CpuRpm is int c ? $"{c:N0}" : "--"
                : snapshot.GpuRpm is int g ? $"{g:N0}" : "--";
            string percent = isCpu
                ? snapshot.CpuFanPercent is int cp ? cp.ToString() : "--"
                : snapshot.GpuFanPercent is int gp ? gp.ToString() : "--";
            string commanded = isCpu
                ? snapshot.CpuFanSpeed is int cs ? cs.ToString() : "--"
                : snapshot.GpuFanSpeed is int gs ? gs.ToString() : "--";

            updated.Add(row with { Rpm = rpm, Percent = percent, Commanded = commanded });
        }

        Fans = updated;
    }

    public void RequestCopy() => CopyRequested?.Invoke(this, EventArgs.Empty);

    public void MarkCopied() => Status = "诊断报告已复制到剪贴板。";
}
