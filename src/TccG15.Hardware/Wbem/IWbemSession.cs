using System.Runtime.Versioning;

namespace TccG15.Hardware.Wbem;

/// <summary>
/// WMI 脚本 API(<c>WbemScripting</c>)的最小封装。
/// 抽成接口的目的:让 <see cref="ComAwccChannel"/> 的映射/错误处理可以离线单测,
/// 不需要管理员权限、也不需要真机。
/// </summary>
public interface IWbemSession : IDisposable
{
    bool IsOpen { get; }

    /// <summary>最近一次失败原因(COM 异常文本),成功时为 null。</summary>
    string? LastError { get; }

    /// <summary>方法入参名(诊断页展示;未知时返回 null)。</summary>
    string? GetInParameterName(string methodName);

    /// <summary>调用一次方法。<paramref name="raw"/> 为驱动返回值。</summary>
    bool TryInvoke(string methodName, uint arg, out uint raw);
}

/// <summary>
/// 可编程的 WMI 会话:用于单测与 <c>--simulate</c> 探针演示。
/// 不触碰真实 WMI,因此在沙箱/离线环境也能跑。
/// </summary>
public sealed class SimulatedWbemSession : IWbemSession
{
    private readonly Dictionary<string, Func<uint, (bool Ok, uint Raw)>> _handlers = new(StringComparer.Ordinal);

    public SimulatedWbemSession()
    {
        // 默认行为:Thermal_Information 返回 50,其余返回 0(成功)。
        _handlers["Thermal_Information"] = _ => (true, 50u);
        _handlers["GetFanSensors"] = _ => (true, 0u);
        _handlers["Thermal_Control"] = _ => (true, 0u);
    }

    public bool IsOpen { get; set; } = true;

    public string? LastError { get; set; }

    public Dictionary<string, string?> InParameterNames { get; } = new(StringComparer.Ordinal)
    {
        ["Thermal_Information"] = "arg",
        ["GetFanSensors"] = "arg",
        ["Thermal_Control"] = "arg",
    };

    public List<(string Method, uint Arg)> Calls { get; } = new();

    public void Handle(string methodName, Func<uint, (bool Ok, uint Raw)> handler) => _handlers[methodName] = handler;

    public string? GetInParameterName(string methodName) =>
        InParameterNames.TryGetValue(methodName, out string? name) ? name : null;

    public bool TryInvoke(string methodName, uint arg, out uint raw)
    {
        Calls.Add((methodName, arg));

        if (!IsOpen)
        {
            raw = 0;
            LastError = "session closed";
            return false;
        }

        if (!_handlers.TryGetValue(methodName, out Func<uint, (bool Ok, uint Raw)>? handler))
        {
            raw = 0;
            LastError = $"method '{methodName}' not simulated";
            return false;
        }

        (bool ok, uint value) = handler(arg);
        raw = value;
        if (!ok)
        {
            LastError = "simulated transport failure";
        }

        return ok;
    }

    public void Dispose() => IsOpen = false;
}
