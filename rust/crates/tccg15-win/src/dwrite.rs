//! DirectWrite bindings (factory + text format). We only need single-line
//! labels and numbers, so the text-layout interface is deliberately omitted.

#![allow(non_snake_case, dead_code)]

use crate::com::{Com, ComInterface};
use crate::ffi;
use crate::types::*;
use core::ffi::c_void;
use core::ptr;

type P = *mut c_void;
type F = f32;

pub const DWRITE_FACTORY_TYPE_SHARED: u32 = 0;
pub const DWRITE_FACTORY_TYPE_ISOLATED: u32 = 1;

pub const DWRITE_FONT_WEIGHT_LIGHT: u32 = 300;
pub const DWRITE_FONT_WEIGHT_NORMAL: u32 = 400;
pub const DWRITE_FONT_WEIGHT_MEDIUM: u32 = 500;
pub const DWRITE_FONT_WEIGHT_SEMI_BOLD: u32 = 600;
pub const DWRITE_FONT_WEIGHT_BOLD: u32 = 700;

pub const DWRITE_FONT_STYLE_NORMAL: u32 = 0;
pub const DWRITE_FONT_STRETCH_NORMAL: u32 = 5;

pub const DWRITE_TEXT_ALIGNMENT_LEADING: u32 = 0;
pub const DWRITE_TEXT_ALIGNMENT_TRAILING: u32 = 1;
pub const DWRITE_TEXT_ALIGNMENT_CENTER: u32 = 2;

pub const DWRITE_PARAGRAPH_ALIGNMENT_NEAR: u32 = 0;
pub const DWRITE_PARAGRAPH_ALIGNMENT_FAR: u32 = 1;
pub const DWRITE_PARAGRAPH_ALIGNMENT_CENTER: u32 = 2;

pub const DWRITE_WORD_WRAPPING_WRAP: u32 = 0;
pub const DWRITE_WORD_WRAPPING_NO_WRAP: u32 = 1;

pub const DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM: u32 = 0;

pub const DWRITE_MEASURING_MODE_NATURAL: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DWRITE_TRIMMING {
    pub granularity: u32,
    pub delimiter: u32,
    pub delimiter_count: u32,
}

// ---------------------------------------------------------------------------
// IDWriteFactory (IUnknown + 21 methods)
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct IDWriteFactoryVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub get_system_font_collection: usize,
    pub create_custom_font_collection: usize,
    pub register_font_collection_loader: usize,
    pub unregister_font_collection_loader: usize,
    pub create_font_file_reference: usize,
    pub create_custom_font_file_reference: usize,
    pub create_font_face: usize,
    pub create_rendering_params: usize,
    pub create_monitor_rendering_params: usize,
    pub create_custom_rendering_params: usize,
    pub register_font_file_loader: usize,
    pub unregister_font_file_loader: usize,
    pub create_text_format: unsafe extern "system" fn(
        P,
        *const u16,
        P,
        u32,
        u32,
        u32,
        F,
        *const u16,
        *mut P,
    ) -> HRESULT,
    pub create_typography: usize,
    pub get_gdi_interop: usize,
    pub create_text_layout: usize,
    pub create_gdi_compatible_text_layout: usize,
    pub create_ellipsis_trimming_sign: usize,
    pub create_text_analyzer: usize,
    pub create_number_substitution: usize,
    pub create_glyph_run_analysis: usize,
}

const _: () = assert!(core::mem::size_of::<IDWriteFactoryVtbl>() == (3 + 21) * 8);

unsafe impl ComInterface for IDWriteFactory {
    type Vtbl = IDWriteFactoryVtbl;
    const IID: GUID = guid!(0xb859_ee5a, 0xd838, 0x4b5b, 0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48);
}

#[repr(C)]
pub struct IDWriteFactory {
    vtbl: *const IDWriteFactoryVtbl,
}

impl Com<IDWriteFactory> {
    pub fn create_text_format(
        &self,
        family: &str,
        weight: u32,
        size: f32,
    ) -> Result<Com<IDWriteTextFormat>, HRESULT> {
        let family_w = crate::com::wide(family);
        let locale_w = crate::com::wide("zh-CN");
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_text_format)(
                self.as_raw(),
                family_w.as_ptr(),
                ptr::null_mut(),
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                locale_w.as_ptr(),
                &mut out as *mut *mut c_void,
            )
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<IDWriteTextFormat>::from_raw(out) }.ok_or(E_POINTER)
    }
}

