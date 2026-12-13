//! Native WMI COM client (`IWbemLocator` / `IWbemServices` / `IWbemClassObject`).
//!
//! This is the Rust equivalent of "WbemScripting.SWbemLocator + ExecMethod_",
//! but through the native interfaces: no IDispatch, no late binding, no
//! variant marshalling by name resolution.  The vtable layouts below follow
//! `wbemcli.h` exactly.

#![allow(non_snake_case, dead_code)]

use crate::com::{self, Com, ComInterface};
use crate::ffi;
use crate::types::*;
use core::ffi::c_void;
use core::ptr;

fn trace(message: &str) {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("TCCG15_WMI_TRACE").is_some()) {
        return;
    }
    use std::io::Write;
    let path = std::env::temp_dir().join("tccg15-wmi.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

// ---------------------------------------------------------------------------
// IWbemLocator
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct IWbemLocator {
    vtbl: *const IWbemLocatorVtbl,
}

#[repr(C)]
pub struct IWbemLocatorVtbl {
    pub query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    pub release: unsafe extern "system" fn(*mut c_void) -> u32,
    pub connect_server: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        i32,
        *const u16,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
}

unsafe impl ComInterface for IWbemLocator {
    type Vtbl = IWbemLocatorVtbl;
    const IID: GUID = com::guid::IID_IWBEM_LOCATOR;
}

// ---------------------------------------------------------------------------
// IWbemServices (IUnknown + 22 methods; ExecMethod is #22 of those)
// ---------------------------------------------------------------------------

type P = *mut c_void;

#[repr(C)]
pub struct IWbemServices {
    vtbl: *const IWbemServicesVtbl,
}

#[repr(C)]
pub struct IWbemServicesVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub open_namespace:
        unsafe extern "system" fn(P, *const u16, i32, P, *mut P, *mut P) -> HRESULT,
    pub cancel_async_call: unsafe extern "system" fn(P, P) -> HRESULT,
    pub query_object_sink: unsafe extern "system" fn(P, i32, *mut P) -> HRESULT,
    pub get_object: unsafe extern "system" fn(P, *const u16, i32, P, *mut P, *mut P) -> HRESULT,
    pub get_object_async: unsafe extern "system" fn(P, *const u16, i32, P, P) -> HRESULT,
    pub put_class: unsafe extern "system" fn(P, P, i32, P, *mut P) -> HRESULT,
    pub put_class_async: unsafe extern "system" fn(P, P, i32, P, P) -> HRESULT,
    pub delete_class: unsafe extern "system" fn(P, *const u16, i32, P, *mut P) -> HRESULT,
    pub delete_class_async: unsafe extern "system" fn(P, *const u16, i32, P, P) -> HRESULT,
    pub create_class_enum:
        unsafe extern "system" fn(P, *const u16, i32, P, *mut P) -> HRESULT,
    pub create_class_enum_async:
        unsafe extern "system" fn(P, *const u16, i32, P, P) -> HRESULT,
    pub put_instance: unsafe extern "system" fn(P, P, i32, P, *mut P) -> HRESULT,
    pub put_instance_async: unsafe extern "system" fn(P, P, i32, P, P) -> HRESULT,
    pub delete_instance: unsafe extern "system" fn(P, *const u16, i32, P, *mut P) -> HRESULT,
    pub delete_instance_async: unsafe extern "system" fn(P, *const u16, i32, P, P) -> HRESULT,
    pub create_instance_enum: unsafe extern "system" fn(P, *const u16, i32, P, *mut P) -> HRESULT,
    pub create_instance_enum_async: unsafe extern "system" fn(P, *const u16, i32, P, P) -> HRESULT,
    pub exec_query:
        unsafe extern "system" fn(P, *const u16, *const u16, i32, P, *mut P) -> HRESULT,
    pub exec_query_async:
        unsafe extern "system" fn(P, *const u16, *const u16, i32, P, P) -> HRESULT,
    pub exec_notification_query:
        unsafe extern "system" fn(P, *const u16, *const u16, i32, P, *mut P) -> HRESULT,
    pub exec_notification_query_async:
        unsafe extern "system" fn(P, *const u16, *const u16, i32, P, P) -> HRESULT,
    pub exec_method:
        unsafe extern "system" fn(P, *const u16, *const u16, i32, P, P, *mut P, *mut P) -> HRESULT,
    pub exec_method_async:
        unsafe extern "system" fn(P, *const u16, *const u16, i32, P, P, P) -> HRESULT,
}

