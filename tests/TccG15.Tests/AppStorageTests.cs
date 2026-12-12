using TccG15.App.Devices;
using TccG15.App.Diagnostics;
using TccG15.App.Lifecycle;
using TccG15.App.Settings;
using TccG15.App.Startup;
using TccG15.Core.Devices;
using TccG15.Core.Settings;

namespace TccG15.Tests;

public sealed class AppStorageTests
{
    /// <summary>清理临时目录:清理失败不应让测试失败(杀软/锁文件/提权差异都会影响删除)。</summary>
    private static void Cleanup(string dir)
    {
        try
        {
            Directory.Delete(dir, recursive: true);
        }
        catch (IOException)
        {
        }
        catch (UnauthorizedAccessException)
        {
        }
    }    private static string TempDir()
    {
        // 用测试自身输出目录(工作区内可写),而不是系统 %TEMP%:
        // 提权运行测试时 %TEMP% 可能指向另一个用户上下文而不可写。
        string dir = Path.Combine(AppContext.BaseDirectory, "test-tmp", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        return dir;
    }

    [Fact]
    public void JsonStoreRoundTripsSettings()
    {
        string dir = TempDir();
        try
        {
            string path = Path.Combine(dir, "settings.json");
            var store = new JsonSettingsStore(path);
            store.Save(new AppSettings { Mode = Core.Protocol.ThermalMode.GMode, CpuThresholdC = 90, Theme = ThemePreference.Dark });

            var reader = new JsonSettingsStore(path);
            AppSettings loaded = reader.Load();
            Assert.Equal(Core.Protocol.ThermalMode.GMode, loaded.Mode);
            Assert.Equal(90, loaded.CpuThresholdC);
            Assert.Equal(ThemePreference.Dark, loaded.Theme);
            Assert.True(reader.LastLoadIssues.Count == 0, "valid file must not report issues");
            Assert.False(File.Exists(path + ".tmp"), "temp file must be gone after atomic save");
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void JsonStoreFallsBackToDefaultsWhenMissing()
    {
        string dir = TempDir();
        try
        {
            var store = new JsonSettingsStore(Path.Combine(dir, "nope.json"));
            AppSettings loaded = store.Load();
            Assert.Equal(1000, loaded.SamplePeriodMs);
            Assert.True(store.LastLoadIssues.Count >= 1);
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void JsonStoreSurvivesCorruptFile()
    {
        string dir = TempDir();
        try
        {
            string path = Path.Combine(dir, "settings.json");
            File.WriteAllText(path, "{ this is not json ");
            var store = new JsonSettingsStore(path);
            AppSettings loaded = store.Load();

            Assert.Equal(Core.Protocol.ThermalMode.Balanced, loaded.Mode);
            Assert.True(store.LastLoadIssues.Count > 0);
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void JsonStoreNormalizesOutOfRangeValues()
    {
        string dir = TempDir();
        try
        {
            string path = Path.Combine(dir, "settings.json");
            File.WriteAllText(path, """{ "cpuThresholdC": 300, "samplePeriodMs": 5 }""");
            var store = new JsonSettingsStore(path);
            AppSettings loaded = store.Load();

            Assert.Equal(SettingsNormalizer.MaxCpuThresholdC, loaded.CpuThresholdC);
            Assert.Equal(SettingsNormalizer.MinSamplePeriodMs, loaded.SamplePeriodMs);
            Assert.True(store.LastLoadIssues.Count >= 2);
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void LegacyReaderReportsNoDataWhenAbsent()
    {
        var reader = new LegacyQSettingsReader();
        Assert.Equal(0, reader.CandidatePathsOrNone());
        Assert.Null(reader.GetString("app/mode"));
        Assert.Null(reader.GetBool("app/failsafe_is_on_flag"));
        Assert.Null(reader.GetInt("app/fan/cpu/speed"));
    }

    [Fact]
    public void RollingLogWritesAndRotates()
    {
        string dir = TempDir();
        try
        {
            string path = Path.Combine(dir, "app.log");
            using (var log = new RollingLog(path, maxBytes: 64 * 1024, keepFiles: 1))
            {
                for (int i = 0; i < 200; i++)
                {
                    log.Info("line " + i);
                }
            }

            Assert.True(File.Exists(path));
            string text = File.ReadAllText(path);
            Assert.Contains("[INFO]", text);
            Assert.Contains("line 199", text);
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void RollingLogRotatesWhenExceedingLimit()
    {
        string dir = TempDir();
        try
        {
            string path = Path.Combine(dir, "app.log");
            using (var log = new RollingLog(path, maxBytes: 64 * 1024, keepFiles: 1))
            {
                string filler = new('x', 200);
                for (int i = 0; i < 600; i++)
                {
                    log.Info(filler + i);
                }
            }

            Assert.True(File.Exists(Path.Combine(dir, "app.1.log")), "rotated file should exist");
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void RollingLogRespectsMinimumLevel()
    {
        string dir = TempDir();
        try
        {
            string path = Path.Combine(dir, "app.log");
            using (var log = new RollingLog(path) { MinimumLevel = LogLevel.Warn })
            {
                log.Debug("debug-line");
                log.Warn("warn-line");
            }

            string text = File.ReadAllText(path);
            Assert.DoesNotContain("debug-line", text);
            Assert.Contains("warn-line", text);
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void SingleInstanceRejectsSecondOwner()
    {
        string name = @"Local\TccG15Tests-" + Guid.NewGuid().ToString("N");
        using SingleInstance? first = SingleInstance.TryAcquire(name);
        Assert.NotNull(first);

        SingleInstance? second = SingleInstance.TryAcquire(name);
        Assert.Null(second);

        first!.Dispose();
        using SingleInstance? third = SingleInstance.TryAcquire(name);
        Assert.NotNull(third);
    }

    [Fact]
    public void AutostartXmlContainsEscapedPathAndArguments()
    {
        string xml = AutostartTask.BuildTaskXml(@"C:\Program Files\TCC & Co\app.exe", "--minimized");

        Assert.Contains("TCC-G15-Modern", xml);
        Assert.Contains("HighestAvailable", xml);
        Assert.Contains("--minimized", xml);
        Assert.Contains("Program Files\\TCC &amp; Co\\app.exe", xml);
        Assert.DoesNotContain("<!--EXE_FILE_PATH-->", xml);
    }

    [Fact]
    public void AutostartRejectsNonExePath()
    {
        Assert.Throws<ArgumentException>(() => AutostartTask.BuildTaskXml(@"C:\tools\python.exe\script.py"));
    }

    [Fact]
    public void FanTopologyStoreRoundTrips()
    {
        string dir = TempDir();
        try
        {
            string path = Path.Combine(dir, "fans.json");
            var entries = new[]
            {
                new FanTopologyEntry(50, new[] { 1 }),
                new FanTopologyEntry(51, new[] { 6 }),
            };

            FanTopologyStore.Save(path, entries);
            IReadOnlyList<FanTopologyEntry>? loaded = FanTopologyStore.TryLoad(path);

            Assert.NotNull(loaded);
            Assert.Equal(2, loaded!.Count);
            Assert.Equal(50, loaded[0].FanId);
            Assert.Equal(1, loaded[0].SensorIds[0]);
            Assert.Equal(6, loaded[1].SensorIds[0]);
        }
        finally
        {
            Cleanup(dir);
        }
    }

    [Fact]
    public void AutostartWritesUtf16XmlToTemp()
    {
        string path = AutostartTask.WriteTaskXml(@"C:\apps\tcc-g15.exe", directory: Path.Combine(AppContext.BaseDirectory, "test-tmp"));
        try
        {
            Assert.True(File.Exists(path));
            byte[] head = new byte[2];
            using (FileStream stream = File.OpenRead(path))
            {
                stream.ReadExactly(head);
            }

            Assert.Equal(0xFF, head[0]);
            Assert.Equal(0xFE, head[1]);
        }
        finally
        {
            File.Delete(path);
        }
    }
}

internal static class LegacyReaderTestExtensions
{
    /// <summary>探测结果直接暴露给测试:没有旧数据时返回 0。</summary>
    public static int CandidatePathsOrNone(this LegacyQSettingsReader reader) => reader.HasLegacyData ? 99 : 0;
}
