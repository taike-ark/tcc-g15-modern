using TccG15.App.Settings;
using TccG15.Core.Protocol;
using TccG15.Core.Settings;

namespace TccG15.Tests;

public sealed class SettingsToleranceTests
{
    [Fact]
    public void UnknownEnumValuesFallBackToDefaults()
    {
        string dir = Path.Combine(AppContext.BaseDirectory, "test-tmp", "tccg15-settings-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string path = Path.Combine(dir, "settings.json");
            File.WriteAllText(path, "{\"mode\":\"FutureMode\",\"theme\":\"FutureTheme\"}", System.Text.Encoding.UTF8);

            AppSettings? loaded = JsonSettingsStore.TryLoadFrom(path, out string? error);

            Assert.True(error is null, "tolerant enums should not fail the whole file");
            Assert.NotNull(loaded);
            Assert.Equal(ThermalMode.Balanced, loaded!.Mode);
            Assert.Equal(ThemePreference.System, loaded.Theme);
        }
        finally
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
        }
    }
}
