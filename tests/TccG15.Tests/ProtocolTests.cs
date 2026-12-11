using TccG15.Core.Protocol;

namespace TccG15.Tests;

public sealed class ProtocolTests
{
    [Fact]
    public void SensorTemperatureEncodesIdAndSelector()
    {
        Assert.Equal(0x0104u, AwccArg.SensorTemperature(1));
        Assert.Equal(0x3004u, AwccArg.SensorTemperature(48));
    }

    [Fact]
    public void FanReadsUseSelectors5And6()
    {
        Assert.Equal(0x3105u, AwccArg.FanRpm(49));
        Assert.Equal(0x3206u, AwccArg.FanRpmPercent(50));
        Assert.Equal(0x6305u, AwccArg.FanRpm(99));
    }

    [Fact]
    public void FanSensorCountAndAtIndex()
    {
        Assert.Equal(0x3301u, AwccArg.FanSensorCount(51));
        // (i << 16) | (fanId << 8) | 2
        Assert.Equal(0x00003202u, AwccArg.FanSensorAt(50, 0));
        Assert.Equal(0x00003202u + (1u << 16), AwccArg.FanSensorAt(50, 1));
        Assert.Equal(0x023202u, AwccArg.FanSensorAt(50, 2));
    }

    [Fact]
    public void ThermalModeArgUsesSelector1()
    {
        Assert.Equal(0x0001u, AwccArg.ThermalModeArg(ThermalMode.Custom));
        Assert.Equal(0x9701u, AwccArg.ThermalModeArg(ThermalMode.Balanced));
        Assert.Equal(0xA001u, AwccArg.ThermalModeArg(ThermalMode.UsttBalanced));
        Assert.Equal(0xAB01u, AwccArg.ThermalModeArg(ThermalMode.GMode));
    }

    [Fact]
    public void FanSpeedClampsTo8Bits()
    {
        Assert.Equal(0x003302u, AwccArg.FanSpeed(51, 0));
        Assert.Equal(0x643302u, AwccArg.FanSpeed(51, 100));
        Assert.Equal(0xC83302u, AwccArg.FanSpeed(51, 200));
        Assert.Equal(0xFF3302u, AwccArg.FanSpeed(51, 999), "over-range clamps to 255");
        Assert.Equal(0x003302u, AwccArg.FanSpeed(51, -5), "negative clamps to 0");
    }

    [Fact]
    public void IdsOutsideProtocolRangeAreRejected()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => AwccArg.SensorTemperature(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => AwccArg.SensorTemperature(49));
        Assert.Throws<ArgumentOutOfRangeException>(() => AwccArg.FanRpm(48));
        Assert.Throws<ArgumentOutOfRangeException>(() => AwccArg.FanRpm(100));
        Assert.Throws<ArgumentOutOfRangeException>(() => AwccArg.FanSensorAt(50, 256));
    }

    [Fact]
    public void TryVariantsReportRangeWithoutThrowing()
    {
        Assert.True(AwccArg.TrySensorTemperature(1, out uint arg));
        Assert.Equal(0x0104u, arg);
        Assert.False(AwccArg.TrySensorTemperature(0, out _));
        Assert.True(AwccArg.TryFanSpeed(51, 300, out uint speedArg));
        Assert.Equal(0xFF3302u, speedArg);
        Assert.False(AwccArg.TryFanSpeed(1, 100, out _));
    }

    [Fact]
    public void ResultInterpretsInvalidAndSuccess()
    {
        Assert.False(AwccResult.TryGetValue(AwccResult.Invalid, out _));
        Assert.True(AwccResult.TryGetValue(64, out int value));
        Assert.Equal(64, value);
        Assert.True(AwccResult.IsSuccess(0));
        Assert.False(AwccResult.IsSuccess(1));
    }

    [Fact]
    public void ResultNormalizesComVariants()
    {
        Assert.True(AwccResult.TryNormalize(55, out uint fromInt));
        Assert.Equal(55u, fromInt);

        Assert.True(AwccResult.TryNormalize(-1, out uint fromNegOne));
        Assert.Equal(AwccResult.Invalid, fromNegOne);
        Assert.False(AwccResult.TryGetValue(fromNegOne, out _));

        Assert.True(AwccResult.TryNormalize("2180", out uint fromString));
        Assert.Equal(2180u, fromString);

        Assert.False(AwccResult.TryNormalize(null, out _));
        Assert.False(AwccResult.TryNormalize(4294967295L + 1L, out _));
        Assert.False(AwccResult.TryNormalize(3.14, out _));
    }

    [Fact]
    public void LegacyModeNamesRoundTrip()
    {
        Assert.True(ThermalModes.TryParseLegacy("G_Mode", out ThermalMode gmode));
        Assert.Equal(ThermalMode.GMode, gmode);
        Assert.Equal("G_Mode", ThermalModes.ToLegacyName(gmode));

        Assert.True(ThermalModes.TryParseLegacy("Balanced", out ThermalMode balanced));
        Assert.Equal(ThermalMode.Balanced, balanced);

        Assert.False(ThermalModes.TryParseLegacy("nonsense", out _));
        Assert.False(ThermalModes.IsUserSelectable(ThermalMode.UsttCool));
    }
}
