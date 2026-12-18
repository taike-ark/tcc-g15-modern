using System.Threading;
using System.Threading.Tasks;
using TccG15.Core.Protocol;
using TccG15.Core.Safety;
using TccG15.Core.Time;

namespace TccG15.Tests;

public sealed class FailSafeTests
{
    private static (FailSafeStateMachine Machine, ManualClock Clock) Create(FailSafeOptions? options = null)
    {
        var clock = new ManualClock();
        return (new FailSafeStateMachine(clock, options), clock);
    }

    [Fact]
    public void TripsOnlyAfterTriggerDelay()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        const ThermalMode mode = ThermalMode.Balanced;

        FailSafeDecision first = machine.Tick(SensorSample.Both(60, 90), mode);
        Assert.False(first.ShouldTrip);

        clock.AdvanceSeconds(8);
        FailSafeDecision atBoundary = machine.Tick(SensorSample.Both(60, 90), mode);
        Assert.False(atBoundary.ShouldTrip, "delay is strictly greater than 8s");

        clock.Advance(TimeSpan.FromMilliseconds(150));
        FailSafeDecision afterDelay = machine.Tick(SensorSample.Both(60, 90), mode);
        Assert.True(afterDelay.ShouldTrip);
        Assert.Equal(FailSafeState.Tripped, afterDelay.State);
        Assert.Equal(FailSafeReason.Temperature, afterDelay.Reason);
        Assert.Equal(mode, afterDelay.ModeToRestore);
    }

    [Fact]
    public void DroppingBelowThresholdResetsTimer()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Balanced);
        clock.AdvanceSeconds(6);
        machine.Tick(SensorSample.Both(60, 70), ThermalMode.Balanced);
        clock.AdvanceSeconds(6);

        FailSafeDecision decision = machine.Tick(SensorSample.Both(60, 90), ThermalMode.Balanced);
        Assert.False(decision.ShouldTrip, "high period restarted after a normal reading");
    }

    [Fact]
    public void CpuThresholdAlsoTrips()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(96, 50), ThermalMode.Custom);
        clock.AdvanceSeconds(9);
        FailSafeDecision decision = machine.Tick(SensorSample.Both(96, 50), ThermalMode.Custom);
        Assert.True(decision.ShouldTrip);
        Assert.Equal(ThermalMode.Custom, decision.ModeToRestore);
    }

    [Fact]
    public void WarningStateNearThreshold()
    {
        (FailSafeStateMachine machine, _) = Create();
        FailSafeDecision decision = machine.Tick(SensorSample.Both(60, 82), ThermalMode.Balanced);
        Assert.Equal(FailSafeState.Warning, decision.State);
        Assert.False(decision.ShouldTrip);
    }

    [Fact]
    public void RestoresPreviousModeAfterResetDelay()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Custom);
        clock.AdvanceSeconds(9);
        FailSafeDecision trip = machine.Tick(SensorSample.Both(60, 90), ThermalMode.Custom);
        Assert.True(trip.ShouldTrip);

        machine.Tick(SensorSample.Both(60, 70), ThermalMode.GMode);
        clock.AdvanceSeconds(30);
        FailSafeDecision midRecovery = machine.Tick(SensorSample.Both(60, 70), ThermalMode.GMode);
        Assert.False(midRecovery.ShouldRestore, "reset requires 60s below threshold");

        clock.AdvanceSeconds(31);
        FailSafeDecision reset = machine.Tick(SensorSample.Both(60, 70), ThermalMode.GMode);
        Assert.True(reset.ShouldRestore);
        Assert.Equal(ThermalMode.Custom, reset.ModeToRestore);
        Assert.Equal(FailSafeState.Idle, reset.State);
    }

    [Fact]
    public void TripWhileAlreadyInGModeHasNothingToRestore()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.GMode);
        clock.AdvanceSeconds(9);
        FailSafeDecision trip = machine.Tick(SensorSample.Both(60, 90), ThermalMode.GMode);
        Assert.True(trip.ShouldTrip);
        Assert.Null(trip.ModeToRestore);

        machine.Tick(SensorSample.Both(60, 70), ThermalMode.GMode);
        clock.AdvanceSeconds(61);
        FailSafeDecision reset = machine.Tick(SensorSample.Both(60, 70), ThermalMode.GMode);
        Assert.True(reset.ShouldRestore);
        Assert.Null(reset.ModeToRestore);
    }

    [Fact]
    public void SensorFailureNeedsConsecutiveFailures()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        const ThermalMode mode = ThermalMode.Balanced;

        FailSafeDecision a = machine.Tick(new SensorSample(null, null), mode);
        FailSafeDecision b = machine.Tick(new SensorSample(null, null), mode);
        Assert.False(a.ShouldTrip);
        Assert.False(b.ShouldTrip);

        // 第三次失败才开始计「高温」
        FailSafeDecision c = machine.Tick(new SensorSample(null, null), mode);
        Assert.False(c.ShouldTrip);

        clock.AdvanceSeconds(9);
        FailSafeDecision d = machine.Tick(new SensorSample(null, null), mode);
        Assert.True(d.ShouldTrip);
        Assert.Equal(FailSafeReason.SensorFailure, d.Reason);
    }

    [Fact]
    public void SingleMissingReadingDoesNotTrip()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        const ThermalMode mode = ThermalMode.Balanced;

        for (int i = 0; i < 20; i++)
        {
            machine.Tick(i % 3 == 0 ? new SensorSample(null, 40) : SensorSample.Both(50, 40), mode);
            clock.AdvanceSeconds(1);
        }

        FailSafeDecision decision = machine.Tick(SensorSample.Both(50, 40), mode);
        Assert.False(decision.ShouldTrip, "isolated sensor glitches must not trip fail-safe");
    }

    [Fact]
    public void ConcurrentConfigureAndTickDoesNotThrow()
    {
        var clock = new ManualClock();
        var machine = new FailSafeStateMachine(clock);
        bool stop = false;
        Task writer = Task.Run(() =>
        {
            int i = 0;
            while (!Volatile.Read(ref stop))
            {
                machine.Configure(new FailSafeOptions
                {
                    CpuThresholdC = 90,
                    TriggerDelay = TimeSpan.FromSeconds(2),
                });
                machine.SetEnabled(i % 3 != 0);
                machine.NotifyUserModeChanged(ThermalMode.Balanced);
                i++;
            }
        });

        for (int i = 0; i < 3000; i++)
        {
            machine.Tick(new SensorSample(95, 60), ThermalMode.Balanced);
            clock.AdvanceSeconds(1);
        }

        Volatile.Write(ref stop, true);
        writer.Wait();

        Assert.True(Enum.IsDefined(machine.State));
    }

    [Fact]
    public void DisabledMachineNeverTrips()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create(new FailSafeOptions { Enabled = false });
        machine.Tick(SensorSample.Both(100, 95), ThermalMode.Balanced);
        clock.AdvanceSeconds(30);
        FailSafeDecision decision = machine.Tick(SensorSample.Both(100, 95), ThermalMode.Balanced);
        Assert.False(decision.ShouldTrip);
        Assert.Equal(FailSafeState.Warning, decision.State);
    }

    [Fact]
    public void ManualModeChangeCancelsRestoreTarget()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Custom);
        clock.AdvanceSeconds(9);
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Custom);

        machine.NotifyUserModeChanged(ThermalMode.Balanced);
        machine.Tick(SensorSample.Both(60, 60), ThermalMode.Balanced);
        clock.AdvanceSeconds(61);

        FailSafeDecision reset = machine.Tick(SensorSample.Both(60, 60), ThermalMode.Balanced);
        Assert.True(reset.ShouldRestore);
        Assert.Null(reset.ModeToRestore);
    }

    [Fact]
    public void SetEnabledFalsePreservesPendingRestore()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Balanced);
        clock.AdvanceSeconds(9);
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Balanced);
        Assert.Equal(FailSafeState.Tripped, machine.State);

        machine.SetEnabled(false);
        Assert.Equal(FailSafeState.Tripped, machine.State);
        Assert.Equal(ThermalMode.Balanced, machine.ModeWhenTripped);

        // 关闭保护不能静默丢掉「恢复原模式」的承诺;温度回落并经过复位延迟后仍应恢复。
        machine.Tick(SensorSample.Both(60, 60), ThermalMode.GMode);
        clock.AdvanceSeconds(61);
        FailSafeDecision reset = machine.Tick(SensorSample.Both(60, 60), ThermalMode.GMode);
        Assert.True(reset.ShouldRestore);
        Assert.Equal(ThermalMode.Balanced, reset.ModeToRestore);
        Assert.Equal(FailSafeState.Idle, reset.State);
    }

    [Fact]
    public void ConfigureWhileTrippedPreservesPendingRestore()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Custom);
        clock.AdvanceSeconds(9);
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Custom);
        Assert.Equal(FailSafeState.Tripped, machine.State);

        machine.Configure(new FailSafeOptions { Enabled = false });
        Assert.Equal(FailSafeState.Tripped, machine.State);
        Assert.Equal(ThermalMode.Custom, machine.ModeWhenTripped);

        machine.Tick(SensorSample.Both(60, 60), ThermalMode.GMode);
        clock.AdvanceSeconds(61);
        FailSafeDecision reset = machine.Tick(SensorSample.Both(60, 60), ThermalMode.GMode);
        Assert.True(reset.ShouldRestore);
        Assert.Equal(ThermalMode.Custom, reset.ModeToRestore);
    }

    [Fact]
    public void TimeUntilTripIsReportedForUi()
    {
        (FailSafeStateMachine machine, ManualClock clock) = Create();
        machine.Tick(SensorSample.Both(60, 90), ThermalMode.Balanced);
        clock.AdvanceSeconds(3);

        TimeSpan? remaining = machine.TimeUntilTrip;
        Assert.NotNull(remaining);
        Assert.Equal(5, (int)Math.Round(remaining!.Value.TotalSeconds));
    }
}
