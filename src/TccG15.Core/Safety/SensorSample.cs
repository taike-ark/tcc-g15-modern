namespace TccG15.Core.Safety;

/// <summary>
/// 一次采样的温度快照。<c>null</c> 表示该传感器本次读取失败/无效
/// (驱动返回 <c>0xFFFFFFFF</c> 或通道降级),与「0 ℃」严格区分。
/// </summary>
public readonly record struct SensorSample(int? CpuC, int? GpuC)
{
    public bool HasCpu => CpuC.HasValue;

    public bool HasGpu => GpuC.HasValue;

    public bool HasAnyFailure => !HasCpu || !HasGpu;

    public static SensorSample Both(int cpuC, int gpuC) => new(cpuC, gpuC);
}
