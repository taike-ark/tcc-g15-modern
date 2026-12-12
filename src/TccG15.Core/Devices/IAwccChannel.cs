namespace TccG15.Core.Devices;

/// <summary>通道健康状况。UI 与失效保护都依据它决定「还能不能信这些数」。</summary>
public enum ChannelHealth
{
    /// <summary>尚未探测。</summary>
    Unknown = 0,

    /// <summary>正常。</summary>
    Ok = 1,

    /// <summary>有失败但还能读(降级)。</summary>
    Degraded = 2,

    /// <summary>连续失败过多,已停止调用,等待恢复探测。</summary>
    Unavailable = 3,
}

/// <summary>
/// 硬件通道抽象:只负责「把 (方法, arg) 打给驱动,拿回一个 uint」。
/// 业务语义(温度/转速/模式)全部在 <see cref="AwccDevice"/> 之上。
/// </summary>
public interface IAwccChannel : IDisposable
{
    /// <summary>
    /// 调用一次 WMI 方法。<paramref name="raw"/> 为驱动返回值(<c>0xFFFFFFFF</c> 表示无效)。
    /// 返回 <c>false</c> 表示**传输层**失败(COM 异常、驱动缺失、权限不足),与「返回值无效」区分开。
    /// </summary>
    bool TryInvoke(Protocol.AwccMethod method, uint arg, out uint raw);

    /// <summary>通道是否可用(实例是否拿到)。</summary>
    bool IsOpen { get; }
}