unsafe impl ComInterface for IWbemServices {
    type Vtbl = IWbemServicesVtbl;
    const IID: GUID = com::guid::IID_IWBEM_SERVICES;
}

// ---------------------------------------------------------------------------
// IWbemClassObject (IUnknown + 24 methods)
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct IWbemClassObject {
    vtbl: *const IWbemClassObjectVtbl,
}

#[repr(C)]
pub struct IWbemClassObjectVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub get_qualifier_set: unsafe extern "system" fn(P, *mut P) -> HRESULT,
    pub get: unsafe extern "system" fn(P, *const u16, i32, *mut VARIANT, *mut i32, *mut i32)
        -> HRESULT,
    pub put: unsafe extern "system" fn(P, *const u16, i32, *const VARIANT, i32) -> HRESULT,
    pub delete: unsafe extern "system" fn(P, *const u16) -> HRESULT,
    pub get_names: unsafe extern "system" fn(P, *const u16, i32, *mut P) -> HRESULT,
    pub begin_enumeration: unsafe extern "system" fn(P, i32) -> HRESULT,
    pub next: unsafe extern "system" fn(
        P,
        i32,
        *mut *mut u16,
        *mut VARIANT,
        *mut i32,
        *mut i32,
    ) -> HRESULT,
    pub end_enumeration: unsafe extern "system" fn(P) -> HRESULT,
    pub get_property_qualifier_set: unsafe extern "system" fn(P, *const u16, *mut P) -> HRESULT,
    pub clone: unsafe extern "system" fn(P, *mut P) -> HRESULT,
    pub get_object_text: unsafe extern "system" fn(P, i32, *mut *mut u16) -> HRESULT,
    pub spawn_derived_class: unsafe extern "system" fn(P, i32, *mut P) -> HRESULT,
    pub spawn_instance: unsafe extern "system" fn(P, i32, *mut P) -> HRESULT,
    pub compare_to: unsafe extern "system" fn(P, i32, P, *mut i32) -> HRESULT,
    pub get_property_origin: unsafe extern "system" fn(P, *const u16, *mut *mut u16) -> HRESULT,
    pub inherits_from: unsafe extern "system" fn(P, *const u16) -> HRESULT,
    pub get_method:
        unsafe extern "system" fn(P, *const u16, i32, *mut P, *mut P) -> HRESULT,
    pub put_method: unsafe extern "system" fn(P, *const u16, i32, P, P) -> HRESULT,
    pub delete_method: unsafe extern "system" fn(P, *const u16) -> HRESULT,
    pub begin_method_enumeration: unsafe extern "system" fn(P, i32) -> HRESULT,
    pub next_method: unsafe extern "system" fn(P, i32, *mut *mut u16, *mut P, *mut P) -> HRESULT,
    pub end_method_enumeration: unsafe extern "system" fn(P) -> HRESULT,
    pub get_method_qualifier_set: unsafe extern "system" fn(P, *const u16, *mut P) -> HRESULT,
    pub get_method_origin: unsafe extern "system" fn(P, *const u16, *mut *mut u16) -> HRESULT,
}

unsafe impl ComInterface for IWbemClassObject {
    type Vtbl = IWbemClassObjectVtbl;
    const IID: GUID = com::guid::IID_IWBEM_CLASS_OBJECT;
}

