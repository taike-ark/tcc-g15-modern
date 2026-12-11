using TccG15.Core.Devices;
using TccG15.Core.Protocol;
using TccG15.Core.Time;
using TccG15.Hardware;

namespace TccG15.Tests;

/// <summary>把模拟通道包一层,用于改写特定调用的返回值(故障注入)。</summary>
internal sealed class DelegatingChannel(IAwccChannel inner, Func<AwccMethod, uint, uint?> intercept) : IAwccChannel
{
    public int InterceptedCalls { get; private set; }

    public bool IsOpen => inner.IsOpen;

    public bool TryInvoke(AwccMethod method, uint arg, out uint raw)
    {
        if (intercept(method, arg) is uint forced)
        {
            InterceptedCalls++;
            raw = forced;
            return true;
        }

        return inner.TryInvoke(method, arg, out raw);
    }

    public void Dispose() => inner.Dispose();
}

public sealed class DeviceTests
{
    private static (AwccDevice Device, SimulatedAwccChannel Channel, ManualClock Clock) Create(
        SimulatedChannelOptions? options = null,
        AwccDeviceOptions? deviceOptions = null)
    {
        var channel = new SimulatedAwccChannel(options);
        var clock = new ManualClock();
        return (new AwccDevice(channel, clock, deviceOptions), channel, clock);
    }

    [Fact]
    public void ReadsTemperatureForKnownSensor()
    {
        (AwccDevice device, _, _) = Create();
        Assert.Equal(55, device.ReadTemperature(1) ?? -1);
        Assert.Equal(48, device.ReadTemperature(6) ?? -1);
    }

    [Fact]
    public void InvalidIdsAreRejectedWithoutTouchingHardware()
    {
        (AwccDevice device, SimulatedAwccChannel channel, _) = Create();
        Assert.Null(device.ReadTemperature(0));
        Assert.Null(device.ReadFanRpm(10));
        Assert.False(device.SetFanSpeed(10, 100));
        Assert.Equal(0, channel.Invocations);
    }

    [Fact]
    public void SensorFailureReturnsNullNotZero()
    {
        (AwccDevice device, _, _) = Create(new SimulatedChannelOptions { TemperatureInvalid = true });
        Assert.Null(device.ReadTemperature(1));
    }

    [Fact]
    public void SetModeWritesRequiredArg()
    {
        (AwccDevice device, SimulatedAwccChannel channel, _) = Create();
        Assert.True(device.SetMode(ThermalMode.GMode));
        Assert.Equal(ThermalMode.GMode, channel.CurrentMode);
    }

    [Fact]
    public void BalancedProbesUsttOnceAndDoesNotDoubleWrite()
    {
        (AwccDevice device, SimulatedAwccChannel channel, _) = Create();
        Assert.True(device.SetMode(ThermalMode.Balanced));
        Assert.Equal(ThermalMode.UsttBalanced, channel.CurrentMode);
        Assert.Equal(1, channel.Calls.Count, "first balanced switch must be a single write");
        Assert.Equal(0xA001u, channel.Calls[0].Arg);
        Assert.Equal(true, device.UsttBalancedWorks);

        Assert.True(device.SetMode(ThermalMode.Balanced));
        Assert.Equal(2, channel.Calls.Count);
        Assert.Equal(0xA001u, channel.Calls[1].Arg);
    }

    [Fact]
    public void BalancedFallsBackTo151WhenUsttRejected()
    {
        var simulated = new SimulatedAwccChannel();
        // 拒绝 USTT(160):返回非 0 表示失败。
        var channel = new DelegatingChannel(simulated, (method, arg) =>
            method == AwccMethod.ThermalControl && arg == 0xA001u ? 1u : null);
        var device = new AwccDevice(channel, new ManualClock());

        Assert.True(device.SetMode(ThermalMode.Balanced));
        Assert.Equal(false, device.UsttBalancedWorks);
        Assert.Equal(ThermalMode.Balanced, simulated.CurrentMode);
        Assert.Equal(1, channel.InterceptedCalls, "the probe was intercepted (rejected)");
        Assert.Equal(1, simulated.Calls.Count, "only the fallback write reached the device");
    }

