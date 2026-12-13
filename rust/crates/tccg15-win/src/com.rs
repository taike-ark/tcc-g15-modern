//! Minimal COM plumbing: reference-counted interface pointers and the handful
//! of apartment helpers the app needs.
//!
//! The vtable layout is described by each interface module; this module only
//! knows that slot 0/1/2 are QueryInterface/AddRef/Release.

#![allow(dead_code)]

use crate::ffi;
use crate::types::*;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

/// Marker trait implemented by every COM interface description.
///
/// # Safety
/// `Vtbl` must be a `#[repr(C)]` struct whose first three fields are
/// `QueryInterface`, `AddRef` and `Release`, and `IID` must be the interface id.
pub unsafe trait ComInterface {
    type Vtbl;
    const IID: GUID;
}

/// Owning, non-null COM interface pointer. Released on drop.
pub struct Com<T: ComInterface> {
    ptr: NonNull<c_void>,
    _marker: PhantomData<T>,
}

impl<T: ComInterface> Com<T> {
    /// Take ownership of a raw interface pointer (does not AddRef).
    ///
    /// # Safety
    /// `ptr` must be a valid interface pointer of type `T` that the caller
    /// transfers ownership of.
    pub unsafe fn from_raw(ptr: *mut c_void) -> Option<Self> {
        NonNull::new(ptr).map(|p| Self {
            ptr: p,
            _marker: PhantomData,
        })
    }

    #[inline]
    pub fn as_raw(&self) -> *mut c_void {
        self.ptr.as_ptr()
    }

    /// Raw vtable pointer. Slots 0/1/2 are QueryInterface/AddRef/Release.
    #[inline]
    unsafe fn vtbl_ptr(&self) -> *const usize {
        self.ptr.as_ptr().cast::<*const usize>().read() as *const usize
    }

    /// # Safety
    /// The object must be alive (it is, because `self` owns a reference).
    #[inline]
    pub unsafe fn vtbl(&self) -> &T::Vtbl {
        &*(self.vtbl_ptr() as *const T::Vtbl)
    }

    /// QueryInterface for another interface of the same object.
    pub fn query<U: ComInterface>(&self) -> Result<Com<U>, HRESULT> {
        type QueryFn =
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
        unsafe {
            let mut out: *mut c_void = core::ptr::null_mut();
            let f: QueryFn = core::mem::transmute(*self.vtbl_ptr());
            let hr = f(
                self.as_raw(),
                &U::IID as *const GUID,
                &mut out as *mut *mut c_void,
            );
            if failed(hr) {
                Err(hr)
            } else {
                Com::<U>::from_raw(out).ok_or(E_POINTER)
            }
        }
    }
}

impl<T: ComInterface> Clone for Com<T> {
    fn clone(&self) -> Self {
        type AddRefFn = unsafe extern "system" fn(*mut c_void) -> u32;
        unsafe {
            let f: AddRefFn = core::mem::transmute(*self.vtbl_ptr().add(1));
            f(self.as_raw());
            Self {
                ptr: self.ptr,
                _marker: PhantomData,
            }
        }
    }
}

impl<T: ComInterface> Drop for Com<T> {
    fn drop(&mut self) {
        type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
        unsafe {
            let f: ReleaseFn = core::mem::transmute(*self.vtbl_ptr().add(2));
            f(self.as_raw());
        }
    }
}

/// Common first three vtable slots shared by every COM interface.
#[repr(C)]
pub struct IUnknownVtbl {
    pub query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    pub release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// RAII wrapper around `CoInitializeEx`.
pub struct ComApartment {
    initialized: bool,
}

impl ComApartment {
    pub fn init(kind: u32) -> Self {
        let hr = unsafe { ffi::CoInitializeEx(core::ptr::null_mut(), kind) };
        // S_FALSE means already initialized on this thread; both are fine.
        let initialized = succeeded(hr);
        Self { initialized }
    }

    pub fn is_ok(&self) -> bool {
        self.initialized
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { ffi::CoUninitialize() };
        }
    }
}

