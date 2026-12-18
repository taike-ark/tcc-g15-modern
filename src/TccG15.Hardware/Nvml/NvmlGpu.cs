using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using TccG15.Core.Devices;

namespace TccG15.Hardware.Nvml;

/// <summary>
/// 通过 NVIDIA 驱动自带的 <c>nvml.dll</c> 读独显温度与型号（零 NuGet，纯 P/Invoke）。
/// </summary>
/// <remarks>
/// 为什么需要它:2026-12-11 真机实测,Dell G15(RTX 30 系 Laptop)的 AWCC
/// <c>Thermal_Information(selector 6)</c> 恒返回 0 ℃,而 <c>nvidia-smi</c> 显示 49.9 ℃。
/// AWCC 全量扫 1–48 也只有 CPU 传感器有值 → 该机型只能从驱动侧拿 GPU 温度。
/// 失败(无 N 卡 / 驱动缺失 / 调用异常)时返回 null,调用方回退 AWCC。
/// </remarks>
public sealed class NvmlGpu : IGpuTemperatureSource, IDisposable
{
    /// <summary>NVML 温度传感器类型:0 = 核心温度。</summary>
    private const uint TemperatureSensorGpu = 0;

    private const int NvmlSuccess = 0;

    private readonly nvmlInit_v2 _init;
    private readonly nvmlShutdown _shutdown;
    private readonly nvmlDeviceGetHandleByIndex_v2 _getHandle;
    private readonly nvmlDeviceGetTemperature _getTemperature;
    private readonly nvmlDeviceGetName _getName;
    private readonly IntPtr _library;
    private IntPtr _device;
    private bool _disposed;

    private NvmlGpu(
        nvmlInit_v2 init,
        nvmlShutdown shutdown,
        nvmlDeviceGetHandleByIndex_v2 getHandle,
        nvmlDeviceGetTemperature getTemperature,
        nvmlDeviceGetName getName,
        IntPtr library,
        IntPtr device,
        string? name)
    {
        _init = init;
        _shutdown = shutdown;
        _getHandle = getHandle;
        _getTemperature = getTemperature;
        _getName = getName;
        _library = library;
        _device = device;
        Name = name;
    }

    public string? Name { get; }

    /// <summary>
    /// 尝试打开 NVML。没有 NVIDIA 显卡 / 驱动未安装 / nvml.dll 找不到时返回 <c>null</c>，
    /// 并给出可读原因（只用于日志，不打扰用户）。
    /// </summary>
    public static NvmlGpu? TryOpen(out string? error)
    {
        error = null;
        IntPtr library = IntPtr.Zero;

        // 只接受绝对路径,并使用 System32 + DLL 所在目录的受限搜索标志,
        // 不给程序目录/当前目录里的同名 nvml.dll 劫持已提权进程的机会。
        const uint searchFlags = 0x00000800 /* LOAD_LIBRARY_SEARCH_SYSTEM32 */ | 0x00000100 /* LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR */;
        foreach (string candidate in CandidatePaths())
        {
            IntPtr handle = LoadLibraryExW(candidate, IntPtr.Zero, searchFlags);
            if (handle != IntPtr.Zero)
            {
                library = handle;
                break;
            }
        }

        if (library == IntPtr.Zero)
        {
            error = "找不到 nvml.dll（未安装 NVIDIA 驱动或非 N 卡机型）。";
            return null;
        }

        try
        {
            nvmlInit_v2 init = Bind<nvmlInit_v2>(library, "nvmlInit_v2");
            nvmlShutdown shutdown = Bind<nvmlShutdown>(library, "nvmlShutdown");
            nvmlDeviceGetHandleByIndex_v2 getHandle = Bind<nvmlDeviceGetHandleByIndex_v2>(library, "nvmlDeviceGetHandleByIndex_v2");
            nvmlDeviceGetTemperature getTemperature = Bind<nvmlDeviceGetTemperature>(library, "nvmlDeviceGetTemperature");
            nvmlDeviceGetName getName = Bind<nvmlDeviceGetName>(library, "nvmlDeviceGetName");

            if (init() != NvmlSuccess)
            {
                error = "nvmlInit_v2 初始化失败。";
                _ = FreeLibrary(library);
                return null;
            }

            if (getHandle(0, out IntPtr device) != NvmlSuccess || device == IntPtr.Zero)
            {
                error = "NVML 取不到第 0 号显卡句柄。";
                _ = shutdown();
                _ = FreeLibrary(library);
                return null;
            }

            string? name = ReadName(getName, device);
            return new NvmlGpu(init, shutdown, getHandle, getTemperature, getName, library, device, name);
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or InvalidOperationException)
        {
            error = "加载 NVML 失败:" + ex.Message;
            TryShutdownIfInitialized(library);
            _ = FreeLibrary(library);
            return null;
        }
    }