pub fn create_factory() -> Result<Com<IDWriteFactory>, HRESULT> {
    let mut out: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        ffi::DWriteCreateFactory(
            DWRITE_FACTORY_TYPE_SHARED,
            &<IDWriteFactory as ComInterface>::IID as *const GUID,
            &mut out as *mut *mut c_void,
        )
    };
    if failed(hr) {
        return Err(hr);
    }
    unsafe { Com::<IDWriteFactory>::from_raw(out) }.ok_or(E_POINTER)
}

// ---------------------------------------------------------------------------
// IDWriteTextFormat (IUnknown + 25 methods)
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct IDWriteTextFormatVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub set_text_alignment: unsafe extern "system" fn(P, u32) -> HRESULT,
    pub set_paragraph_alignment: unsafe extern "system" fn(P, u32) -> HRESULT,
    pub set_word_wrapping: unsafe extern "system" fn(P, u32) -> HRESULT,
    pub set_reading_direction: unsafe extern "system" fn(P, u32) -> HRESULT,
    pub set_flow_direction: unsafe extern "system" fn(P, u32) -> HRESULT,
    pub set_incremental_tab_stop: unsafe extern "system" fn(P, F) -> HRESULT,
    pub set_trimming: unsafe extern "system" fn(P, *const DWRITE_TRIMMING, P) -> HRESULT,
    pub set_line_spacing: unsafe extern "system" fn(P, u32, F, F) -> HRESULT,
    pub get_text_alignment: unsafe extern "system" fn(P) -> u32,
    pub get_paragraph_alignment: unsafe extern "system" fn(P) -> u32,
    pub get_word_wrapping: unsafe extern "system" fn(P) -> u32,
    pub get_reading_direction: unsafe extern "system" fn(P) -> u32,
    pub get_flow_direction: unsafe extern "system" fn(P) -> u32,
    pub get_incremental_tab_stop: unsafe extern "system" fn(P) -> F,
    pub get_trimming: unsafe extern "system" fn(P, *mut DWRITE_TRIMMING, *mut P) -> HRESULT,
    pub get_line_spacing: unsafe extern "system" fn(P, *mut u32, *mut F, *mut F) -> HRESULT,
    pub get_font_collection: unsafe extern "system" fn(P, *mut P),
    pub get_font_family_name_length: unsafe extern "system" fn(P) -> u32,
    pub get_font_family_name: unsafe extern "system" fn(P, *mut u16, u32) -> HRESULT,
    pub get_font_weight: unsafe extern "system" fn(P) -> u32,
    pub get_font_style: unsafe extern "system" fn(P) -> u32,
    pub get_font_stretch: unsafe extern "system" fn(P) -> u32,
    pub get_font_size: unsafe extern "system" fn(P) -> F,
    pub get_locale_name_length: unsafe extern "system" fn(P) -> u32,
    pub get_locale_name: unsafe extern "system" fn(P, *mut u16, u32) -> HRESULT,
}

const _: () = assert!(core::mem::size_of::<IDWriteTextFormatVtbl>() == (3 + 25) * 8);

unsafe impl ComInterface for IDWriteTextFormat {
    type Vtbl = IDWriteTextFormatVtbl;
    const IID: GUID = guid!(0x9c90_6818, 0x31d7, 0x4fd3, 0xa1, 0x51, 0x7c, 0x5e, 0x22, 0x5d, 0xb5, 0x5a);
}

#[repr(C)]
pub struct IDWriteTextFormat {
    vtbl: *const IDWriteTextFormatVtbl,
}

impl Com<IDWriteTextFormat> {
    pub fn set_text_alignment(&self, alignment: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_text_alignment)(self.as_raw(), alignment);
        }
    }
    pub fn set_paragraph_alignment(&self, alignment: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_paragraph_alignment)(self.as_raw(), alignment);
        }
    }
    pub fn set_word_wrapping(&self, wrapping: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_word_wrapping)(self.as_raw(), wrapping);
        }
    }
    pub fn set_flow_direction(&self, direction: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_flow_direction)(self.as_raw(), direction);
        }
    }
    pub fn font_size(&self) -> f32 {
        unsafe {
            let vt = self.vtbl();
            (vt.get_font_size)(self.as_raw())
        }
    }
}
