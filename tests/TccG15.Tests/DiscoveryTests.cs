using TccG15.Core.Devices;
using TccG15.Core.Time;
using TccG15.Hardware;

namespace TccG15.Tests;

public sealed class DiscoveryTests
{
    private static AwccDevice CreateDevice(SimulatedAwccChannel channel) => new(channel, new ManualClock());

    [Fact]
    public void StandardTopologyMapsFansToRoles()
    {
        var channel = new SimulatedAwccChannel();
        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(CreateDevice(channel));

        // 真机拓扑:fan50 ↔ 传感器 1(CPU)、fan51 ↔ 传感器 6(GPU)。
        Assert.Equal(2, fans.Count);
        Assert.Equal(50, fans[0].FanId);
        Assert.Equal(FanRole.Cpu, fans[0].Role);
        Assert.Equal(FanRoleSource.Sensor, fans[0].RoleSource);

        Assert.Equal(51, fans[1].FanId);
        Assert.Equal(FanRole.Gpu, fans[1].Role);
    }

    [Fact]
    public void SensorEvidenceDecidesRoleWhenNoHintExists()
    {
        var channel = new SimulatedAwccChannel();
        channel.ClearFans();
        // 70/80 不在提示表里,只能靠关联传感器判定。
        channel.SetFan(70, 1);
        channel.SetFan(80, 6);

        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(CreateDevice(channel));
        Assert.Equal(2, fans.Count);
        Assert.Equal(FanRole.Cpu, fans[0].Role);
        Assert.Equal(FanRoleSource.Sensor, fans[0].RoleSource);
        Assert.Equal(FanRole.Gpu, fans[1].Role);
        Assert.Equal(FanRoleSource.Sensor, fans[1].RoleSource);
    }

    [Fact]
    public void HintTableIsUsedWhenSensorsSayNothing()
    {
        var descriptor = new FanDescriptor(0, 50, Array.Empty<int>(), FanRole.Unknown, FanRoleSource.None);
        IReadOnlyList<FanDescriptor> resolved = FanRoleResolver.Resolve(new[] { descriptor });
        Assert.Equal(FanRole.Cpu, resolved[0].Role);
        Assert.Equal(FanRoleSource.Hint, resolved[0].RoleSource);
    }

    [Fact]
    public void ConflictBetweenSensorAndHintBecomesUnknown()
    {
        var channel = new SimulatedAwccChannel();
        channel.ClearFans();
        // 提示表说 51 = GPU,但它的关联传感器是 CPU 传感器 1。
        channel.SetFan(51, 1);

        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(CreateDevice(channel));
        Assert.Equal(1, fans.Count);
        Assert.Equal(FanRole.Unknown, fans[0].Role);
        Assert.Equal(FanRoleSource.Conflict, fans[0].RoleSource);
        Assert.Contains("Fan 1", fans[0].DisplayName);
    }

    [Fact]
    public void TopologyCacheRestoresRolesAndValidates()
    {
        var channel = new SimulatedAwccChannel();
        AwccDevice device = CreateDevice(channel);
        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(device);
        IReadOnlyList<FanTopologyEntry> entries = FanTopologyCache.Capture(fans);

        Assert.True(FanTopologyCache.Matches(device, entries));
        IReadOnlyList<FanDescriptor> restored = FanTopologyCache.Restore(entries);
        Assert.Equal(FanRole.Cpu, restored[0].Role);
        Assert.Equal(FanRole.Gpu, restored[1].Role);

        var stale = new[]
        {
            new FanTopologyEntry(50, new[] { 6 }),
            new FanTopologyEntry(51, new[] { 1 }),
        };
        Assert.False(FanTopologyCache.Matches(device, stale));
    }

    [Fact]
    public void UnknownFanIdUsesSensorOnly()
    {
        var channel = new SimulatedAwccChannel();
        channel.ClearFans();
        channel.SetFan(70, 6);

        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(CreateDevice(channel));
        Assert.Equal(FanRole.Gpu, fans[0].Role);
        Assert.Equal(FanRoleSource.Sensor, fans[0].RoleSource);
    }

    [Fact]
    public void NoSensorsAndNoHintMeansUnknownRole()
    {
        var descriptor = new FanDescriptor(0, 70, Array.Empty<int>(), FanRole.Unknown, FanRoleSource.None);
        IReadOnlyList<FanDescriptor> resolved = FanRoleResolver.Resolve(new[] { descriptor });
        Assert.Equal(FanRole.Unknown, resolved[0].Role);
        Assert.Null(resolved[0].PrimarySensorId);
        Assert.Contains("Fan 1", resolved[0].DisplayName);
    }

    [Fact]
    public void SensorCountIsCappedToDefendAgainstGarbage()
    {
        var channel = new SimulatedAwccChannel();
        channel.ClearFans();
        int[] many = Enumerable.Range(1, 40).ToArray();
        channel.SetFan(60, many);

        IReadOnlyList<FanDescriptor> fans = FanDiscovery.Discover(CreateDevice(channel));
        Assert.Equal(FanDiscovery.MaxSensorsPerFan, fans[0].SensorIds.Count);
    }

    [Fact]
    public void EmptySystemYieldsNoFans()
    {
        var channel = new SimulatedAwccChannel();
        channel.ClearFans();
        Assert.Empty(FanDiscovery.Discover(CreateDevice(channel)));
    }
}
