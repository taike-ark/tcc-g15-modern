namespace TccG15.Core.Devices;

/// <summary>
/// 独显温度来源（可选）。用于「AWCC 不提供 GPU 温度」的机型：
/// 2026-12-11 真机实测 Dell G15 5510(RTX 3050 Ti)的 AWCC 传感器 6 恒为 0 ℃，
/// 而 NVIDIA 驱动能给出真实温度。采样层优先用这里，读不到再回退 AWCC。
/// </summary>
public interface IGpuTemperatureSource
{
    /// <summary>显卡型号（NVML 返回的名字）；读不到时为 <c>null</c>。</summary>
    string? Name { get; }

    /// <summary>读独显温度（℃）；不可用时返回 <c>null</c>（不要抛异常）。</summary>
    int? ReadTemperature();
}
