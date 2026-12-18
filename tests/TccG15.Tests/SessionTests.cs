using System.Threading;
using System.Threading.Tasks;
using TccG15.Core.Curve;
using TccG15.Core.Devices;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Session;
using TccG15.Core.Time;
using TccG15.Hardware;

namespace TccG15.Tests;

internal sealed class FakeModeController(ThermalMode initial = ThermalMode.Balanced) : IModeController
{
    public ThermalMode CurrentMode { get; private set; } = initial;

    public int Applied { get; private set; }

    public bool AcceptWrites { get; set; } = true;

    public FailSafeStateMachine? FailSafe { get; set; }

    public bool TryApplyMode(ThermalMode mode, bool userInitiated = true)
    {
        Applied++;
        if (!AcceptWrites)
        {
            return false;
        }

        CurrentMode = mode;
        if (userInitiated)
        {
            // 模拟 HostRuntime.TryApplyMode:用户主动切换会取消恢复承诺;
            // 失效保护内部写 G 模式必须传 userInitiated:false,不能取消。
            FailSafe?.NotifyUserModeChanged(mode);
        }
        return true;
    }
}

/// <summary>可编程的「驱动侧 GPU 温度」,用于验证优先级与回退。</summary>
internal sealed class FakeGpuTemperature(int? value, string? name = null) : IGpuTemperatureSource
{
    public int? Value { get; set; } = value;

    public string? Name { get; } = name;

    public int? ReadTemperature() => Value;
}

public sealed class SessionTests
{
    private static (ThermalSession Session, SimulatedAwccChannel Channel, FakeModeController Mode, ManualClock Clock, FailSafeStateMachine Failsafe) Create(
        SimulatedChannelOptions? channelOptions = null,
        ThermalSessionOptions? sessionOptions = null,
        ThermalMode initialMode = ThermalMode.Balanced,
        IGpuTemperatureSource? gpuTemperature = null)
    {
        var channel = new SimulatedAwccChannel(channelOptions);
        var clock = new ManualClock();
        var device = new AwccDevice(channel, clock);
        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(device);
        var failsafe = new FailSafeStateMachine(clock);
        var mode = new FakeModeController(initialMode) { FailSafe = failsafe };
        var session = new ThermalSession(device, clock, mode, fans, failsafe, sessionOptions, gpuTemperature);
        return (session, channel, mode, clock, failsafe);
    }

    [Fact]
    public void GpuTemperaturePrefersDriverSource()
    {
        // 真机:该机型/RTX 30 系 Laptop 的 AWCC 传感器 6 恒为 0,驱动侧(nvml)给出真实温度。
        (ThermalSession session, _, _, _, _) = Create(gpuTemperature: new FakeGpuTemperature(52, "RTX 30 系 Laptop"));
        ThermalSnapshot snapshot = session.Tick();

        Assert.Equal(52, snapshot.GpuC ?? -1);
        Assert.Equal(55, snapshot.CpuC ?? -1);
    }

    [Fact]
    public void GpuTemperatureFallsBackToAwccWhenNoDriverSource()
    {
        (ThermalSession session, _, _, _, _) = Create(gpuTemperature: null);
        ThermalSnapshot snapshot = session.Tick();

        Assert.Equal(48, snapshot.GpuC ?? -1);
    }

    [Fact]
    public void GpuDriverGlitchBridgesWithLastValueAndRejectsZeroFallback()
    {
        var driver = new FakeGpuTemperature(50);
        (ThermalSession session, SimulatedAwccChannel channel, _, _, _) = Create(gpuTemperature: driver);
        Assert.Equal(50, session.Tick().GpuC ?? -1);

        // 前两拍读不到:沿用上一次有效值,不跳 0、也不立刻切 AWCC。
        driver.Value = null;
        Assert.Equal(50, session.Tick().GpuC ?? -1);
        Assert.Equal(50, session.Tick().GpuC ?? -1);

        // 第三拍仍失败才回退 AWCC;真机传感器 6 恒 0,必须视为无数据。
        channel.TemperatureProvider = sensorId => sensorId == 6 ? 0 : 55;
        ThermalSnapshot snapshot = session.Tick();
        Assert.Null(snapshot.GpuC);
    }

    [Fact]
    public void ConcurrentCurveUpdatesDoNotBreakSampling()
    {
        (ThermalSession session, _, _, ManualClock clock, _) = Create(initialMode: ThermalMode.Custom);
        using var cts = new CancellationTokenSource();
        Task writer = Task.Run(() =>
        {
            int i = 0;
            while (!cts.IsCancellationRequested)
            {
                var points = new[]
                {
                    new CurvePoint(30, i % 255),
                    new CurvePoint(100, (i * 7) % 255),
                };
                session.SetCurve(50, new FanCurve("cpu", points));
                session.SetCurve(51, new FanCurve("gpu", points));
                i++;
            }
        });

        for (int i = 0; i < 1500; i++)
        {
            session.Tick();
            clock.AdvanceSeconds(1);
        }

        cts.Cancel();
        writer.Wait();

        Assert.Equal(0, session.ConsecutiveErrors);
        Assert.True(session.Latest.Sequence >= 1500);
    }