// ---------------------------------------------------------------------------
// IEnumWbemClassObject (IUnknown + 4 methods)
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct IEnumWbemClassObject {
    vtbl: *const IEnumWbemClassObjectVtbl,
}

#[repr(C)]
pub struct IEnumWbemClassObjectVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub reset: unsafe extern "system" fn(P) -> HRESULT,
    pub next: unsafe extern "system" fn(P, i32, u32, *mut P, *mut u32) -> HRESULT,
    pub skip: unsafe extern "system" fn(P, i32, u32) -> HRESULT,
    pub clone: unsafe extern "system" fn(P, *mut P) -> HRESULT,
}

unsafe impl ComInterface for IEnumWbemClassObject {
    type Vtbl = IEnumWbemClassObjectVtbl;
    const IID: GUID = com::guid::IID_IENUM_WBEM_CLASS_OBJECT;
}

// ---------------------------------------------------------------------------
// BSTR
// ---------------------------------------------------------------------------

/// Owning BSTR. Freed on drop.
pub struct Bstr {
    ptr: *mut u16,
}

impl Bstr {
    pub fn from_str(s: &str) -> Bstr {
        let units: Vec<u16> = s.encode_utf16().collect();
        let ptr = unsafe { ffi::SysAllocStringLen(units.as_ptr(), units.len() as u32) };
        Bstr { ptr }
    }

    pub fn from_ptr(ptr: *mut u16) -> Bstr {
        Bstr { ptr }
    }

    pub fn as_ptr(&self) -> *const u16 {
        self.ptr
    }

    pub fn to_string(&self) -> String {
        if self.ptr.is_null() {
            return String::new();
        }
        unsafe {
            let len = ffi::SysStringLen(self.ptr) as usize;
            let slice = core::slice::from_raw_parts(self.ptr, len);
            String::from_utf16_lossy(slice)
        }
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { ffi::SysFreeString(self.ptr) };
        }
    }
}

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum WmiValue {
    U64(u64),
    I64(i64),
    Bool(bool),
    Str(String),
    Null,
    Other(u16),
}

impl WmiValue {
    /// Convert to a u32 the way `AwccResult.TryNormalize` does.
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            WmiValue::U64(v) => {
                if *v <= u32::MAX as u64 {
                    Some(*v as u32)
                } else {
                    None
                }
            }
            WmiValue::I64(v) => {
                if *v >= 0 && *v <= u32::MAX as i64 {
                    Some(*v as u32)
                } else if *v >= i32::MIN as i64 && *v <= i32::MAX as i64 {
                    // Negative values are preserved as raw two's complement,
                    // matching the C# `unchecked((uint)(int)l)` behaviour.
                    Some(*v as i32 as u32)
                } else {
                    None
                }
            }
            WmiValue::Str(s) => s.trim().parse::<u32>().ok(),
            _ => None,
        }
    }
}

/// Read a VARIANT and clear it. Returns the normalized value.
unsafe fn take_variant(v: &mut VARIANT) -> WmiValue {
    let value = match v.vt {
        VT_UI1 => WmiValue::U64(v.as_u64() & 0xFF),
        VT_UI2 => WmiValue::U64(v.as_u64() & 0xFFFF),
        VT_UI4 | VT_UINT => WmiValue::U64(v.as_u64() & 0xFFFF_FFFF),
        VT_I2 => WmiValue::I64(v.as_u64() as u16 as i16 as i64),
        VT_I4 | VT_INT => WmiValue::I64(v.as_u64() as u32 as i32 as i64),
        VT_I8 => WmiValue::I64(v.as_u64() as i64),
        VT_UI8 => WmiValue::U64(v.as_u64()),
        VT_BOOL => WmiValue::Bool((v.as_u64() & 0xFFFF) != 0),
        VT_BSTR => {
            // Do NOT take ownership here: the BSTR belongs to the variant and
            // is freed by VariantClear below.
            let ptr = v.as_bstr_ptr();
            if ptr.is_null() {
                WmiValue::Str(String::new())
            } else {
                let len = ffi::SysStringLen(ptr as *mut u16) as usize;
                let slice = core::slice::from_raw_parts(ptr, len);
                WmiValue::Str(String::from_utf16_lossy(slice))
            }
        }
        VT_NULL | VT_EMPTY => WmiValue::Null,
        other => WmiValue::Other(other),
    };
    ffi::VariantClear(v);
    value
}

