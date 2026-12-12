using Microsoft.Win32;
using TccG15.Core.Settings;

namespace TccG15.App.Settings;

/// <summary>
/// 旧版 <c>QSettings</c> 的只读适配器。
/// 旧版用 <c>QSettings("github.com/AlexIII/tcc-g15", "AWCC")</c>,在 Windows 原生格式下落在
/// <c>HKCU\Software\&lt;organization&gt;\&lt;application&gt;</c>;organization 里带 <c>/</c>,
/// Qt 会把它转成分隔符,因此存在两种可能的实际路径,这里按候选依次探测(只读,不写)。
/// </summary>
public sealed class LegacyQSettingsReader : ILegacySettingsReader
{
    /// <summary>候选注册表路径(按可能性排序)。</summary>
    public static readonly string[] CandidatePaths =
    [
        @"Software\github.com\AlexIII\tcc-g15\AWCC",   // "/" 被当成层级分隔符(最可能)
        @"Software\github.com/AlexIII/tcc-g15\AWCC",   // "/" 原样保留
        @"Software\AWCC\AWCC",                          // 兜底:组织名被截断的旧版本
    ];

    private readonly string? _resolvedPath;

    public LegacyQSettingsReader()
    {
        _resolvedPath = ResolvePath();
    }

    public string? ResolvedPath => _resolvedPath;

    public bool HasLegacyData => _resolvedPath is not null;

    private static string? ResolvePath()
    {
        foreach (string candidate in CandidatePaths)
        {
            try
            {
                using RegistryKey? key = Registry.CurrentUser.OpenSubKey(candidate);
                if (key is not null && key.ValueCount > 0)
                {
                    return candidate;
                }
            }
            catch (Exception ex) when (ex is UnauthorizedAccessException or System.Security.SecurityException)
            {
                // 读不到就继续下一个候选;旧配置读不到不影响新版本启动。
            }
        }

        return null;
    }

    public string? GetString(string key) => ReadRaw(key);

    public int? GetInt(string key)
    {
        string? raw = ReadRaw(key);
        return int.TryParse(raw, out int value) ? value : null;
    }

    public bool? GetBool(string key)
    {
        string? raw = ReadRaw(key)?.Trim().ToLowerInvariant();
        return raw switch
        {
            "true" or "1" or "yes" or "on" => true,
            "false" or "0" or "no" or "off" => false,
            _ => null,
        };
    }

    private string? ReadRaw(string key)
    {
        if (_resolvedPath is null)
        {
            return null;
        }

        try
        {
            object? value = Registry.GetValue(@"HKEY_CURRENT_USER\" + _resolvedPath, key, null);
            string? text = value switch
            {
                null => null,
                string s => s,
                _ => Convert.ToString(value, System.Globalization.CultureInfo.InvariantCulture),
            };

            return Unwrap(text);
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException or System.Security.SecurityException)
        {
            return null;
        }
    }

    /// <summary>QSettings 会为部分类型加上 <c>@Variant(...)</c> 包装,读的时候剥掉。</summary>
    private static string? Unwrap(string? text)
    {
        if (string.IsNullOrEmpty(text))
        {
            return text;
        }

        if (text.StartsWith("@Variant(", StringComparison.Ordinal) && text.EndsWith(')'))
        {
            text = text[9..^1];
        }

        if (text.Length >= 2 && text[0] == '"' && text[^1] == '"')
        {
            text = text[1..^1];
        }

        return text;
    }
}
