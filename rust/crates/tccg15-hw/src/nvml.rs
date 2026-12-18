//! NVIDIA NVML temperature source (no crates, plain `LoadLibrary`).

use std::ffi::c_void;

use tccg15_core::session::GpuTemperatureSource;
use tccg15_win::com::{ansi_nul, wide};
use tccg15_win::ffi;
use tccg15_win::sys;
use tccg15_win::types::*;

type NvmlInit = unsafe extern "C" fn() -> i32;
type NvmlShutdown = unsafe extern "C" fn() -> i32;
type NvmlGetHandle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlGetTemperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type NvmlGetName = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;

const NVML_SUCCESS: i32 = 0;
// LoadLibraryExW flags: only System32 plus the DLL's own (trusted) directory.
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0000_0100;

pub struct NvmlGpu {
    device: *mut c_void,
    name: Option<String>,
    get_temperature: NvmlGetTemperature,
    shutdown: NvmlShutdown,
    library: HMODULE,
}

impl NvmlGpu {
    /// Try to open NVML. Returns `(None, Some(reason))` on any failure; never
    /// panics and never blocks the UI.
    pub fn try_open() -> (Option<Self>, Option<String>) {
        let Some(handle) = load_library() else {
            return (
                None,
                Some("找不到 nvml.dll(未安装 NVIDIA 驱动或非 N 卡机型)。".to_string()),
            );
        };

        let Some(init) = bind::<NvmlInit>(handle, "nvmlInit_v2") else {
            unsafe { ffi::FreeLibrary(handle) };
            return (None, Some("nvml.dll 缺少 nvmlInit_v2。".to_string()));
        };
        let Some(shutdown) = bind::<NvmlShutdown>(handle, "nvmlShutdown") else {
            unsafe { ffi::FreeLibrary(handle) };
            return (None, Some("nvml.dll 缺少 nvmlShutdown。".to_string()));
        };
        let Some(get_handle) = bind::<NvmlGetHandle>(handle, "nvmlDeviceGetHandleByIndex_v2") else {
            unsafe { ffi::FreeLibrary(handle) };
            return (None, Some("nvml.dll 缺少 nvmlDeviceGetHandleByIndex_v2。".to_string()));
        };
        let Some(get_temperature) = bind::<NvmlGetTemperature>(handle, "nvmlDeviceGetTemperature") else {
            unsafe { ffi::FreeLibrary(handle) };
            return (None, Some("nvml.dll 缺少 nvmlDeviceGetTemperature。".to_string()));
        };
        let Some(get_name) = bind::<NvmlGetName>(handle, "nvmlDeviceGetName") else {
            unsafe { ffi::FreeLibrary(handle) };
            return (None, Some("nvml.dll 缺少 nvmlDeviceGetName。".to_string()));
        };

        let rc = unsafe { init() };
        if rc != NVML_SUCCESS {
            unsafe { ffi::FreeLibrary(handle) };
            return (None, Some("nvmlInit_v2 初始化失败。".to_string()));
        }

        let mut device: *mut c_void = core::ptr::null_mut();
        let rc = unsafe { get_handle(0, &mut device) };
        if rc != NVML_SUCCESS || device.is_null() {
            unsafe {
                shutdown();
                ffi::FreeLibrary(handle);
            }
            return (None, Some("NVML 取不到第 0 号显卡句柄。".to_string()));
        }

        let mut buffer = [0u8; 96];
        let name = if unsafe { get_name(device, buffer.as_mut_ptr(), 96) } == NVML_SUCCESS {
            let len = buffer.iter().position(|&b| b == 0).unwrap_or(96);
            let text = String::from_utf8_lossy(&buffer[..len]).trim().to_string();
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        } else {
            None
        };

        (
            Some(Self {
                device,
                name,
                get_temperature,
                shutdown,
                library: handle,
            }),
            None,
        )
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn read_temperature(&self) -> Option<i32> {
        let mut value: u32 = 0;
        if unsafe { (self.get_temperature)(self.device, 0, &mut value) } != NVML_SUCCESS {
            return None;
        }
        let value = value as i32;
        if (-40..=150).contains(&value) {
            Some(value)
        } else {
            None
        }
    }
}

impl GpuTemperatureSource for NvmlGpu {
    fn name(&self) -> &str {
        self.name.as_deref().unwrap_or("NVIDIA GPU")
    }
    fn read_temperature(&mut self) -> Option<i32> {
        NvmlGpu::read_temperature(self)
    }
}

impl Drop for NvmlGpu {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
            ffi::FreeLibrary(self.library);
        }
        self.device = core::ptr::null_mut();
    }
}

fn load_library() -> Option<HMODULE> {
    // No bare "nvml.dll": only absolute, trusted locations. Combined with
    // LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, a DLL in
    // the (user-writable) application directory can no longer hijack an elevated
    // process through the normal search order.
    let mut candidates: Vec<String> = Vec::new();
    if let Some(pf) = sys::env_var("ProgramFiles") {
        if !pf.is_empty() {
            candidates.push(format!(r"{pf}\NVIDIA Corporation\NVSMI\nvml.dll"));
            candidates.push(format!(r"{pf}\NVIDIA Corporation\NVIDIA app\nvml.dll"));
        }
    }
    if let Some(pf86) = sys::env_var("ProgramFiles(x86)") {
        if !pf86.is_empty() {
            candidates.push(format!(r"{pf86}\NVIDIA Corporation\NVSMI\nvml.dll"));
        }
    }
    if let Some(system_root) = sys::env_var("SystemRoot") {
        if !system_root.is_empty() {
            candidates.push(format!(r"{system_root}\System32\nvml.dll"));
        }
    }
    candidates.push(r"C:\Windows\System32\nvml.dll".to_string());

    for candidate in candidates {
        let wide = wide(&candidate);
        let handle = unsafe {
            ffi::LoadLibraryExW(
                wide.as_ptr(),
                core::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
            )
        };
        if !handle.is_null() {
            return Some(handle);
        }
    }
    None
}

fn bind<T: Copy>(handle: HMODULE, name: &str) -> Option<T> {
    let ansi = ansi_nul(name);
    let proc = unsafe { ffi::GetProcAddress(handle, ansi.as_ptr()) };
    if proc.is_null() {
        return None;
    }
    Some(unsafe { core::mem::transmute_copy::<*mut c_void, T>(&proc) })
}
