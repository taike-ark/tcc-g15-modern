namespace TccG15.App.Hotkeys;

/// <summary>
/// 热键修饰键位掩码(与 Win32 <c>MOD_*</c> 取值一致,方便直接传给 <c>RegisterHotKey</c>)。
/// 单独定义在 App 层,Core 不关心窗口消息;配置里只存这个整数。
/// </summary>
[Flags]
public enum HotkeyModifiers
{
    None = 0,

    Alt = 0x01,

    Control = 0x02,

    Shift = 0x04,

    Win = 0x08,
}

/// <summary>
/// 全局热键后端抽象(真实实现用 <c>RegisterHotKey</c>,需要消息窗口;测试用假后端)。
/// </summary>
public interface IHotkeyBackend
{
    bool TryRegister(int id, int virtualKey, HotkeyModifiers modifiers, Action onPressed, out string? error);

    void Unregister(int id);
}

/// <summary>
/// 全局热键服务。旧版写死 <c>VK 0x80</c> 且注册失败只 <c>print</c>;
/// 新版:可配置按键与修饰键、注册失败返回可读原因、释放时确保注销。
/// </summary>
public sealed class HotkeyService : IDisposable
{
    public const int DefaultHotkeyVirtualKey = 0x80; // 旧版 F17 / Dell G 键

    private readonly IHotkeyBackend _backend;
    private readonly Action _onPressed;
    private bool _registered;
    private bool _disposed;

    public HotkeyService(IHotkeyBackend backend, int virtualKey, Action onPressed, HotkeyModifiers modifiers = HotkeyModifiers.None, int id = 1)
    {
        _backend = backend ?? throw new ArgumentNullException(nameof(backend));
        _onPressed = onPressed ?? throw new ArgumentNullException(nameof(onPressed));
        VirtualKey = virtualKey;
        Modifiers = modifiers;
        Id = id;
    }

    public int VirtualKey { get; }

    public HotkeyModifiers Modifiers { get; }

    public int Id { get; }

    public bool IsRegistered => _registered;

    public bool TryRegister(out string? error)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        if (_registered)
        {
            error = "热键已注册。";
            return true;
        }

        if (VirtualKey is < 0x01 or > 0xFE)
        {
            error = $"热键码 0x{VirtualKey:X2} 非法(应为 0x01..0xFE)。";
            return false;
        }

        if (!_backend.TryRegister(Id, VirtualKey, Modifiers, _onPressed, out error))
        {
            error ??= $"注册热键 {DescribeModifiers(Modifiers)}0x{VirtualKey:X2} 失败(通常是被其它程序占用)。";
            return false;
        }

        _registered = true;
        error = null;
        return true;
    }

    public void Unregister()
    {
        if (!_registered)
        {
            return;
        }

        _backend.Unregister(Id);
        _registered = false;
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        Unregister();
        _disposed = true;
    }

    private static string DescribeModifiers(HotkeyModifiers modifiers)
    {
        if (modifiers == HotkeyModifiers.None)
        {
            return string.Empty;
        }

        var parts = new List<string>(4);
        if (modifiers.HasFlag(HotkeyModifiers.Control))
        {
            parts.Add("Ctrl+");
        }

        if (modifiers.HasFlag(HotkeyModifiers.Alt))
        {
            parts.Add("Alt+");
        }

        if (modifiers.HasFlag(HotkeyModifiers.Shift))
        {
            parts.Add("Shift+");
        }

        if (modifiers.HasFlag(HotkeyModifiers.Win))
        {
            parts.Add("Win+");
        }

        return string.Concat(parts);
    }
}
