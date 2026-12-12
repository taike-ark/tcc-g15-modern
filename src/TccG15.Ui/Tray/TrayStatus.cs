using TccG15.Core.Protocol;

namespace TccG15.Ui.Tray;

/// <summary>托盘弹出层需要的最小状态快照;不泄漏宿主/硬件类型。</summary>
public sealed record TrayStatus(
    int? CpuC,
    int? GpuC,
    int? CpuRpm,
    int? GpuRpm,
    ThermalMode Mode,
    string? CurveName,
    string? Health,
    bool Autostart,
    bool Simulated)
{
    public static TrayStatus Empty { get; } = new(
        null, null, null, null, ThermalMode.Balanced, null, null, false, false);
}