    [Fact]
    public void DegradesAfterFailuresAndStopsCalling()
    {
        (AwccDevice device, SimulatedAwccChannel channel, ManualClock clock) = Create(
            new SimulatedChannelOptions { TransportFailure = true });

        device.ReadTemperature(1);
        Assert.Equal(ChannelHealth.Unknown, device.Health);
        device.ReadTemperature(1);
        Assert.Equal(ChannelHealth.Degraded, device.Health);

        for (int i = 0; i < 8; i++)
        {
            device.ReadTemperature(1);
        }

        Assert.Equal(ChannelHealth.Unavailable, device.Health);
        int before = channel.Invocations;

        // 不可用后:读与写都不再调用硬件(避免 COM 反复超时拖死采样线程)。
        device.ReadTemperature(1);
        Assert.False(device.SetMode(ThermalMode.Balanced));
        Assert.Equal(before, channel.Invocations);

        // 到了恢复探测间隔,才允许一次只读探测。
        clock.AdvanceSeconds(31);
        device.ReadTemperature(1);
        Assert.Equal(before + 1, channel.Invocations);
    }

    [Fact]
    public void RecoversAfterTransportHeals()
    {
        var channel = new SimulatedAwccChannel();
        var switcher = new SwitchableChannel(channel);
        var clock = new ManualClock();
        var device = new AwccDevice(switcher, clock);

        for (int i = 0; i < 10; i++)
        {
            device.ReadTemperature(1);
        }

        Assert.Equal(ChannelHealth.Ok, device.Health);

        switcher.FailTransport = true;
        for (int i = 0; i < 10; i++)
        {
            device.ReadTemperature(1);
        }

        Assert.Equal(ChannelHealth.Unavailable, device.Health);

        switcher.FailTransport = false;
        clock.AdvanceSeconds(31);
        Assert.True(device.TryRecover());
        Assert.Equal(ChannelHealth.Ok, device.Health);
        Assert.NotNull(device.ReadTemperature(1));
    }

    [Fact]
    public void FanSpeedWriteIsClampedAndTracked()
    {
        (AwccDevice device, SimulatedAwccChannel channel, _) = Create();
        Assert.True(device.SetFanSpeed(51, 999));
        Assert.Equal(255, channel.FanSpeedPercent[51]);
        Assert.True(device.SetFanSpeed(51, -3));
        Assert.Equal(0, channel.FanSpeedPercent[51]);
    }

    [Fact]
    public void ImplausibleTemperatureBecomesNullButZeroStaysValid()
    {
        var channel = new SimulatedAwccChannel();
        // 传感器 6 返回 0xFFFFFFFE(-2)→ 不是有效温度;传感器 1 的 0℃ 仍然有效。
        var delegating = new DelegatingChannel(channel, (method, arg) =>
            method == AwccMethod.ThermalInformation && (arg & 0xFF) == 4 && ((arg >> 8) & 0xFF) == 6
                ? 0xFFFFFFFEu
                : null);
        var device = new AwccDevice(delegating, new ManualClock());

        Assert.Null(device.ReadTemperature(6));

        channel.TemperatureProvider = _ => 0;
        Assert.Equal(0, device.ReadTemperature(1) ?? -1);
    }

    [Fact]
    public void NegativeFanPercentIsNull()
    {
        var channel = new SimulatedAwccChannel();
        var delegating = new DelegatingChannel(channel, (method, arg) =>
            method == AwccMethod.ThermalInformation && (arg & 0xFF) == 6 ? 0xFFFFFFFEu : null);
        var device = new AwccDevice(delegating, new ManualClock());

        Assert.Null(device.ReadFanRpmPercent(50));
    }

    [Fact]
    public void StatsAreCounted()
    {
        (AwccDevice device, _, _) = Create();
        device.ReadTemperature(1);
        device.SetMode(ThermalMode.Balanced);
        AwccDeviceStats stats = device.SnapshotStats();
        Assert.Equal(1L, stats.Reads);
        Assert.Equal(1L, stats.Writes);
        Assert.Equal(0L, stats.Failures);
    }
}

internal sealed class SwitchableChannel(IAwccChannel inner) : IAwccChannel
{
    public bool FailTransport { get; set; }

    public bool IsOpen => inner.IsOpen;

    public bool TryInvoke(AwccMethod method, uint arg, out uint raw)
    {
        if (FailTransport)
        {
            raw = AwccResult.Invalid;
            return false;
        }

        return inner.TryInvoke(method, arg, out raw);
    }

    public void Dispose() => inner.Dispose();
}
