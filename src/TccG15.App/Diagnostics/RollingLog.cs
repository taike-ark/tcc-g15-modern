using System.Globalization;
using System.Text;

namespace TccG15.App.Diagnostics;

public enum LogLevel
{
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
}

/// <summary>
/// 滚动日志:单文件 + 超限轮转(<c>app.log</c> → <c>app.1.log</c>)。
/// 线程安全、每行立即 flush —— 崩溃前的最后几行必须留下来,这是排查「风扇被钉住」类问题的关键。
/// </summary>
public sealed class RollingLog : IDisposable
{
    private readonly object _sync = new();
    private readonly string _path;
    private readonly long _maxBytes;
    private readonly int _keepFiles;
    private StreamWriter? _writer;
    private bool _disposed;

    public RollingLog(string path, long maxBytes = 2 * 1024 * 1024, int keepFiles = 2)
    {
        _path = path ?? throw new ArgumentNullException(nameof(path));
        _maxBytes = Math.Max(64 * 1024, maxBytes);
        _keepFiles = Math.Clamp(keepFiles, 1, 9);
    }

    public string Path => _path;

    public long MaxBytes => _maxBytes;

    public LogLevel MinimumLevel { get; set; } = LogLevel.Info;

    public void Debug(string message) => Write(LogLevel.Debug, message);

    public void Info(string message) => Write(LogLevel.Info, message);

    public void Warn(string message) => Write(LogLevel.Warn, message);

    public void Error(string message) => Write(LogLevel.Error, message);

    public void Write(LogLevel level, string message)
    {
        if (level < MinimumLevel || _disposed)
        {
            return;
        }

        string line = string.Create(
            CultureInfo.InvariantCulture,
            $"{DateTimeOffset.Now:yyyy-MM-dd HH:mm:ss.fff} [{level.ToString().ToUpperInvariant()}] {message}");

        lock (_sync)
        {
            try
            {
                EnsureWriter();
                if (_writer is null)
                {
                    return;
                }

                _writer.WriteLine(line);
                _writer.Flush();

                if (_writer.BaseStream.Length >= _maxBytes)
                {
                    RotateLocked();
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                // 日志写失败绝不能让应用崩溃。
            }
        }
    }

    private void EnsureWriter()
    {
        if (_writer is not null)
        {
            return;
        }

        string? directory = System.IO.Path.GetDirectoryName(_path);
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }

        var stream = new FileStream(_path, FileMode.Append, FileAccess.Write, FileShare.Read);
        _writer = new StreamWriter(stream, Encoding.UTF8) { AutoFlush = false };
    }

    private void RotateLocked()
    {
        _writer?.Dispose();
        _writer = null;

        // app.log -> app.1.log -> ... 依次后移,超过保留数量丢弃最旧的。
        for (int index = _keepFiles; index >= 1; index--)
        {
            string source = index == 1 ? _path : RotatedPath(index - 1);
            string target = RotatedPath(index);
            try
            {
                if (File.Exists(source))
                {
                    File.Move(source, target, overwrite: true);
                }
            }
            catch (IOException)
            {
                // 轮转失败就继续写当前文件,不抛。
            }
        }
    }

    private string RotatedPath(int index) =>
        System.IO.Path.Combine(
            System.IO.Path.GetDirectoryName(_path) ?? ".",
            $"{System.IO.Path.GetFileNameWithoutExtension(_path)}.{index}{System.IO.Path.GetExtension(_path)}");

    public void Dispose()
    {
        lock (_sync)
        {
            if (_disposed)
            {
                return;
            }

            _disposed = true;
            _writer?.Dispose();
            _writer = null;
        }
    }
}
