using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace TccG15.Ui.Views;

/// <summary>
/// 让无边框窗口走 Win11 的 DWM 圆角（DWMWA_WINDOW_CORNER_PREFERENCE = 2）。
/// Win10 没有该属性，调用失败即保持方角，不影响其它功能。
/// </summary>
internal static class WindowCorners
{
    private const int DwmwaWindowCornerPreference = 33;
    private const int DwmwcpRound = 2;

    public static void Apply(Window window)
    {
        window.SourceInitialized += (_, _) =>
        {
            IntPtr handle = new WindowInteropHelper(window).Handle;
            int preference = DwmwcpRound;
            try
            {
                _ = DwmSetWindowAttribute(handle, DwmwaWindowCornerPreference, ref preference, sizeof(int));
            }
            catch (DllNotFoundException)
            {
                // 极老系统没有 dwmapi：保持方角。
            }
            catch (EntryPointNotFoundException)
            {
                // Win10：无该导出，保持方角。
            }
        };
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);
}
