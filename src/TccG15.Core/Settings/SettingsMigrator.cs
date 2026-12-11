using TccG15.Core.Protocol;

namespace TccG15.Core.Settings;

/// <summary>
/// 旧版 <c>QSettings</c>(注册表 <c>HKCU\Software\github.com/AlexIII/tcc-g15\AWCC</c>)迁移。
/// 只读不写:迁移后旧键保持原样,用户随时可以退回去用旧版。
/// </summary>
public static class SettingsMigrator
{
    public const string KeyMode = "app/mode";
    public const string KeyCpuSpeed = "app/fan/cpu/speed";
    public const string KeyCpuThreshold = "app/fan/cpu/threshold_temp";
    public const string KeyGpuSpeed = "app/fan/gpu/speed";
    public const string KeyGpuThreshold = "app/fan/gpu/threshold_temp";
    public const string KeyFailSafe = "app/failsafe_is_on_flag";
    public const string KeyMinimizeOnClose = "app/minimize_on_close_flag";

    public static MigrationResult FromLegacy(ILegacySettingsReader legacy)
    {
        ArgumentNullException.ThrowIfNull(legacy);

        var issues = new List<SettingsIssue>();
        AppSettings defaults = new();
        AppSettings s = defaults;
        int migratedFields = 0;

        string? modeText = legacy.GetString(KeyMode);
        if (!string.IsNullOrEmpty(modeText))
        {
            if (ThermalModes.TryParseLegacy(modeText, out ThermalMode mode))
            {
                s = s with { Mode = mode };
                migratedFields++;
            }
            else
            {
                issues.Add(new SettingsIssue(KeyMode, $"无法识别的模式 '{modeText}',保留默认 {defaults.Mode}。"));
            }
        }

        (s, migratedFields) = ApplyInt(legacy, s, KeyCpuSpeed, migratedFields, v => s with { CpuFanSpeed = v }, issues);
        (s, migratedFields) = ApplyInt(legacy, s, KeyGpuSpeed, migratedFields, v => s with { GpuFanSpeed = v }, issues);
        (s, migratedFields) = ApplyInt(legacy, s, KeyCpuThreshold, migratedFields, v => s with { CpuThresholdC = v }, issues);
        (s, migratedFields) = ApplyInt(legacy, s, KeyGpuThreshold, migratedFields, v => s with { GpuThresholdC = v }, issues);

        bool? failSafe = legacy.GetBool(KeyFailSafe);
        if (failSafe is bool fs)
        {
            s = s with { FailSafeEnabled = fs };
            migratedFields++;
        }

        bool? minimize = legacy.GetBool(KeyMinimizeOnClose);
        if (minimize is bool m)
        {
            s = s with { MinimizeOnClose = m };
            migratedFields++;
        }

        SettingsNormalizationResult normalized = SettingsNormalizer.Normalize(s with { MigrationSource = migratedFields > 0 ? "qsettings-1.6.x" : null });
        issues.AddRange(normalized.Issues);

        return new MigrationResult(normalized.Settings, issues, migratedFields);
    }

    private static (AppSettings Settings, int Migrated) ApplyInt(
        ILegacySettingsReader legacy,
        AppSettings s,
        string key,
        int migrated,
        Func<int, AppSettings> apply,
        List<SettingsIssue> issues)
    {
        int? value = legacy.GetInt(key);
        if (value is not int v)
        {
            return (s, migrated);
        }

        // 旧版滑杆范围是 0..120,下游是 0..255;这里按「原值直传」保留旧行为,
        // 由 SettingsNormalizer 夹取到 0..255(见 docs/07 §6 待真机确认项 2)。
        if (v < 0)
        {
            issues.Add(new SettingsIssue(key, $"负值 {v} 已忽略。"));
            return (s, migrated);
        }

        return (apply(v), migrated + 1);
    }
}

public sealed record MigrationResult(AppSettings Settings, IReadOnlyList<SettingsIssue> Issues, int MigratedFields)
{
    public bool MigratedAnything => MigratedFields > 0;
}
