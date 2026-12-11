using System.Runtime.InteropServices;
using System.Windows.Interop;
using TccG15.App.Hotkeys;

namespace TccG15.AppHost.Hotkeys;

/// <summary>
/// 真实全局热键后端:<c>RegisterHotKey</c> + 一个只收 WM_HOTKEY 的消息窗口(<see cref="HwndSource"/>)。
/// 注册失败(被占用)时把系统错误码翻译成可读原因,而不是静默失败(旧版只 <c>print</c>)。
/// </summary>
internal sealed class WindowHotkeyBackend : IHotkeyBackend, IDisposable
{
    private const int WmHotkey = 0x0312;
    private const int ModNoRepeat = 0x4000;

    private readonly HwndSource _source;
    private readonly Dictionary<int, Action> _callbacks = new();
    private bool _disposed;

    public WindowHotkeyBackend()
    {
        // 只要消息、不参与显示:0 尺寸 + 隐式样式,创建完立刻隐藏。
        var parameters = new HwndSourceParameters("TccG15.HotkeyWindow")
        {
            Width = 0,
            Height = 0,
            WindowStyle = 0,
            ExtendedWindowStyle = 0,
        };

        _source = new HwndSource(parameters);
        _source.AddHook(WndProc);
    }

    public IntPtr Handle => _source.Handle;

    public bool TryRegister(int id, int virtualKey, HotkeyModifiers modifiers, Action onPressed, out string? error)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);

        // 同一 id 重复注册:先注销,保证「改热键」真的生效。
        Unregister(id);

        uint mods = (uint)modifiers;
        if (mods != 0)
        {
            mods |= ModNoRepeat;
        }

        if (!RegisterHotKey(_source.Handle, id, mods, (uint)virtualKey))
        {
            int code = Marshal.GetLastWin32Error();
            error = code switch
            {
                1409 => "该组合已被其它程序占用(错误 1409)。",
                1400 => "热键无效(错误 1400)。",
                _ => $"RegisterHotKey 失败(错误 {code})。",
            };
            return false;
        }

        _callbacks[id] = onPressed;
        error = null;
        return true;
    }

    public void Unregister(int id)
    {
        if (_disposed)
        {
            return;
        }

        if (_callbacks.Remove(id))
        {
            UnregisterHotKey(_source.Handle, id);
        }
    }

    private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg != WmHotkey)
        {
            return IntPtr.Zero;
        }

        int id = wParam.ToInt32();
        if (_callbacks.TryGetValue(id, out Action? callback))
        {
            handled = true;
            try
            {
                callback();
            }
            catch (Exception)
            {
                // 热键回调里绝不能让异常穿过窗口过程。
            }
        }

        return IntPtr.Zero;
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        foreach (int id in _callbacks.Keys.ToArray())
        {
            UnregisterHotKey(_source.Handle, id);
        }

        _callbacks.Clear();
        _source.RemoveHook(WndProc);
        _source.Dispose();
        _disposed = true;
    }

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint fsModifiers, uint vk);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnregisterHotKey(IntPtr hWnd, int id);
}
