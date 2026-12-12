using System.Collections.Concurrent;
using System.Runtime.Versioning;
using TccG15.Core.Protocol;

namespace TccG15.Hardware.Wbem;

/// <summary>
/// 真实 WMI 会话:用 <c>WbemScripting.SWbemLocator</c> 走 COM(系统自带,零 NuGet),
/// 连接 <c>root\WMI</c> 并绑定 <c>AWCCWmiMethodFunction</c> 单例。
/// </summary>
/// <remarks>
/// 关键事实(2026-12-08 在 Dell G15 5510 / BIOS 1.43.0 上实测):
/// <list type="bullet">
/// <item>方法签名是 <c>bool Thermal_Information(uint32 arg2, out uint32 argr)</c> ——
/// **返回值是布尔成功标志,数据在出参 <c>argr</c> 里**;此前按「ReturnValue 就是数值」实现,
/// 在本机会 100% 失败(上游 python 用 <c>method(arg)[0]</c> 取到的是第一个出参,不是 ReturnValue)。</item>
/// <item>不能用 <c>service.Get(instance.Path_.Path)</c> 再取对象:本机 provider 对完整路径返回「找不到」。
/// 必须直接用查询结果里的实例对象 <c>ExecMethod_</c>。</item>
/// </list>
/// </remarks>
[SupportedOSPlatform("windows")]
public sealed class ComWbemSession : IWbemSession
{
    public const string WmiClassName = "AWCCWmiMethodFunction";
    public const string Namespace = @"root\WMI";

    /// <summary>入参名候选(按实测优先:本机是 <c>arg2</c>)。</summary>
    private static readonly string[] FallbackInParamNames = ["arg2", "arg", "Arg0", "Argument"];

    /// <summary>出参名候选(本机是 <c>argr</c>;老机型/其它驱动可能不同,最后再兜底扫一遍)。</summary>
    private static readonly string[] OutValueNames = ["argr", "arg1", "ReturnValue"];

    private readonly dynamic _instance;
    private readonly string _instancePath;
    private readonly ConcurrentDictionary<string, string?> _inParamNames = new(StringComparer.Ordinal);
    private bool _disposed;

    private ComWbemSession(dynamic instance, string instancePath)
    {
        _instance = instance;
        _instancePath = instancePath;
    }

    public bool IsOpen => !_disposed && _instancePath.Length > 0;

    public string? LastError { get; private set; }

    /// <summary>
    /// 打开会话。失败时返回 null 并给出人能看懂的原因(而不是 COM 错误码)。
    /// </summary>
    public static ComWbemSession? TryOpen(out string? error)
    {
        try
        {
            Type? locatorType = Type.GetTypeFromProgID("WbemScripting.SWbemLocator");
            if (locatorType is null)
            {
                error = "WbemScripting.SWbemLocator 未注册(系统组件缺失或 WMI 服务未启动)。";
                return null;
            }

            dynamic locator = Activator.CreateInstance(locatorType)!;
            dynamic service = locator.ConnectServer(".", Namespace);
            service.Security_.ImpersonationLevel = 3; // Impersonate

            dynamic set = service.ExecQuery($"SELECT * FROM {WmiClassName}");
            int count = (int)set.Count;
            if (count <= 0)
            {
                error = $"WMI 类 {Namespace}:{WmiClassName} 没有实例:驱动未安装、机型不支持,或当前不是管理员。";
                return null;
            }

            // 直接持有实例对象:本机 provider 对 service.Get(完整路径) 会报「找不到」。
            dynamic instance = set.ItemIndex(0);
            string path = (string)instance.Path_.Path;
            error = null;
            return new ComWbemSession(instance, path);
        }
        catch (Exception ex)
        {
            error = $"连接 WMI 失败:{ex.Message}";
            return null;
        }
    }

    public string? GetInParameterName(string methodName)
    {
        if (_inParamNames.TryGetValue(methodName, out string? cached))
        {
            return cached;
        }

        string? discovered = null;
        try
        {
            dynamic method = _instance.Methods_.Item(methodName);
            dynamic properties = method.InParameters.Properties_;
            discovered = FirstPropertyName(properties);
        }
        catch (Exception ex)
        {
            LastError = $"读取 {methodName} 入参名失败:{ex.Message}";
        }

        _inParamNames[methodName] = discovered;
        return discovered;
    }