    [Fact]
    public void FailSafeWriteFailureDoesNotStayTripped()
    {
        (ThermalSession session, SimulatedAwccChannel channel, FakeModeController mode, ManualClock clock, _) = Create();
        channel.TemperatureProvider = _ => 100;
        mode.AcceptWrites = false;

        for (int i = 0; i < 12; i++)
        {
            clock.AdvanceSeconds(1);
            session.Tick();
        }

        Assert.True(session.Latest.FailSafeState != FailSafeState.Tripped);
        Assert.True(mode.Applied > 0);
        Assert.Equal(ThermalMode.Balanced, session.Latest.Mode);
    }

    [Fact]
    public void TickPublishesTemperatureAndRpm()
    {
        (ThermalSession session, _, _, _, _) = Create();
        ThermalSnapshot snapshot = session.Tick();

        Assert.Equal(55, snapshot.CpuC ?? -1);
        Assert.Equal(48, snapshot.GpuC ?? -1);
        Assert.NotNull(snapshot.CpuRpm);
        Assert.NotNull(snapshot.GpuRpm);
        Assert.Equal(ThermalMode.Balanced, snapshot.Mode);
        Assert.Equal(ChannelHealth.Ok, snapshot.Health);
        Assert.Equal(FanRole.Cpu, session.CpuFan?.Role);
        Assert.Equal(FanRole.Gpu, session.GpuFan?.Role);
    }

    [Fact]
    public void TickPublishesFanRpmPercent()
    {
        (ThermalSession session, SimulatedAwccChannel channel, _, _, _) = Create(initialMode: ThermalMode.Custom);
        session.SetCustomSpeeds(120, 90);
        session.Tick();
        // 转速百分比是「硬件当前值」:本 tick 先读后写,所以第 2 个 tick 才能看到上一 tick 写下的值。
        ThermalSnapshot snapshot = session.Tick();

        Assert.Equal(120, snapshot.CpuFanPercent ?? -1);
        Assert.Equal(90, snapshot.GpuFanPercent ?? -1);
        Assert.Equal(120, channel.FanSpeedPercent[50]);
    }

    [Fact]
    public void TickAddsHistorySample()    {
        (ThermalSession session, _, _, _, _) = Create();
        session.Tick();
        session.Tick();
        Assert.NotNull(session.History);
        Assert.Equal(2, session.History!.Count);
    }

    [Fact]
    public void FailSafeTripsIntoGModeThroughController()
    {
        (ThermalSession session, SimulatedAwccChannel channel, FakeModeController mode, ManualClock clock, _) = Create();
        channel.TemperatureProvider = _ => 92;

        session.Tick();
        clock.AdvanceSeconds(9);
        ThermalSnapshot snapshot = session.Tick();

        Assert.Equal(ThermalMode.GMode, snapshot.Mode);
        Assert.Equal(ThermalMode.GMode, mode.CurrentMode);
        Assert.Equal(FailSafeState.Tripped, snapshot.FailSafeState);
        Assert.Equal(1, mode.Applied);
    }

    [Fact]
    public void FailSafeRestoresPreviousMode()
    {
        (ThermalSession session, SimulatedAwccChannel channel, FakeModeController mode, ManualClock clock, _) = Create(
            initialMode: ThermalMode.Custom);

        channel.TemperatureProvider = _ => 92;
        session.Tick();
        clock.AdvanceSeconds(9);
        session.Tick();
        Assert.Equal(ThermalMode.GMode, mode.CurrentMode);

        channel.TemperatureProvider = _ => 50;
        session.Tick();
        clock.AdvanceSeconds(61);
        ThermalSnapshot snapshot = session.Tick();

        Assert.Equal(ThermalMode.Custom, snapshot.Mode);
        Assert.Equal(ThermalMode.Custom, mode.CurrentMode);
    }

    [Fact]
    public void CustomModeWritesFanSpeeds()
    {
        (ThermalSession session, SimulatedAwccChannel channel, _, _, _) = Create(initialMode: ThermalMode.Custom);
        session.SetCustomSpeeds(120, 90);
        session.Tick();

        Assert.Equal(120, channel.FanSpeedPercent[50]);
        Assert.Equal(90, channel.FanSpeedPercent[51]);
    }

    [Fact]
    public void NonCustomModeNeverWritesFans()
    {
        (ThermalSession session, SimulatedAwccChannel channel, _, _, _) = Create(initialMode: ThermalMode.Balanced);
        session.SetCustomSpeeds(200, 200);
        session.Tick();
        Assert.Equal(0, channel.FanSpeedPercent.Count);
    }

