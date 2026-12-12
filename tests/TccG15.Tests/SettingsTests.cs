using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Settings;

namespace TccG15.Tests;

internal sealed class FakeLegacyReader(Dictionary<string, string> values) : ILegacySettingsReader
{
    public string? GetString(string key) => values.TryGetValue(key, out string? v) ? v : null;

    public bool? GetBool(string key) => values.TryGetValue(key, out string? v) ? bool.Parse(v) : null;

    public int? GetInt(string key) => values.TryGetValue(key, out string? v) ? int.Parse(v) : null;
}

public sealed class SettingsTests
{
    [Fact]
    public void NormalizerClampsOutOfRangeValues()
    {
        var input = new AppSettings
        {
            CpuFanSpeed = 999,
            GpuFanSpeed = -5,
            SamplePeriodMs = 10,
            CpuThresholdC = 200,
            GpuThresholdC = 10,
        };

        SettingsNormalizationResult result = SettingsNormalizer.Normalize(input);
        Assert.Equal(255, result.Settings.CpuFanSpeed);
        Assert.Equal(0, result.Settings.GpuFanSpeed);
        Assert.Equal(SettingsNormalizer.MinSamplePeriodMs, result.Settings.SamplePeriodMs);
        Assert.Equal(SettingsNormalizer.MaxCpuThresholdC, result.Settings.CpuThresholdC);
        Assert.Equal(SettingsNormalizer.MinThresholdC, result.Settings.GpuThresholdC);
        Assert.True(result.Issues.Count >= 4);
    }

    [Fact]
    public void GlassDefaultsOffAndRoundTrips()
    {
        var defaults = new AppSettings();
        Assert.False(defaults.GlassEnabled, "glass should default off for performance");
        Assert.True(defaults.MotionEnabled, "motion should default on");

        var custom = defaults with { GlassEnabled = true, MotionEnabled = false };
        Assert.True(custom.GlassEnabled);
        Assert.False(custom.MotionEnabled);

        SettingsNormalizationResult normalized = SettingsNormalizer.Normalize(custom);
        Assert.True(normalized.Settings.GlassEnabled);
        Assert.False(normalized.Settings.MotionEnabled);
    }

    [Fact]
    public void NormalizerRejectsNonSelectableMode()
    {
        SettingsNormalizationResult result = SettingsNormalizer.Normalize(new AppSettings { Mode = ThermalMode.UsttCool });
        Assert.Equal(ThermalMode.Balanced, result.Settings.Mode);
        Assert.True(result.Issues.Count > 0);
    }

    [Fact]
    public void NormalizerAcceptsNullAsDefaults()
    {
        SettingsNormalizationResult result = SettingsNormalizer.Normalize(null);
        Assert.Equal(1000, result.Settings.SamplePeriodMs);
        Assert.Equal(95, result.Settings.CpuThresholdC);
        Assert.True(result.Issues.Count == 1);
    }

    [Fact]
    public void MigratesLegacyRegistryValues()
    {
        var legacy = new FakeLegacyReader(new Dictionary<string, string>
        {
            ["app/mode"] = "G_Mode",
            ["app/fan/cpu/speed"] = "90",
            ["app/fan/gpu/speed"] = "75",
            ["app/fan/cpu/threshold_temp"] = "92",
            ["app/fan/gpu/threshold_temp"] = "80",
            ["app/failsafe_is_on_flag"] = "false",
            ["app/minimize_on_close_flag"] = "true",
        });

        MigrationResult result = SettingsMigrator.FromLegacy(legacy);

        Assert.Equal(7, result.MigratedFields);
        Assert.Equal(ThermalMode.GMode, result.Settings.Mode);
        Assert.Equal(90, result.Settings.CpuFanSpeed);
        Assert.Equal(75, result.Settings.GpuFanSpeed);
        Assert.Equal(92, result.Settings.CpuThresholdC);
        Assert.Equal(80, result.Settings.GpuThresholdC);
        Assert.False(result.Settings.FailSafeEnabled);
        Assert.Equal(true, result.Settings.MinimizeOnClose);
        Assert.Equal("qsettings-1.6.x", result.Settings.MigrationSource);
        Assert.Empty(result.Issues);
    }

    [Fact]
    public void MigrationKeepsDefaultsForMissingKeys()
    {
        var legacy = new FakeLegacyReader(new Dictionary<string, string>());
        MigrationResult result = SettingsMigrator.FromLegacy(legacy);
        Assert.Equal(0, result.MigratedFields);
        Assert.False(result.MigratedAnything);
        Assert.Equal(ThermalMode.Balanced, result.Settings.Mode);
        Assert.Null(result.Settings.MigrationSource);
    }

    [Fact]
    public void UnknownLegacyModeFallsBackWithIssue()
    {
        var legacy = new FakeLegacyReader(new Dictionary<string, string> { ["app/mode"] = "Turbo" });
        MigrationResult result = SettingsMigrator.FromLegacy(legacy);
        Assert.Equal(ThermalMode.Balanced, result.Settings.Mode);
        Assert.True(result.Issues.Count > 0);
    }

