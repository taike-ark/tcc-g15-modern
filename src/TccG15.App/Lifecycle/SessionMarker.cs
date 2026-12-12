using TccG15.Core.Protocol;

namespace TccG15.App.Lifecycle;

/// <summary>
/// 运行标记:记录「本次运行把模式改成了什么」。
/// 用途:崩溃/被杀/断电后,下次启动能看到标记 → 说明上次没有正常退出,
/// 于是先把模式恢复成 Balanced,避免把风扇留在用户的某个自定义档位上(旧版没有这层保险)。
/// </summary>
public sealed class SessionMarker
{
    private readonly string _path;

    public SessionMarker(string path) => _path = path ?? throw new ArgumentNullException(nameof(path));

    public string Path => _path;

    /// <summary>开始一次运行:标记「当前模式由我们接管」。</summary>
    public void Begin(ThermalMode mode)
    {
        try
        {
            string? directory = System.IO.Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(directory))
            {
                Directory.CreateDirectory(directory);
            }

            string temp = _path + ".tmp";
            File.WriteAllText(temp, $"mode={ThermalModes.ToLegacyName(mode)}\nstarted={DateTimeOffset.Now:O}\n");
            File.Move(temp, _path, overwrite: true);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            // 标记写不了不影响运行;只是失去「脏状态检测」能力。
        }
    }

    /// <summary>是否存在上次未正常退出留下的标记。</summary>
    public bool TryReadDirty(out ThermalMode mode)
    {
        mode = ThermalMode.Balanced;
        try
        {
            if (!File.Exists(_path))
            {
                return false;
            }

            foreach (string line in File.ReadLines(_path))
            {
                if (line.StartsWith("mode=", StringComparison.Ordinal))
                {
                    string value = line[5..].Trim();
                    if (!ThermalModes.TryParseLegacy(value, out mode))
                    {
                        mode = ThermalMode.Balanced;
                    }

                    return true;
                }
            }

            // 文件存在但内容不成形:同样按「未正常退出」处理,保守恢复 Balanced。
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    /// <summary>正常退出:清除标记。</summary>
    public void Clear()
    {
        try
        {
            if (File.Exists(_path))
            {
                File.Delete(_path);
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            // 清不掉只会在下次启动多一次「脏状态」提示,不影响功能。
        }
    }
}