// ---------------------------------------------------------------------------
// Connection
// ---------------------------------------------------------------------------

pub struct WmiConnection {
    services: Com<IWbemServices>,
}

impl WmiConnection {
    /// Connect to a WMI namespace (e.g. `root\WMI`). The caller must have
    /// initialized COM on this thread (MTA).
    pub fn connect(namespace: &str) -> Result<Self, String> {
        trace("wmi: connect start");
        let locator: Com<IWbemLocator> = com::create_instance(&com::guid::CLSID_WBEM_LOCATOR)
            .map_err(|hr| format!("CoCreateInstance(WbemLocator) failed: {}", hex(hr)))?;
        trace("wmi: locator created");

        let ns = com::wide(namespace);
        let mut raw: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = locator.vtbl();
            (vt.connect_server)(
                locator.as_raw(),
                ns.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                0,
                ptr::null(),
                ptr::null_mut(),
                &mut raw as *mut *mut c_void,
            )
        };
        if failed(hr) {
            trace(&format!("wmi: ConnectServer failed {hr:#010X}"));
            return Err(format!("ConnectServer({namespace}) failed: {}", hex(hr)));
        }
        trace("wmi: ConnectServer ok");
        let services = unsafe { Com::<IWbemServices>::from_raw(raw) }
            .ok_or_else(|| "ConnectServer returned null".to_string())?;

        // Impersonation, exactly as the C# session sets ImpersonationLevel = 3.
        unsafe {
            ffi::CoSetProxyBlanket(
                services.as_raw(),
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                ptr::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                ptr::null_mut(),
                EOAC_NONE,
            );
        }
        trace("wmi: proxy blanket ok");

        Ok(Self { services })
    }

    pub fn services(&self) -> &Com<IWbemServices> {
        &self.services
    }

    /// `SELECT * FROM <class>` and return the first instance plus its `__PATH`.
    pub fn query_first_instance(
        &self,
        class_name: &str,
    ) -> Result<(Com<IWbemClassObject>, String), String> {
        trace("wmi: ExecQuery start");
        let lang = Bstr::from_str("WQL");
        let query = Bstr::from_str(&format!("SELECT * FROM {class_name}"));
        let mut raw_enum: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.services.vtbl();
            (vt.exec_query)(
                self.services.as_raw(),
                lang.as_ptr(),
                query.as_ptr(),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                ptr::null_mut(),
                &mut raw_enum as *mut *mut c_void,
            )
        };
        if failed(hr) {
            trace(&format!("wmi: ExecQuery failed {hr:#010X}"));
            return Err(format!("ExecQuery({class_name}) failed: {}", hex(hr)));
        }
        trace("wmi: ExecQuery ok");
        let enumerator = unsafe { Com::<IEnumWbemClassObject>::from_raw(raw_enum) }
            .ok_or_else(|| "ExecQuery returned null enumerator".to_string())?;

        let mut obj_raw: *mut c_void = ptr::null_mut();
        let mut returned: u32 = 0;
        let hr = unsafe {
            let vt = enumerator.vtbl();
            (vt.next)(
                enumerator.as_raw(),
                WBEM_INFINITE,
                1,
                &mut obj_raw as *mut *mut c_void,
                &mut returned,
            )
        };
        if failed(hr) || returned == 0 {
            trace(&format!("wmi: Next failed hr={hr:#010X} returned={returned}"));
            return Err(format!(
                "WMI class {class_name} has no instances (hr={}, count={returned})",
                hex(hr)
            ));
        }
        trace("wmi: Next ok");
        let object = unsafe { Com::<IWbemClassObject>::from_raw(obj_raw) }
            .ok_or_else(|| "WMI instance is null".to_string())?;

        let path = object
            .get("__PATH")
            .and_then(|v| match v {
                WmiValue::Str(s) => Some(s),
                _ => None,
            })
            .ok_or_else(|| "WMI instance has no __PATH".to_string())?;
        trace(&format!("wmi: path={path}"));

        Ok((object, path))
    }

    /// Fetch a class (or object) definition by path.
    pub fn get_object(&self, path: &str) -> Result<Com<IWbemClassObject>, String> {
        let wpath = Bstr::from_str(path);
        let mut raw: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.services.vtbl();
            (vt.get_object)(
                self.services.as_raw(),
                wpath.as_ptr(),
                0,
                ptr::null_mut(),
                &mut raw as *mut *mut c_void,
                ptr::null_mut(),
            )
        };
        if failed(hr) {
            return Err(format!("GetObject({path}) failed: {}", hex(hr)));
        }
        unsafe { Com::<IWbemClassObject>::from_raw(raw) }
            .ok_or_else(|| "GetObject returned null".to_string())
    }
}

