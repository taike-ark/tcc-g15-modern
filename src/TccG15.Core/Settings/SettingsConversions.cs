using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.Safety;

namespace TccG15.Core.Settings;

/// <summary>
/// 配置模型 ↔ 运行时对象的转换。放在 Core 里是为了让宿主和 UI 共用同一套规则
/// (UI 保存什么、宿主就用什么),并且可以离线单测。
/// </summary>
public static class SettingsConversions
{
    /// <summary>预设曲线;未知或空名称回退「均衡」。</summary>
    public static FanCurve PresetCurve(string? name) => name switch
    {
        "静音" => CurveEvaluator.Presets.Quiet,
        "性能" => CurveEvaluator.Presets.Performance,
        _ => CurveEvaluator.Presets.Balanced,
    };

    /// <summary>
    /// 按配置给某个角色构造曲线:配置里有 ≥2 个节点时用配置,否则用预设。
    /// <paramref name="role"/> 为 <see cref="FanRole.Cpu"/>/<see cref="FanRole.Gpu"/>。
    /// </summary>
    public static FanCurve ForRole(AppSettings settings, FanRole role)
    {
        ArgumentNullException.ThrowIfNull(settings);
        IReadOnlyList<CurvePointSetting> points = role == FanRole.Cpu ? settings.CpuCurve : settings.GpuCurve;
        if (points is null || points.Count < 2)
        {
            return PresetCurve(settings.CurvePreset);
        }

        var mapped = new CurvePoint[points.Count];
        for (int i = 0; i < points.Count; i++)
        {
            mapped[i] = new CurvePoint(points[i].TempC, points[i].Speed);
        }

        return new FanCurve(role == FanRole.Cpu ? "CPU 自定义" : "GPU 自定义", mapped);
    }

    /// <summary>把曲线写回配置节点(往返一致;UI 保存时调用)。</summary>
    public static IReadOnlyList<CurvePointSetting> ToPoints(FanCurve curve)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var result = new CurvePointSetting[curve.Points.Count];
        for (int i = 0; i < curve.Points.Count; i++)
        {
            result[i] = new CurvePointSetting(curve.Points[i].TempC, curve.Points[i].Speed);
        }

        return result;
    }

    /// <summary>把配置翻译成失效保护参数。</summary>
    public static FailSafeOptions ToFailSafeOptions(AppSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return new FailSafeOptions
        {
            Enabled = settings.FailSafeEnabled,
            CpuThresholdC = settings.CpuThresholdC,
            GpuThresholdC = settings.GpuThresholdC,
            TriggerDelay = TimeSpan.FromSeconds(settings.TriggerDelaySeconds),
            ResetDelay = TimeSpan.FromSeconds(settings.ResetDelaySeconds),
            TripOnSensorFailure = settings.TripOnSensorFailure,
        };
    }
}