/// Create a COM object by CLSID.
pub fn create_instance<T: ComInterface>(clsid: &GUID) -> Result<Com<T>, HRESULT> {
    unsafe {
        let mut out: *mut c_void = core::ptr::null_mut();
        let hr = ffi::CoCreateInstance(
            clsid,
            core::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &T::IID as *const GUID,
            &mut out as *mut *mut c_void,
        );
        if failed(hr) {
            return Err(hr);
        }
        Com::<T>::from_raw(out).ok_or(E_POINTER)
    }
}

/// `&str` -> NUL-terminated UTF-16 (for Win32 `...W` APIs).
pub fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// UTF-16 (NUL-free slice) -> `String`.
pub fn from_wide(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Read a fixed-size UTF-16 inline buffer (e.g. `szTip`) into a `String`.
pub fn from_wide_buf(buf: &[u16]) -> String {
    from_wide(buf)
}

/// Copy a string into an inline NUL-terminated UTF-16 buffer, truncating safely.
pub fn write_wide_buf(dst: &mut [u16], s: &str) {
    let mut n = 0;
    for unit in s.encode_utf16() {
        if n + 1 >= dst.len() {
            break;
        }
        dst[n] = unit;
        n += 1;
    }
    dst[n] = 0;
}

/// Simple ANSI conversion for `GetProcAddress` (ASCII-only names).
pub fn ansi_nul(s: &str) -> Vec<u8> {
    let mut v: Vec<u8> = s.bytes().collect();
    v.push(0);
    v
}

pub mod guid {
    use crate::types::GUID;

    pub const CLSID_WBEM_LOCATOR: GUID = GUID {
        data1: 0x4590_F811,
        data2: 0x1D3A,
        data3: 0x11D0,
        data4: [0x89, 0x1F, 0x00, 0xAA, 0x00, 0x4B, 0x2E, 0x24],
    };

    pub const IID_IWBEM_LOCATOR: GUID = GUID {
        data1: 0xDC12_A687,
        data2: 0x737F,
        data3: 0x11CF,
        data4: [0x88, 0x4D, 0x00, 0xAA, 0x00, 0x4B, 0x2E, 0x24],
    };

    pub const IID_IWBEM_SERVICES: GUID = GUID {
        data1: 0x9556_DC99,
        data2: 0x828C,
        data3: 0x11CF,
        data4: [0xA3, 0x7E, 0x00, 0xAA, 0x00, 0x32, 0x40, 0xC7],
    };

    pub const IID_IWBEM_CLASS_OBJECT: GUID = GUID {
        data1: 0xDC12_A681,
        data2: 0x737F,
        data3: 0x11CF,
        data4: [0x88, 0x4D, 0x00, 0xAA, 0x00, 0x4B, 0x2E, 0x24],
    };

    pub const IID_IENUM_WBEM_CLASS_OBJECT: GUID = GUID {
        data1: 0x0279_47E1,
        data2: 0xD731,
        data3: 0x11CE,
        data4: [0xA3, 0x57, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01],
    };

    pub const CLSID_FILE_OPEN_DIALOG: GUID = GUID {
        data1: 0xDC1C_5E50,
        data2: 0x2C4F,
        data3: 0x4D9A,
        data4: [0xBF, 0x8A, 0x82, 0xE8, 0x2B, 0x4E, 0xE6, 0x37],
    };

    pub const FOLDERID_ROAMING_APP_DATA: GUID = GUID {
        data1: 0x3EB6_8593,
        data2: 0x1B73,
        data3: 0x41A3,
        data4: [0xA6, 0x73, 0xE3, 0x9C, 0x2C, 0xB0, 0x42, 0x2C],
    };

    pub const FOLDERID_LOCAL_APP_DATA: GUID = GUID {
        data1: 0xF1B3_2E46,
        data2: 0x3AA7,
        data3: 0x4A26,
        data4: [0xB5, 0x7B, 0x51, 0x5E, 0x0D, 0x12, 0x8A, 0x0F],
    };
}
