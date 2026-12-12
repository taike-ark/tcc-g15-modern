using TccG15.Hardware;

namespace TccG15.Tests;

public sealed class ProbeTests
{
    [Fact]
    public void ProbeReportsFansAndSensors()
    {
        var channel = new SimulatedAwccChannel();
        ProbeReport report = HardwareProbe.Run(channel);

        Assert.True(report.ChannelOpened);
        Assert.True(report.HasFans);
        Assert.Equal(2, report.Fans.Count);
        Assert.Equal(48, report.SensorScan.Count);
        Assert.Equal(2, report.SensorScan.Count(s => s.TempC.HasValue));
        Assert.Equal(2, report.LatencyMs.Count);
        Assert.Null(report.Error);
    }

    [Fact]
    public void ProbeIsReadOnly()
    {
        var channel = new SimulatedAwccChannel();
        HardwareProbe.Run(channel);

        Assert.Null(channel.CurrentMode);
        Assert.Equal(0, channel.FanSpeedPercent.Count);
        Assert.Equal(0L, channel.Calls.Count(c => c.Method == Core.Protocol.AwccMethod.ThermalControl));
    }

    [Fact]
    public void ProbeRendersMarkdown()
    {
        var channel = new SimulatedAwccChannel();
        string markdown = HardwareProbe.Run(channel, new ProbeOptions { InParameterNames = new Dictionary<string, string?> { ["Thermal_Information"] = "arg2" } }).ToMarkdown();

        Assert.Contains("TCC-G15 硬件自检报告", markdown);
        Assert.Contains("方法入参名", markdown);
        Assert.Contains("`arg2`", markdown);
        Assert.Contains("风扇(2 个)", markdown);
        Assert.Contains("传感器扫描", markdown);
        Assert.Contains("未探测(只读模式不会写)", markdown);
    }

    [Fact]
    public void ProbeHandlesEmptySystem()
    {
        var channel = new SimulatedAwccChannel();
        channel.ClearFans();
        ProbeReport report = HardwareProbe.Run(channel);

        Assert.False(report.HasFans);
        Assert.Contains("没有发现任何风扇", report.ToMarkdown());
    }

    [Fact]
    public void ProbeHandlesTransportFailureWithoutThrowing()
    {
        var channel = new SimulatedAwccChannel(new SimulatedChannelOptions { TransportFailure = true });
        ProbeReport report = HardwareProbe.Run(channel);

        Assert.True(report.ChannelOpened);
        Assert.False(report.HasFans);
        Assert.Equal(0, report.SensorScan.Count(s => s.TempC.HasValue));
        Assert.Contains("失败", report.ToMarkdown());
    }

    [Fact]
    public void ProbeSkipsSensorScanWhenDisabled()
    {
        var channel = new SimulatedAwccChannel();
        ProbeReport report = HardwareProbe.Run(channel, new ProbeOptions { ScanSensors = false });
        Assert.Empty(report.SensorScan);
        Assert.True(report.HasFans);
    }
}