    public int? ReadTemperature()
    {
        if (_disposed)
        {
            return null;
        }

        try
        {
            if (_getTemperature(_device, TemperatureSensorGpu, out uint temperature) != NvmlSuccess)
            {
                return null;
            }

            // 与 AWCC 路径共用同一合理性区间,避免驱动异常值污染历史/失效保护。
            int value = unchecked((int)temperature);
            return value is >= -40 and <= 150 ? value : null;
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException)
        {
            return null;
        }
    }

    private static string? ReadName(nvmlDeviceGetName getName, IntPtr device)
    {
        var buffer = new byte[96];
        if (getName(device, buffer, (uint)buffer.Length) != NvmlSuccess)
        {
            return null;
        }

        int length = Array.IndexOf(buffer, (byte)0);
        if (length < 0)
        {
            length = buffer.Length;
        }

        string name = Encoding.UTF8.GetString(buffer, 0, length).Trim();
        return name.Length == 0 ? null : name;
    }

    private static IEnumerable<string> CandidatePaths()
    {
        string programFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
        string programFilesX86 = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86);
        yield return Path.Combine(programFiles, "NVIDIA Corporation", "NVSMI", "nvml.dll");
        yield return Path.Combine(programFiles, "NVIDIA Corporation", "NVIDIA app", "nvml.dll");
        if (!string.IsNullOrEmpty(programFilesX86))
        {
            yield return Path.Combine(programFilesX86, "NVIDIA Corporation", "NVSMI", "nvml.dll");
        }

        yield return Path.Combine(Environment.SystemDirectory, "nvml.dll");
        yield return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "nvml.dll");
    }

    private static T Bind<T>(IntPtr library, string name) where T : Delegate
    {
        if (!NativeLibrary.TryGetExport(library, name, out IntPtr address) || address == IntPtr.Zero)
        {
            throw new EntryPointNotFoundException(name);
        }

        return Marshal.GetDelegateForFunctionPointer<T>(address);
    }

    private static void TryShutdownIfInitialized(IntPtr library)
    {
        try
        {
            if (NativeLibrary.TryGetExport(library, "nvmlShutdown", out IntPtr address) && address != IntPtr.Zero)
            {
                Marshal.GetDelegateForFunctionPointer<nvmlShutdown>(address)();
            }
        }
        catch (Exception)
        {
            // 清理失败不影响主流程。
        }
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        try
        {
            _ = _shutdown();
        }
        catch (Exception)
        {
            // 退出路径:NVML 关不掉也不能影响进程退出。
        }

        _ = FreeLibrary(_library);
        _device = IntPtr.Zero;
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern IntPtr LoadLibraryExW(string lpLibFileName, IntPtr hFile, uint dwFlags);

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool FreeLibrary(IntPtr hModule);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int nvmlInit_v2();

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int nvmlShutdown();

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int nvmlDeviceGetHandleByIndex_v2(uint index, out IntPtr device);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int nvmlDeviceGetTemperature(IntPtr device, uint sensorType, out uint temperature);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate int nvmlDeviceGetName(IntPtr device, byte[] name, uint length);
}
