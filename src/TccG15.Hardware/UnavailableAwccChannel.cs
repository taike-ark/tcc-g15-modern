using TccG15.Core.Devices;
using TccG15.Core.Protocol;

namespace TccG15.Hardware;

/// <summary>
/// 通道不可用时的占位实现:每次调用都明确失败,让 <see cref="AwccDevice"/> 走「降级/不可用」路径。
/// 用途:非 Dell 机器或驱动缺失时程序**仍然能启动**,UI 显示降级态而不是崩溃。
/// </summary>
public sealed class UnavailableAwccChannel : IAwccChannel
{
    public UnavailableAwccChannel(string? reason = null) => Reason = reason ?? "AWCC WMI 通道不可用";

    public string Reason { get; }

    public bool IsOpen => false;

    public string? LastError => Reason;

    public bool TryInvoke(AwccMethod method, uint arg, out uint raw)
    {
        _ = method;
        _ = arg;
        raw = AwccResult.Invalid;
        return false;
    }

    public void Dispose()
    {
    }
}
