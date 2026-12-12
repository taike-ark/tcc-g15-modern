using System.Diagnostics;
using TccG15.App.Hotkeys;
using TccG15.App.Lifecycle;
using TccG15.App.Sampling;
using TccG15.Core.Devices;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Session;
using TccG15.Core.Time;
using TccG15.Hardware;

namespace TccG15.Tests;

internal sealed class FakeHotkeyBackend : IHotkeyBackend
{
    public bool Accept { get; set; } = true;

    public List<(int Id, int Vk, HotkeyModifiers Modifiers)> Registered { get; } = new();

    public List<int> Unregistered { get; } = new();

    public Action? LastCallback { get; private set; }

    public bool TryRegister(int id, int virtualKey, HotkeyModifiers modifiers, Action onPressed, out string? error)
    {
        if (!Accept)
        {
            error = "该组合已被其它程序占用";
            return false;
        }

        Registered.Add((id, virtualKey, modifiers));
        LastCallback = onPressed;
        error = null;
        return true;
    }

    public void Unregister(int id) => Unregistered.Add(id);
}

public sealed class HostRuntimeTests
{
    [Fact]
    public void WatchdogDetectsStallAgainstManualClock()
    {
        var clock = new ManualClock();
        var watchdog = new Watchdog(clock, TimeSpan.FromSeconds(1));

        Assert.True(watchdog.IsStalled, "no heartbeat yet");
        watchdog.Beat();
        Assert.False(watchdog.IsStalled);

        clock.AdvanceSeconds(2);
        Assert.False(watchdog.IsStalled, "threshold is 3 periods");

        clock.AdvanceSeconds(1.5);
        Assert.True(watchdog.IsStalled);
    }

    [Fact]
    public void SamplingLoopTicksAndStopsCleanly()
    {
        ThermalSession session = CreateSession();
        using var loop = new SamplingLoop(session, TimeSpan.FromMilliseconds(10));
        loop.Start();
        Assert.True(WaitUntil(() => loop.Stats.Ticks >= 3, 3000), "loop should tick at least 3 times");
        loop.Stop();

        long ticksAfterStop = loop.Stats.Ticks;
        Assert.False(loop.IsRunning);
        Thread.Sleep(60);
        Assert.Equal(ticksAfterStop, loop.Stats.Ticks, "no ticks after stop");
        Assert.True(loop.Stats.LastTickAt.HasValue);
    }

    [Fact]
    public void SamplingLoopSurvivesThrowingCallback()
    {
        ThermalSession session = CreateSession();
        int remainingFailures = 3;
        int errorCallbacks = 0;

        using var loop = new SamplingLoop(
            session,
            TimeSpan.FromMilliseconds(10),
            onSnapshot: _ =>
            {
                if (remainingFailures-- > 0)
                {
                    throw new InvalidOperationException("boom");
                }
            },
            onError: _ => errorCallbacks++);

        loop.Start();
        Assert.True(WaitUntil(() => loop.Stats.Ticks >= 6, 3000), "loop must keep ticking after callback exceptions");
        loop.Stop();

        Assert.True(loop.Stats.Errors >= 3);
        Assert.True(errorCallbacks >= 3);
        Assert.True(loop.Stats.Ticks >= 6);
    }

    [Fact]
    public void SamplingLoopStartIsIdempotentAndStopWithoutStartIsSafe()
    {
        ThermalSession session = CreateSession();
        using var loop = new SamplingLoop(session, TimeSpan.FromMilliseconds(10));
        loop.Stop();
        // 单次使用:停止后不允许再启动,避免出现「事件已置位 → 启动即退出」的假死。
        Assert.Throws<InvalidOperationException>(() => loop.Start());
    }

    [Fact]
    public void SessionMarkerDetectsDirtyExit()
    {
        string dir = Path.Combine(AppContext.BaseDirectory, "test-tmp", Guid.NewGuid().ToString("N"));
        try
        {
            var marker = new SessionMarker(Path.Combine(dir, "session.marker"));
            Assert.False(marker.TryReadDirty(out _));

            marker.Begin(ThermalMode.GMode);
            Assert.True(marker.TryReadDirty(out ThermalMode mode));
            Assert.Equal(ThermalMode.GMode, mode);

            marker.Clear();
            Assert.False(marker.TryReadDirty(out _));
        }
        finally
        {
            try
            {
                Directory.Delete(dir, recursive: true);
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
            }
        }
    }

