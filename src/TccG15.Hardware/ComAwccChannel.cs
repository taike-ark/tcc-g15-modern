using System.Runtime.Versioning;
using TccG15.Core.Devices;
using TccG15.Core.Protocol;
using TccG15.Hardware.Wbem;

namespace TccG15.Hardware;

/// <summary>
/// 真实硬件通道:把 <see cref="AwccMethod"/> 映射成 WMI 方法名并调用。
/// 业务语义(温度/转速/模式)不在这里,由 <see cref="AwccDevice"/> 负责。
/// </summary>
[SupportedOSPlatform("windows")]
public sealed class ComAwccChannel : IAwccChannel
{
    public const string MethodThermalInformation = "Thermal_Information";
    public const string MethodFanSensors = "GetFanSensors";
    public const string MethodThermalControl = "Thermal_Control";

    private readonly IWbemSession _session;

    internal ComAwccChannel(IWbemSession session) => _session = session;

    public bool IsOpen => _session.IsOpen;

    public string? LastError => _session.LastError;

    /// <summary>打开真实通道。失败返回 null 并给出原因(驱动缺失/非管理员/WMI 异常)。</summary>
    public static ComAwccChannel? TryOpen(out string? error)
    {
        ComWbemSession? session = ComWbemSession.TryOpen(out error);
        return session is null ? null : new ComAwccChannel(session);
    }

    /// <summary>测试/演示用:注入自定义会话。</summary>
    public static ComAwccChannel FromSession(IWbemSession session) => new(session);

    public static string GetMethodName(AwccMethod method) => method switch
    {
        AwccMethod.ThermalInformation => MethodThermalInformation,
        AwccMethod.FanSensors => MethodFanSensors,
        AwccMethod.ThermalControl => MethodThermalControl,
        _ => throw new ArgumentOutOfRangeException(nameof(method), method, "unknown AwccMethod"),
    };

    public bool TryInvoke(AwccMethod method, uint arg, out uint raw) =>
        _session.TryInvoke(GetMethodName(method), arg, out raw);

    /// <summary>诊断用:读出某个方法的入参名(拿不到时返回 null)。</summary>
    public string? GetInParameterNameForDiagnostics(string methodName) => _session.GetInParameterName(methodName);

    public void Dispose() => _session.Dispose();
}
