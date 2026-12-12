namespace TccG15.App.Lifecycle;

/// <summary>
/// 单实例守卫。用命名互斥体(而不是旧版的临时目录锁文件):
/// 进程崩溃时内核自动释放句柄,不会像 <c>%TEMP%\*.lock</c> 那样留下脏状态。
/// </summary>
public sealed class SingleInstance : IDisposable
{
    public const string DefaultName = @"Local\TccG15Modern.Instance";

    private Mutex? _mutex;

    private SingleInstance(Mutex mutex) => _mutex = mutex;

    public bool IsOwner => _mutex is not null;

    /// <summary>尝试成为唯一实例;已有实例在跑时返回 null。</summary>
    public static SingleInstance? TryAcquire(string name = DefaultName)
    {
        var mutex = new Mutex(initiallyOwned: false, name, out bool createdNew);
        if (!createdNew)
        {
            mutex.Dispose();
            return null;
        }

        return new SingleInstance(mutex);
    }

    public void Dispose()
    {
        Mutex? mutex = Interlocked.Exchange(ref _mutex, null);
        mutex?.Dispose();
    }
}