    [Fact]
    public void FanWritesAreThrottledAndCoalesced()
    {
        (ThermalSession session, SimulatedAwccChannel channel, _, ManualClock clock, _) = Create(initialMode: ThermalMode.Custom);
        session.SetCustomSpeeds(100, 100);
        session.Tick();
        Assert.Equal(2, channel.FanSpeedPercent.Count, "both fans receive their first write");

        int writesAfterFirst = session.FanWriter.AppliedCount;

        // 值不变 → 合并(不产生新的硬件写)
        clock.Advance(TimeSpan.FromMilliseconds(50));
        session.Tick();
        Assert.Equal(writesAfterFirst, session.FanWriter.AppliedCount);

        // 值变化,但距上次真实写入仅 100ms(< 200ms 限流窗口)→ 跳过
        session.SetCustomSpeeds(200, 200);
        clock.Advance(TimeSpan.FromMilliseconds(50));
        session.Tick();
        Assert.Equal(writesAfterFirst, session.FanWriter.AppliedCount);

        // 再等 200ms,超过限流窗口 → 写入
        clock.Advance(TimeSpan.FromMilliseconds(200));
        session.Tick();
        Assert.Equal(writesAfterFirst + 2, session.FanWriter.AppliedCount);
        Assert.Equal(200, channel.FanSpeedPercent[50]);
    }

    [Fact]
    public void CurveDrivesFanSpeedInCustomMode()
    {
        (ThermalSession session, SimulatedAwccChannel channel, _, _, _) = Create(initialMode: ThermalMode.Custom);
        session.SetCurve(50, new FanCurve("flat", new[]
        {
            new CurvePoint(40, 60),
            new CurvePoint(90, 60),
        }));

        channel.TemperatureProvider = _ => 70;
        session.Tick();
        Assert.Equal(60, channel.FanSpeedPercent[50]);
    }

    [Fact]
    public void TransportFailureDoesNotThrowAndKeepsSnapshotConsistent()
    {
        (ThermalSession session, _, _, _, _) = Create(new SimulatedChannelOptions { TransportFailure = true });
        ThermalSnapshot first = session.Tick();
        Assert.Null(first.CpuC);
        Assert.Null(first.GpuC);

        for (int i = 0; i < 20; i++)
        {
            session.Tick();
        }

        ThermalSnapshot last = session.Latest;
        Assert.Equal(ChannelHealth.Unavailable, last.Health);
        Assert.False(last.IsDeviceUsable);
        Assert.Equal(0, session.ConsecutiveErrors, "device layer swallows transport failures; no exception should escape");
    }

    [Fact]
    public void UnavailableChannelDoesNotTripFailSafe()
    {
        // 真机实测发现:非管理员启动时通道彻底不可用,旧逻辑会把「读不到」当「传感器连续失败」,
        // 8 秒后误判高温并反复尝试切 G 模式。通道不可用时应保持 Idle、不做任何模式写入。
        (ThermalSession session, _, FakeModeController mode, _, FailSafeStateMachine failsafe) = Create(
            new SimulatedChannelOptions { TransportFailure = true });

        for (int i = 0; i < 25; i++)
        {
            session.Tick();
        }

        Assert.Equal(FailSafeState.Idle, session.Latest.FailSafeState);
        Assert.Equal(FailSafeState.Idle, failsafe.State);
        Assert.Equal(0, mode.Applied);
        Assert.Equal(ChannelHealth.Unavailable, session.Latest.Health);
    }

    [Fact]
    public void MissingFansProduceNullRpmWithoutThrowing()
    {
        var channel = new SimulatedAwccChannel();
        channel.ClearFans();
        var device = new AwccDevice(channel, new ManualClock());
        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(device);
        var clock = new ManualClock();
        var session = new ThermalSession(device, clock, new FakeModeController(), fans, new FailSafeStateMachine(clock));

        ThermalSnapshot snapshot = session.Tick();
        Assert.Null(snapshot.CpuFanSpeed);
        Assert.Null(snapshot.CpuRpm);
        Assert.Equal(0, session.ConsecutiveErrors);
    }

    [Fact]
    public void TickDoesNotAllocateAfterWarmup()
    {
        (ThermalSession session, _, _, ManualClock clock, _) = Create(
            new SimulatedChannelOptions { RecordCalls = false },
            initialMode: ThermalMode.Custom);
        session.SetCustomSpeeds(100, 100);
        for (int i = 0; i < 10; i++)
        {
            clock.AdvanceSeconds(1);
            session.Tick();
        }

        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 1000; i++)
        {
            clock.AdvanceSeconds(1);
            session.Tick();
        }

        long delta = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.True(delta == 0, $"1 Hz tick must not allocate, allocated {delta} bytes for 1000 ticks");
    }
}
