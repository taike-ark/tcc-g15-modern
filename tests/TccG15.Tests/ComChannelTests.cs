using TccG15.Core.Protocol;
using TccG15.Hardware;
using TccG15.Hardware.Wbem;

namespace TccG15.Tests;

public sealed class ComChannelTests
{
    [Fact]
    public void MethodNamesMatchUpstreamWmiDocument()
    {
        Assert.Equal("Thermal_Information", ComAwccChannel.GetMethodName(AwccMethod.ThermalInformation));
        Assert.Equal("GetFanSensors", ComAwccChannel.GetMethodName(AwccMethod.FanSensors));
        Assert.Equal("Thermal_Control", ComAwccChannel.GetMethodName(AwccMethod.ThermalControl));
    }

    [Fact]
    public void PassesEncodedArgToSession()
    {
        var session = new SimulatedWbemSession();
        var channel = ComAwccChannel.FromSession(session);

        Assert.True(channel.TryInvoke(AwccMethod.ThermalInformation, AwccArg.SensorTemperature(6), out uint raw));
        Assert.Equal(50u, raw);
        Assert.Equal(1, session.Calls.Count);
        Assert.Equal("Thermal_Information", session.Calls[0].Method);
        Assert.Equal(0x0604u, session.Calls[0].Arg);
    }

    [Fact]
    public void TransportFailureIsReportedNotThrown()
    {
        var session = new SimulatedWbemSession { IsOpen = false };
        var channel = ComAwccChannel.FromSession(session);

        Assert.False(channel.TryInvoke(AwccMethod.ThermalInformation, 0x0104u, out uint raw));
        Assert.Equal(0u, raw);
        Assert.Contains("closed", session.LastError);
    }

    [Fact]
    public void InParameterNameIsExposedForDiagnostics()
    {
        var session = new SimulatedWbemSession();
        session.InParameterNames["Thermal_Information"] = "arg";
        var channel = ComAwccChannel.FromSession(session);
        Assert.Equal("arg", channel.GetInParameterNameForDiagnostics("Thermal_Information"));
    }

    [Fact]
    public void DisposeClosesUnderlyingSession()
    {
        var session = new SimulatedWbemSession();
        var channel = ComAwccChannel.FromSession(session);
        channel.Dispose();
        Assert.False(session.IsOpen);
        Assert.False(channel.TryInvoke(AwccMethod.ThermalInformation, 0x0104u, out _));
    }

    [Fact]
    public void DeviceLayerWorksOverComSessionAbstraction()
    {
        var session = new SimulatedWbemSession();
        // 传感器 1 返回 61 ℃;风扇 50/51 各带一个传感器。
        session.Handle("Thermal_Information", arg =>
        {
            int selector = (int)(arg & 0xFF);
            int id = (int)((arg >> 8) & 0xFF);
            return selector switch
            {
                4 => (true, (uint)(id == 1 ? 61 : 45)),
                5 => (true, 1800u),
                _ => (true, AwccResult.Invalid),
            };
        });
        session.Handle("GetFanSensors", arg =>
        {
            int selector = (int)(arg & 0xFF);
            int id = (int)((arg >> 8) & 0xFF);
            int index = (int)((arg >> 16) & 0xFF);
            return selector switch
            {
                1 => (true, (uint)(id is 50 or 51 ? 1 : 0)),
                2 => (true, (uint)(id == 50 ? 1 : 6)),
                _ => (true, 0u),
            };
        });

        var channel = ComAwccChannel.FromSession(session);
        var device = new Core.Devices.AwccDevice(channel, new Core.Time.ManualClock());

        Assert.Equal(61, device.ReadTemperature(1) ?? -1);
        Assert.Equal(1800, device.ReadFanRpm(51) ?? -1);

        IReadOnlyList<Core.Devices.FanDescriptor> fans = Core.Devices.FanDiscovery.Discover(device);
        Assert.Equal(2, fans.Count);
        Assert.Equal(Core.Devices.FanRole.Cpu, fans[0].Role);
        Assert.Equal(Core.Devices.FanRole.Gpu, fans[1].Role);
    }
}
