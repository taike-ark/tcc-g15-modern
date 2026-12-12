using TccG15.Core.Protocol;

namespace TccG15.Core.Settings;

/// <summary>一次配置修复记录,用于日志/诊断。</summary>
public readonly record struct SettingsIssue(string Field, string Message);

/// <summary>归一化结果。</summary>
public sealed record SettingsNormalizationResult(AppSettings Settings, IReadOnlyList<SettingsIssue> Issues);

/// <summary>
/// 把「任何来源的配置」夹到合法区间。坏 JSON、手改文件、旧版注册表残留都会经过这里,
/// 保证下游永远拿到安全值。
/// </summary>
public static class SettingsNormalizer
{
    public const int MinSamplePeriodMs = 500;
    public const int MaxSamplePeriodMs = 5000;
    public const int MinThresholdC = 50;
    public const int MaxCpuThresholdC = 100;
    public const int MaxGpuThresholdC = 95;
    public const int MinTriggerDelaySeconds = 3;
    public const int MaxTriggerDelaySeconds = 30;
    public const int MinResetDelaySeconds = 10;
    public const int MaxResetDelaySeconds = 300;
    public const int CurveTempMinC = 20;
    public const int CurveTempMaxC = 105;

    public static SettingsNormalizationResult Normalize(AppSettings? input)
    {
        var issues = new List<SettingsIssue>();
        if (input is null)
        {
            issues.Add(new SettingsIssue(nameof(AppSettings), "配置为空,已使用默认值。"));
            return new SettingsNormalizationResult(new AppSettings(), issues);
        }

        AppSettings s = input;

        if (s.SchemaVersion <= 0 || s.SchemaVersion > AppSettings.CurrentSchemaVersion)
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.SchemaVersion), $"未知 schema {s.SchemaVersion},按当前版本处理。"));
            s = s with { SchemaVersion = AppSettings.CurrentSchemaVersion };
        }

        if (!ThermalModes.IsUserSelectable(s.Mode))
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.Mode), $"模式 {s.Mode} 不是用户可选值,回退 Balanced。"));
            s = s with { Mode = ThermalMode.Balanced };
        }

        s = ClampSpeed(s, nameof(AppSettings.CpuFanSpeed), s.CpuFanSpeed, v => s with { CpuFanSpeed = v }, issues);
        s = ClampSpeed(s, nameof(AppSettings.GpuFanSpeed), s.GpuFanSpeed, v => s with { GpuFanSpeed = v }, issues);

        s = ClampThreshold(s, nameof(AppSettings.CpuThresholdC), s.CpuThresholdC, MinThresholdC, MaxCpuThresholdC, v => s with { CpuThresholdC = v }, issues);
        s = ClampThreshold(s, nameof(AppSettings.GpuThresholdC), s.GpuThresholdC, MinThresholdC, MaxGpuThresholdC, v => s with { GpuThresholdC = v }, issues);

        if (s.SamplePeriodMs is < MinSamplePeriodMs or > MaxSamplePeriodMs)
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.SamplePeriodMs), $"采样周期 {s.SamplePeriodMs} ms 越界,已夹取。"));
            s = s with { SamplePeriodMs = Math.Clamp(s.SamplePeriodMs, MinSamplePeriodMs, MaxSamplePeriodMs) };
        }

        if (s.HotKeyVk is < 0x01 or > 0xFE)
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.HotKeyVk), $"热键 0x{s.HotKeyVk:X2} 非法,回退 F17(0x80)。"));
            s = s with { HotKeyVk = 0x80 };
        }

        if (s.HotKeyModifiers is < 0 or > 15)
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.HotKeyModifiers), $"修饰键掩码 {s.HotKeyModifiers} 越界,已清零。"));
            s = s with { HotKeyModifiers = 0 };
        }

        if (s.TriggerDelaySeconds is < MinTriggerDelaySeconds or > MaxTriggerDelaySeconds)
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.TriggerDelaySeconds), $"触发时长 {s.TriggerDelaySeconds} s 越界,已夹取。"));
            s = s with { TriggerDelaySeconds = Math.Clamp(s.TriggerDelaySeconds, MinTriggerDelaySeconds, MaxTriggerDelaySeconds) };
        }

        if (s.ResetDelaySeconds is < MinResetDelaySeconds or > MaxResetDelaySeconds)
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.ResetDelaySeconds), $"复位延迟 {s.ResetDelaySeconds} s 越界,已夹取。"));
            s = s with { ResetDelaySeconds = Math.Clamp(s.ResetDelaySeconds, MinResetDelaySeconds, MaxResetDelaySeconds) };
        }

        if (s.WindowWidth is int width && (width < 640 || width > 7680))
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.WindowWidth), $"窗口宽度 {width} 不合理,改为居中默认。"));
            s = s with { WindowWidth = null };
        }

        if (s.WindowHeight is int height && (height < 480 || height > 4320))
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.WindowHeight), $"窗口高度 {height} 不合理,改为居中默认。"));
            s = s with { WindowHeight = null };
        }

        if (s.WindowX is int x && (x < -20000 || x > 20000))
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.WindowX), $"窗口 X={x} 越界,改为居中。"));
            s = s with { WindowX = null };
        }

        if (s.WindowY is int y && (y < -20000 || y > 20000))
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.WindowY), $"窗口 Y={y} 越界,改为居中。"));
            s = s with { WindowY = null };
        }

        if (!CurvePresetNames.Contains(s.CurvePreset))
        {
            issues.Add(new SettingsIssue(nameof(AppSettings.CurvePreset), $"未知曲线预设 '{s.CurvePreset}',回退 均衡。"));
            s = s with { CurvePreset = CurvePresetNames[1] };
        }

        s = NormalizeCurve(s, nameof(AppSettings.CpuCurve), s.CpuCurve, v => s with { CpuCurve = v }, issues);
        s = NormalizeCurve(s, nameof(AppSettings.GpuCurve), s.GpuCurve, v => s with { GpuCurve = v }, issues);

        return new SettingsNormalizationResult(s, issues);
    }

    /// <summary>曲线预设名(与 <c>CurveEvaluator.Presets</c> 对应)。</summary>
    public static readonly IReadOnlyList<string> CurvePresetNames = new[] { "静音", "均衡", "性能" };

    /// <summary>去掉越界/重复温度的曲线节点;少于 2 点的曲线视为「未配置」,回退预设。</summary>
    private static AppSettings NormalizeCurve(
        AppSettings s,
        string field,
        IReadOnlyList<CurvePointSetting>? points,
        Func<IReadOnlyList<CurvePointSetting>, AppSettings> apply,
        List<SettingsIssue> issues)
    {
        if (points is null || points.Count == 0)
        {
            return s;
        }

        var cleaned = new List<CurvePointSetting>(points.Count);
        foreach (CurvePointSetting p in points)
        {
            int temp = Math.Clamp(p.TempC, CurveTempMinC, CurveTempMaxC);
            int speed = Math.Clamp(p.Speed, 0, 255);
            if (temp != p.TempC || speed != p.Speed)
            {
                issues.Add(new SettingsIssue(field, $"曲线节点 ({p.TempC}℃, {p.Speed}) 越界,已夹取为 ({temp}℃, {speed})。"));
            }

            cleaned.Add(new CurvePointSetting(temp, speed));
        }

        cleaned.Sort(static (a, b) => a.TempC.CompareTo(b.TempC));

        var deduped = new List<CurvePointSetting>(cleaned.Count);
        foreach (CurvePointSetting p in cleaned)
        {
            if (deduped.Count > 0 && deduped[^1].TempC == p.TempC)
            {
                deduped[^1] = p;
                continue;
            }

            deduped.Add(p);
        }

        if (deduped.Count < 2)
        {
            issues.Add(new SettingsIssue(field, "曲线少于 2 个节点,已回退预设曲线。"));
            return apply(Array.Empty<CurvePointSetting>());
        }

        return apply(deduped);
    }

    private static AppSettings ClampSpeed(
        AppSettings s,
        string field,
        int value,
        Func<int, AppSettings> apply,
        List<SettingsIssue> issues)
    {
        int clamped = Math.Clamp(value, 0, 255);
        if (clamped == value)
        {
            return s;
        }

        issues.Add(new SettingsIssue(field, $"转速 {value} 越界,夹取为 {clamped}。"));
        return apply(clamped);
    }

    private static AppSettings ClampThreshold(
        AppSettings s,
        string field,
        int value,
        int min,
        int max,
        Func<int, AppSettings> apply,
        List<SettingsIssue> issues)
    {
        int clamped = Math.Clamp(value, min, max);
        if (clamped == value)
        {
            return s;
        }

        issues.Add(new SettingsIssue(field, $"阈值 {value} ℃ 越界,夹取为 {clamped} ℃。"));
        return apply(clamped);
    }
}
