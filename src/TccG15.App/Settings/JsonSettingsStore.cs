using System.Text.Json;
using System.Text.Json.Serialization;
using TccG15.Core.Settings;

namespace TccG15.App.Settings;

/// <summary>
/// JSON 配置存储。
/// 特点:
/// 1. **原子写**:先写同目录临时文件再 <see cref="File.Move(string, string, bool)"/> 覆盖,断电/崩溃不会留下半截 JSON;
/// 2. **读时归一**:任何坏值都经过 <see cref="SettingsNormalizer"/>,下游永远拿到安全值;
/// 3. **失败即默认**:文件损坏/无权限时不抛异常,返回默认配置并记录问题(应用必须能起来)。
/// </summary>
public sealed class JsonSettingsStore : ISettingsStore
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        WriteIndented = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.Never,
        // 中文(曲线预设名等)按原样输出,而不是 \uXXXX:配置文件是给人看/手改的。
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        Converters = { new ThemePreferenceConverter(), new ThermalModeJsonConverter(), new JsonStringEnumConverter() },
    };

    private readonly string _path;
    private readonly object _saveSync = new();

    public JsonSettingsStore(string path) => _path = path ?? throw new ArgumentNullException(nameof(path));

    public string Path => _path;

    /// <summary>最近一次 <see cref="Load"/> 发现的问题(供诊断页/日志)。</summary>
    public IReadOnlyList<SettingsIssue> LastLoadIssues { get; private set; } = Array.Empty<SettingsIssue>();

    public static string DefaultPath => System.IO.Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "TccG15Modern",
        "settings.json");

    public AppSettings Load()
    {
        var issues = new List<SettingsIssue>();

        AppSettings? raw = null;
        try
        {
            if (File.Exists(_path))
            {
                string json = File.ReadAllText(_path);
                raw = JsonSerializer.Deserialize<AppSettings>(json, JsonOptions);
            }
            else
            {
                issues.Add(new SettingsIssue("file", $"配置文件不存在,使用默认值:{_path}"));
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
        {
            issues.Add(new SettingsIssue("file", $"读取配置失败,使用默认值:{ex.Message}"));
        }

        SettingsNormalizationResult normalized = SettingsNormalizer.Normalize(raw);
        issues.AddRange(normalized.Issues);
        LastLoadIssues = issues;
        return normalized.Settings;
    }

    public void Save(AppSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);

        // 采样线程(失效保护切模式)和 UI 线程(改设置)都会保存同一份配置:
        // 串行化保存 + 每次唯一临时文件名,避免固定 .tmp 并发 IOException。
        lock (_saveSync)
        {
            string directory = System.IO.Path.GetDirectoryName(_path) ?? ".";
            Directory.CreateDirectory(directory);

            string temp = _path + "." + Guid.NewGuid().ToString("N") + ".tmp";
            string json = JsonSerializer.Serialize(settings, JsonOptions);
            try
            {
                // 先落盘临时文件(并 flush),再原子替换。CreateNew 不跟随已存在的链接。
                using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                using (var writer = new StreamWriter(stream))
                {
                    writer.Write(json);
                    writer.Flush();
                    stream.Flush(flushToDisk: true);
                }

                File.Move(temp, _path, overwrite: true);
            }
            finally
            {
                TryDelete(temp);
            }
        }
    }

    /// <summary>导出到任意路径(原子写;用于设置页的「导出配置」)。</summary>
    public void SaveTo(string path, AppSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        ArgumentException.ThrowIfNullOrWhiteSpace(path);

        lock (_saveSync)
        {
            string? directory = System.IO.Path.GetDirectoryName(System.IO.Path.GetFullPath(path));
            if (!string.IsNullOrEmpty(directory))
            {
                Directory.CreateDirectory(directory);
            }

            string temp = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
            string json = JsonSerializer.Serialize(settings, JsonOptions);
            try
            {
                using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                using (var writer = new StreamWriter(stream))
                {
                    writer.Write(json);
                    writer.Flush();
                    stream.Flush(flushToDisk: true);
                }

                File.Move(temp, path, overwrite: true);
            }
            finally
            {
                TryDelete(temp);
            }
        }
    }

    private static void TryDelete(string path)
    {
        try
        {
            File.Delete(path);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            // 临时文件清理失败不掩盖原始保存结果。
        }
    }

    /// <summary>
    /// 从任意路径读取一份配置(导入)。坏文件/坏 JSON 返回 <c>null</c> 并给出原因,
    /// 绝不抛异常把界面带崩(与 <see cref="Load"/> 的策略一致)。
    /// </summary>
    public static AppSettings? TryLoadFrom(string path, out string? error)
    {
        try
        {
            if (!File.Exists(path))
            {
                error = "文件不存在:" + path;
                return null;
            }

            string json = File.ReadAllText(path);
            AppSettings? raw = JsonSerializer.Deserialize<AppSettings>(json, JsonOptions);
            if (raw is null)
            {
                error = "文件内容为空或不是合法配置。";
                return null;
            }

            error = null;
            return SettingsNormalizer.Normalize(raw).Settings;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
        {
            error = "读取配置失败:" + ex.Message;
            return null;
        }
    }
}
