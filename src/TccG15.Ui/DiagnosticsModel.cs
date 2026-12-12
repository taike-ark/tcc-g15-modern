namespace TccG15.Ui;

/// <summary>诊断页的一行风扇信息(绑定用,纯显示字符串)。</summary>
public sealed record FanDiagnosticRow(
    string Name,
    string FanId,
    string RoleSource,
    string Sensors,
    string Rpm,
    string Percent,
    string Commanded);

/// <summary>诊断页的一行通道自检信息。</summary>
public sealed record ChannelDiagnosticRow(string Name, string Value);

/// <summary>
/// 诊断页的数据快照。由宿主组装(硬件/日志细节只在宿主层),UI 只负责展示与复制。
/// </summary>
public sealed record DiagnosticsModel(
    IReadOnlyList<FanDiagnosticRow> Fans,
    IReadOnlyList<ChannelDiagnosticRow> Channel,
    string ReportMarkdown,
    string Hint);