    /// <summary>
    /// 取第一个入参名。优先按索引枚举(拿到真实名字),索引接口不可用时再按候选名探测。
    /// </summary>
    private static string? FirstPropertyName(dynamic properties)
    {
        try
        {
            int count = (int)properties.Count;
            for (int i = 0; i < count; i++)
            {
                dynamic property = properties.ItemIndex(i);
                if (property.Name is string name && !string.IsNullOrEmpty(name))
                {
                    return name;
                }
            }
        }
        catch (Exception)
        {
            // 某些 COM 绑定不暴露 ItemIndex;继续按名字探测。
        }

        foreach (string candidate in FallbackInParamNames)
        {
            try
            {
                dynamic property = properties.Item(candidate);
                if (property is not null)
                {
                    return candidate;
                }
            }
            catch (Exception)
            {
                // 该名字不存在:试下一个。
            }
        }

        return null;
    }

    public bool TryInvoke(string methodName, uint arg, out uint raw)
    {
        raw = AwccResult.Invalid;
        if (!IsOpen)
        {
            LastError = "session is not open";
            return false;
        }

        string? parameterName = GetInParameterName(methodName);
        foreach (string candidate in Candidates(parameterName))
        {
            try
            {
                dynamic method = _instance.Methods_.Item(methodName);
                dynamic inParams = method.InParameters.SpawnInstance_();
                inParams.Properties_.Item(candidate).Value = arg;

                // 实测:本机 provider 只接受「两个参数」的调用形式;
                // 传 (path, name, in, out, flags) 或 4 参数版本都会失败。
                dynamic outParams = _instance.ExecMethod_(methodName, inParams);
                if (!TryReadOutValue(outParams, out raw))
                {
                    // 「调用成功但出参读不到」不能当成功:否则降级机制永远不会触发。
                    raw = AwccResult.Invalid;
                    LastError = $"{methodName}({candidate}) 出参无法解析(ReturnValue/argr)。";
                    return false;
                }

                LastError = null;
                return true;
            }
            catch (Exception ex)
            {
                LastError = $"{methodName}({candidate}) 调用失败:{ex.Message}";
            }
        }

        raw = AwccResult.Invalid;
        return false;
    }

    /// <summary>
    /// 从出参里取值:先按名字读 <c>argr</c>,再兜底枚举所有出参,取第一个能规范化成 uint 的
    /// (跳过布尔型的 ReturnValue,它是成功标志而不是数据)。
    /// </summary>
    private static bool TryReadOutValue(dynamic outParams, out uint raw)
    {
        raw = AwccResult.Invalid;
        if (outParams is null)
        {
            return false;
        }

        dynamic properties = outParams.Properties_;

        foreach (string name in OutValueNames)
        {
            try
            {
                dynamic property = properties.Item(name);
                object? value = property.Value;

                // ReturnValue 在真实驱动上是 bool:只当成功标志,不当数值。
                if (value is bool)
                {
                    continue;
                }

                if (AwccResult.TryNormalize(value, out uint parsed))
                {
                    raw = parsed;
                    return true;
                }
            }
            catch (Exception)
            {
                // 该出参不存在:试下一个候选。
            }
        }

        // 兜底:枚举出参,取第一个非布尔的整数。
        try
        {
            int count = (int)properties.Count;
            for (int i = 0; i < count; i++)
            {
                dynamic property = properties.ItemIndex(i);
                object? value = property.Value;
                if (value is bool)
                {
                    continue;
                }

                if (AwccResult.TryNormalize(value, out uint parsed))
                {
                    raw = parsed;
                    return true;
                }
            }
        }
        catch (Exception)
        {
            // 枚举不可用:保持 Invalid。
        }

        return false;
    }

    private static IEnumerable<string> Candidates(string? discovered)
    {
        if (!string.IsNullOrEmpty(discovered))
        {
            yield return discovered;
        }

        foreach (string name in FallbackInParamNames)
        {
            if (!string.Equals(name, discovered, StringComparison.Ordinal))
            {
                yield return name;
            }
        }
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        try
        {
            // 显式释放 COM 引用,避免长时间运行时 RCW 堆积。
            System.Runtime.InteropServices.Marshal.FinalReleaseComObject(_instance);
        }
        catch
        {
            // COM 释放失败不影响退出。
        }
    }
}