    [Fact]
    public void LegacySpeedValuesArePreservedThenNormalized()
    {
        var legacy = new FakeLegacyReader(new Dictionary<string, string>
        {
            ["app/fan/cpu/speed"] = "120",
        });

        MigrationResult result = SettingsMigrator.FromLegacy(legacy);
        Assert.Equal(120, result.Settings.CpuFanSpeed);
    }

    [Fact]
    public void NegativeLegacySpeedIsIgnored()
    {
        var legacy = new FakeLegacyReader(new Dictionary<string, string>
        {
            ["app/fan/cpu/speed"] = "-10",
        });

        MigrationResult result = SettingsMigrator.FromLegacy(legacy);
        Assert.Equal(new AppSettings().CpuFanSpeed, result.Settings.CpuFanSpeed);
        Assert.True(result.Issues.Count > 0);
    }

    [Fact]
    public void NormalizerClampsFailSafeTimings()
    {
        var input = new AppSettings { TriggerDelaySeconds = 1, ResetDelaySeconds = 9999 };
        SettingsNormalizationResult result = SettingsNormalizer.Normalize(input);
        Assert.Equal(SettingsNormalizer.MinTriggerDelaySeconds, result.Settings.TriggerDelaySeconds);
        Assert.Equal(SettingsNormalizer.MaxResetDelaySeconds, result.Settings.ResetDelaySeconds);
        Assert.True(result.Issues.Count >= 2);
    }

    [Fact]
    public void NormalizerSortsAndClampsCurvePoints()
    {
        var input = new AppSettings
        {
            CpuCurve = new[]
            {
                new CurvePointSetting(95, 400),
                new CurvePointSetting(30, -3),
                new CurvePointSetting(60, 150),
                new CurvePointSetting(60, 160),
            },
        };

        SettingsNormalizationResult result = SettingsNormalizer.Normalize(input);
        Assert.Equal(3, result.Settings.CpuCurve.Count);
        Assert.Equal(30, result.Settings.CpuCurve[0].TempC);
        Assert.Equal(0, result.Settings.CpuCurve[0].Speed);
        Assert.Equal(60, result.Settings.CpuCurve[1].TempC);
        Assert.Equal(160, result.Settings.CpuCurve[1].Speed);
        Assert.Equal(255, result.Settings.CpuCurve[2].Speed);
        Assert.True(result.Issues.Count > 0);
    }

    [Fact]
    public void NormalizerDropsSinglePointCurveAndUnknownPreset()
    {
        var input = new AppSettings
        {
            CurvePreset = "涡轮",
            GpuCurve = new[] { new CurvePointSetting(70, 120) },
        };

        SettingsNormalizationResult result = SettingsNormalizer.Normalize(input);
        Assert.Equal("均衡", result.Settings.CurvePreset);
        Assert.Empty(result.Settings.GpuCurve);
        Assert.True(result.Issues.Count >= 2);
    }

    [Fact]
    public void CurveConversionRoundTripsThroughSettings()
    {
        FanCurve custom = new("性能", new[]
        {
            new CurvePoint(40, 100),
            new CurvePoint(70, 180),
            new CurvePoint(95, 255),
        });

        var settings = new AppSettings
        {
            CurveEnabled = true,
            CpuCurve = SettingsConversions.ToPoints(custom),
        };

        FanCurve rebuilt = SettingsConversions.ForRole(settings, FanRole.Cpu);
        Assert.Equal(custom.Points.Count, rebuilt.Points.Count);
        for (int i = 0; i < custom.Points.Count; i++)
        {
            Assert.Equal(custom.Points[i].TempC, rebuilt.Points[i].TempC);
            Assert.Equal(custom.Points[i].Speed, rebuilt.Points[i].Speed);
        }

        // GPU 没有配置曲线 → 回退当前预设。
        FanCurve gpu = SettingsConversions.ForRole(settings, FanRole.Gpu);
        Assert.Equal(SettingsConversions.PresetCurve("均衡").Points.Count, gpu.Points.Count);
    }

    [Fact]
    public void FailSafeOptionsComeFromSettings()
    {
        var settings = new AppSettings
        {
            FailSafeEnabled = false,
            CpuThresholdC = 88,
            GpuThresholdC = 70,
            TriggerDelaySeconds = 15,
            ResetDelaySeconds = 120,
            TripOnSensorFailure = false,
        };

        FailSafeOptions options = SettingsConversions.ToFailSafeOptions(settings);
        Assert.False(options.Enabled);
        Assert.Equal(88, options.CpuThresholdC);
        Assert.Equal(70, options.GpuThresholdC);
        Assert.Equal(15, options.TriggerDelay.TotalSeconds);
        Assert.Equal(120, options.ResetDelay.TotalSeconds);
        Assert.False(options.TripOnSensorFailure);
    }

    [Fact]
    public void NormalizerResetsInsaneWindowGeometry()
    {
        var settings = new AppSettings
        {
            WindowX = 999_999,
            WindowY = -999_999,
            WindowWidth = 10,
            WindowHeight = 99_999,
        };

        SettingsNormalizationResult result = SettingsNormalizer.Normalize(settings);

        Assert.True(result.Settings.WindowX is null);
        Assert.True(result.Settings.WindowY is null);
        Assert.True(result.Settings.WindowWidth is null);
        Assert.True(result.Settings.WindowHeight is null);
        Assert.True(result.Issues.Count >= 4, "expected geometry issues");
    }
}
