using System.Text;

namespace TccG15.AppHost;

/// <summary>
/// 程序的数据目录。默认 <c>%APPDATA%\TccG15Modern</c>;环境变量 <c>TCCG15_DATA_DIR</c> 可覆盖(便携模式)。
/// 若默认目录不可写(企业策略、受限沙箱、漫游配置被锁),依次回退到 <c>%LOCALAPPDATA%</c>、<c>%TEMP%</c>,
/// 并用 <see cref="UsedFallback"/> 暴露出来写日志 —— 配置写不进去不能变成「程序打不开」。
/// </summary>
internal static class AppPaths
{
    public const string DataDirectoryVariable = "TCCG15_DATA_DIR";

    private static readonly Lazy<string> Resolved = new(Resolve, isThreadSafe: true);

    public static string DataDirectory => Resolved.Value;

    /// <summary>是否因为首选目录不可写而回退了(日志/诊断用)。</summary>
    public static bool UsedFallback { get; private set; }

    public static string LogDirectory => Path.Combine(DataDirectory, "logs");

    public static string SettingsPath => Path.Combine(DataDirectory, "settings.json");

    public static string SessionMarkerPath => Path.Combine(DataDirectory, "session.marker");

    private static string Resolve()
    {
        var candidates = new List<string>();
        string? overridden = Environment.GetEnvironmentVariable(DataDirectoryVariable);
        if (!string.IsNullOrWhiteSpace(overridden))
        {
            candidates.Add(Path.GetFullPath(overridden));
        }

        candidates.Add(Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "TccG15Modern"));
        candidates.Add(Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "TccG15Modern"));
        candidates.Add(Path.Combine(Path.GetTempPath(), "TccG15Modern"));

        for (int i = 0; i < candidates.Count; i++)
        {
            string candidate = candidates[i];
            if (IsWritable(candidate))
            {
                // 第一个候选就成功 = 没回退;否则说明首选目录不可写。
                UsedFallback = i > 0;
                return candidate;
            }
        }

        // 全都不行:返回首选路径,后续写失败会被各处的 catch 兜住(至少程序能起来)。
        // 这同样不是首选目录可用,必须如实标记回退,否则日志会说谎。
        UsedFallback = true;
        return candidates[0];
    }

    private static bool IsWritable(string directory)
    {
        try
        {
            Directory.CreateDirectory(directory);
            string probe = Path.Combine(directory, ".write-probe");
            File.WriteAllText(probe, "ok", new UTF8Encoding(false));
            File.Delete(probe);
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or NotSupportedException)
        {
            return false;
        }
    }
}