// ---------------------------------------------------------------------------
// IWbemClassObject helpers
// ---------------------------------------------------------------------------

impl Com<IWbemClassObject> {
    pub fn get(&self, name: &str) -> Option<WmiValue> {
        trace(&format!("wmi: Get {name}"));
        let wname = com::wide(name);
        let mut v = VARIANT::empty();
        let mut ty: i32 = 0;
        let mut flavor: i32 = 0;
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.get)(
                self.as_raw(),
                wname.as_ptr(),
                0,
                &mut v as *mut VARIANT,
                &mut ty as *mut i32,
                &mut flavor as *mut i32,
            )
        };
        if failed(hr) {
            return None;
        }
        Some(unsafe { take_variant(&mut v) })
    }

    pub fn put_u32(&self, name: &str, value: u32) -> bool {
        let wname = com::wide(name);
        // Some providers are picky about the VARIANT/CIM type pair; try the
        // standard uint32 mapping first, then the signed/alternate pairs.
        // The Dell provider wants a signed VARIANT (VT_I4) but the property's
        // CIM type is UINT32. Keep the standard pair as a fallback for other
        // providers/model years.
        let attempts: [(u16, i32); 3] = [
            (VT_I4, CIM_UINT32),
            (VT_UI4, CIM_UINT32),
            (VT_I4, CIM_SINT32),
        ];
        for (vt, cim) in attempts {
            let v = if vt == VT_UI4 {
                VARIANT::ui4(value)
            } else {
                VARIANT::i4(value as i32)
            };
            let hr = unsafe {
                let table = self.vtbl();
                (table.put)(
                    self.as_raw(),
                    wname.as_ptr(),
                    0,
                    &v as *const VARIANT,
                    cim,
                )
            };
            trace(&format!(
                "wmi: Put {name} value={value} vt={vt} cim={cim} hr={hr:#010X}"
            ));
            if succeeded(hr) {
                return true;
            }
        }
        false
    }

    /// Enumerate property names (used for in-parameter discovery).
    pub fn property_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        unsafe {
            let vt = self.vtbl();
            if failed((vt.begin_enumeration)(self.as_raw(), 0)) {
                return names;
            }
            loop {
                let mut name: *mut u16 = ptr::null_mut();
                let mut v = VARIANT::empty();
                let mut ty: i32 = 0;
                let mut flavor: i32 = 0;
                let hr = (vt.next)(
                    self.as_raw(),
                    0,
                    &mut name as *mut *mut u16,
                    &mut v as *mut VARIANT,
                    &mut ty as *mut i32,
                    &mut flavor as *mut i32,
                );
                if failed(hr) || name.is_null() {
                    break;
                }
                let b = Bstr::from_ptr(name);
                let s = b.to_string();
                ffi::VariantClear(&mut v);
                if !s.is_empty() && !s.starts_with("__") {
                    names.push(s);
                }
            }
            (vt.end_enumeration)(self.as_raw());
        }
        names
    }

    /// Enumerate properties together with their CIM types.
    pub fn property_types(&self) -> Vec<(String, i32)> {
        let mut out = Vec::new();
        unsafe {
            let vt = self.vtbl();
            if failed((vt.begin_enumeration)(self.as_raw(), 0)) {
                return out;
            }
            loop {
                let mut name: *mut u16 = ptr::null_mut();
                let mut v = VARIANT::empty();
                let mut ty: i32 = 0;
                let mut flavor: i32 = 0;
                let hr = (vt.next)(
                    self.as_raw(),
                    0,
                    &mut name as *mut *mut u16,
                    &mut v as *mut VARIANT,
                    &mut ty as *mut i32,
                    &mut flavor as *mut i32,
                );
                if failed(hr) || name.is_null() {
                    break;
                }
                let b = Bstr::from_ptr(name);
                let s = b.to_string();
                ffi::VariantClear(&mut v);
                if !s.is_empty() {
                    out.push((s, ty));
                }
            }
            (vt.end_enumeration)(self.as_raw());
        }
        out
    }

    /// Fetch a method's in/out signature classes.
    pub fn get_method(
        &self,
        name: &str,
    ) -> Option<(Com<IWbemClassObject>, Option<Com<IWbemClassObject>>)> {
        trace(&format!("wmi: GetMethod {name}"));
        let wname = com::wide(name);
        let mut in_raw: *mut c_void = ptr::null_mut();
        let mut out_raw: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.get_method)(
                self.as_raw(),
                wname.as_ptr(),
                0,
                &mut in_raw as *mut *mut c_void,
                &mut out_raw as *mut *mut c_void,
            )
        };
        if failed(hr) {
            trace(&format!("wmi: GetMethod {name} failed {hr:#010X}"));
            return None;
        }
        trace(&format!("wmi: GetMethod {name} ok"));
        let in_sig = unsafe { Com::<IWbemClassObject>::from_raw(in_raw) };
        let out_sig = unsafe { Com::<IWbemClassObject>::from_raw(out_raw) };
        in_sig.map(|s| (s, out_sig))
    }

    pub fn spawn_instance(&self) -> Option<Com<IWbemClassObject>> {
        let mut raw: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.spawn_instance)(self.as_raw(), 0, &mut raw as *mut *mut c_void)
        };
        if failed(hr) {
            return None;
        }
        unsafe { Com::<IWbemClassObject>::from_raw(raw) }
    }
}

impl Com<IWbemServices> {
    pub fn exec_method(
        &self,
        object_path: &str,
        method: &str,
        in_params: &Com<IWbemClassObject>,
    ) -> Result<Com<IWbemClassObject>, String> {
        let path = Bstr::from_str(object_path);
        let name = Bstr::from_str(method);
        let mut out_raw: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.exec_method)(
                self.as_raw(),
                path.as_ptr(),
                name.as_ptr(),
                0,
                ptr::null_mut(),
                in_params.as_raw(),
                &mut out_raw as *mut *mut c_void,
                ptr::null_mut(),
            )
        };
        if failed(hr) {
            return Err(format!("{method} failed: {}", hex(hr)));
        }
        unsafe { Com::<IWbemClassObject>::from_raw(out_raw) }
            .ok_or_else(|| format!("{method} returned null out-params"))
    }
}

/// Create an empty variant and immediately clear it (helper for callers).
pub fn clear_variant(v: &mut VARIANT) {
    unsafe {
        ffi::VariantClear(v);
    }
}