    [Fact]
    public void SessionMarkerTreatsGarbageAsDirtyWithSafeDefault()
    {
        string dir = Path.Combine(AppContext.BaseDirectory, "test-tmp", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string path = Path.Combine(dir, "session.marker");
            File.WriteAllText(path, "not a marker");
            var marker = new SessionMarker(path);

            Assert.True(marker.TryReadDirty(out ThermalMode mode));
            Assert.Equal(ThermalMode.Balanced, mode);
        }
        finally
        {
            try
            {
                Directory.Delete(dir, recursive: true);
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
            }
        }
    }

    [Fact]
    public void HotkeyServiceRegistersAndUnregisters()
    {
        var backend = new FakeHotkeyBackend();
        using (var service = new HotkeyService(backend, HotkeyService.DefaultHotkeyVirtualKey, () => { }))
        {
            Assert.True(service.TryRegister(out string? error));
            Assert.Null(error);
            Assert.True(service.IsRegistered);
            Assert.Equal(1, backend.Registered.Count);
            Assert.Equal(0x80, backend.Registered[0].Vk);

            Assert.True(service.TryRegister(out _), "second register call is a no-op");
            Assert.Equal(1, backend.Registered.Count);
        }

        Assert.Equal(1, backend.Unregistered.Count);
    }

    [Fact]
    public void HotkeyServiceCanReRegisterAfterUnregister()
    {
        var backend = new FakeHotkeyBackend();
        using var service = new HotkeyService(backend, 0x80, () => { }, HotkeyModifiers.None, 1);

        Assert.True(service.TryRegister(out _), "first register should succeed");
        service.Unregister();
        Assert.True(service.TryRegister(out _), "re-register after unregister should succeed");
        Assert.Equal(2, backend.Registered.Count);
    }

    [Fact]
    public void HotkeyServiceSurfacesBackendError()
    {
        var backend = new FakeHotkeyBackend { Accept = false };
        using var service = new HotkeyService(backend, 0x80, () => { });
        Assert.False(service.TryRegister(out string? error));
        Assert.Contains("占用", error!);
        Assert.False(service.IsRegistered);
    }

    [Fact]
    public void HotkeyServiceRejectsInvalidKey()
    {
        var backend = new FakeHotkeyBackend();
        using var service = new HotkeyService(backend, 0x00, () => { });
        Assert.False(service.TryRegister(out string? error));
        Assert.Contains("非法", error!);
        Assert.Equal(0, backend.Registered.Count);
    }

    [Fact]
    public void HotkeyServicePassesModifiersThrough()
    {
        var backend = new FakeHotkeyBackend();
        using var service = new HotkeyService(
            backend,
            0x70,
            () => { },
            HotkeyModifiers.Control | HotkeyModifiers.Alt);

        Assert.True(service.TryRegister(out string? error));
        Assert.Null(error);
        Assert.Equal(HotkeyModifiers.Control | HotkeyModifiers.Alt, backend.Registered[0].Modifiers);
        Assert.Equal(0x70, backend.Registered[0].Vk);
    }

    private static ThermalSession CreateSession()
    {
        var channel = new SimulatedAwccChannel();
        var clock = new ManualClock();
        var device = new AwccDevice(channel, clock);
        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(device);
        var mode = new FakeModeController();
        return new ThermalSession(device, clock, mode, fans, new FailSafeStateMachine(clock));
    }

    private static bool WaitUntil(Func<bool> condition, int timeoutMs)
    {
        var stopwatch = Stopwatch.StartNew();
        while (stopwatch.ElapsedMilliseconds < timeoutMs)
        {
            if (condition())
            {
                return true;
            }

            Thread.Sleep(10);
        }

        return condition();
    }
}
