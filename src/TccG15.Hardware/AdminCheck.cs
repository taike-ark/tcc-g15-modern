using System.Runtime.InteropServices;
using System.Runtime.Versioning;

namespace TccG15.Hardware;

/// <summary>管理员权限检测。硬件访问(WMI root\WMI)必须要管理员,提前判断能给出可操作的提示。</summary>
[SupportedOSPlatform("windows")]
public static class AdminCheck
{
    [DllImport("shell32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsUserAnAdmin();

    public static bool IsAdministrator()
    {
        try
        {
            return IsUserAnAdmin();
        }
        catch (DllNotFoundException)
        {
            return false;
        }
        catch (EntryPointNotFoundException)
        {
            return false;
        }
    }
}
