//! Direct2D 1.0 bindings (factory, render targets, brushes, geometry, text).
//!
//! Vtable layouts are transcribed from `d2d1.h`.  Unused slots keep their
//! pointer-sized placeholders so the layout stays exact.

#![allow(non_snake_case, dead_code)]

use crate::com::{Com, ComInterface};
use crate::dwrite::IDWriteTextFormat;
use crate::ffi;
use crate::types::*;
use core::ffi::c_void;
use core::ptr;

type P = *mut c_void;
type F = f32;

// ---------------------------------------------------------------------------
// Public data structures
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_POINT_2F {
    pub x: F,
    pub y: F,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_RECT_F {
    pub left: F,
    pub top: F,
    pub right: F,
    pub bottom: F,
}

impl D2D1_RECT_F {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
    pub fn width(&self) -> f32 {
        self.right - self.left
    }
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
    pub fn inflate(&self, dx: f32, dy: f32) -> Self {
        Self::new(
            self.left - dx,
            self.top - dy,
            self.right + dx,
            self.bottom + dy,
        )
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_COLOR_F {
    pub r: F,
    pub g: F,
    pub b: F,
    pub a: F,
}

impl D2D1_COLOR_F {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
    pub fn from_rgb(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
            g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
            b: (rgb & 0xFF) as f32 / 255.0,
            a: 1.0,
        }
    }
    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_SIZE_U {
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_SIZE_F {
    pub width: F,
    pub height: F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_ROUNDED_RECT {
    pub rect: D2D1_RECT_F,
    pub radius_x: F,
    pub radius_y: F,
}

impl D2D1_ROUNDED_RECT {
    pub fn new(rect: D2D1_RECT_F, radius: f32) -> Self {
        Self {
            rect,
            radius_x: radius,
            radius_y: radius,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_ELLIPSE {
    pub point: D2D1_POINT_2F,
    pub radius_x: F,
    pub radius_y: F,
}

impl D2D1_ELLIPSE {
    pub fn new(cx: f32, cy: f32, rx: f32, ry: f32) -> Self {
        Self {
            point: D2D1_POINT_2F { x: cx, y: cy },
            radius_x: rx,
            radius_y: ry,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct D2D1_MATRIX_3X2_F {
    pub m11: F,
    pub m12: F,
    pub m21: F,
    pub m22: F,
    pub dx: F,
    pub dy: F,
}

impl D2D1_MATRIX_3X2_F {
    pub const IDENTITY: Self = Self {
        m11: 1.0,
        m12: 0.0,
        m21: 0.0,
        m22: 1.0,
        dx: 0.0,
        dy: 0.0,
    };
    pub fn translation(dx: f32, dy: f32) -> Self {
        Self {
            m11: 1.0,
            m12: 0.0,
            m21: 0.0,
            m22: 1.0,
            dx,
            dy,
        }
    }
    pub fn scale(sx: f32, sy: f32) -> Self {
        Self {
            m11: sx,
            m12: 0.0,
            m21: 0.0,
            m22: sy,
            dx: 0.0,
            dy: 0.0,
        }
    }
    pub fn rotation(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self {
            m11: c,
            m12: s,
            m21: -s,
            m22: c,
            dx: 0.0,
            dy: 0.0,
        }
    }
    pub fn then(&self, other: &Self) -> Self {
        // self * other
        Self {
            m11: self.m11 * other.m11 + self.m12 * other.m21,
            m12: self.m11 * other.m12 + self.m12 * other.m22,
            m21: self.m21 * other.m11 + self.m22 * other.m21,
            m22: self.m21 * other.m12 + self.m22 * other.m22,
            dx: self.dx * other.m11 + self.dy * other.m21 + other.dx,
            dy: self.dx * other.m12 + self.dy * other.m22 + other.dy,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_PIXEL_FORMAT {
    pub format: u32,
    pub alpha_mode: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_RENDER_TARGET_PROPERTIES {
    pub type_: u32,
    pub pixel_format: D2D1_PIXEL_FORMAT,
    pub dpi_x: F,
    pub dpi_y: F,
    pub usage: u32,
    pub min_level: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_HWND_RENDER_TARGET_PROPERTIES {
    pub hwnd: HWND,
    pub pixel_size: D2D1_SIZE_U,
    pub present_options: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_BRUSH_PROPERTIES {
    pub opacity: F,
    pub transform: D2D1_MATRIX_3X2_F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_GRADIENT_STOP {
    pub position: F,
    pub color: D2D1_COLOR_F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
    pub start_point: D2D1_POINT_2F,
    pub end_point: D2D1_POINT_2F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
    pub center: D2D1_POINT_2F,
    pub gradient_origin_offset: D2D1_POINT_2F,
    pub radius_x: F,
    pub radius_y: F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_STROKE_STYLE_PROPERTIES {
    pub start_cap: u32,
    pub end_cap: u32,
    pub dash_cap: u32,
    pub line_join: u32,
    pub miter_limit: F,
    pub dash_style: u32,
    pub dash_offset: F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_BEZIER_SEGMENT {
    pub point1: D2D1_POINT_2F,
    pub point2: D2D1_POINT_2F,
    pub point3: D2D1_POINT_2F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_QUADRATIC_BEZIER_SEGMENT {
    pub point1: D2D1_POINT_2F,
    pub point2: D2D1_POINT_2F,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct D2D1_ARC_SEGMENT {
    pub point: D2D1_POINT_2F,
    pub size: D2D1_SIZE_F,
    pub rotation_angle: F,
    pub sweep_direction: u32,
    pub arc_size: u32,
}

// Constants
pub const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
pub const D2D1_ALPHA_MODE_UNKNOWN: u32 = 0;
pub const D2D1_ALPHA_MODE_PREMULTIPLIED: u32 = 1;
pub const D2D1_ALPHA_MODE_IGNORE: u32 = 3;

pub const D2D1_RENDER_TARGET_TYPE_DEFAULT: u32 = 0;
pub const D2D1_RENDER_TARGET_TYPE_HARDWARE: u32 = 1;
pub const D2D1_RENDER_TARGET_USAGE_NONE: u32 = 0;
pub const D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE: u32 = 2;
pub const D2D1_FEATURE_LEVEL_DEFAULT: u32 = 0;
pub const D2D1_PRESENT_OPTIONS_NONE: u32 = 0;

pub const D2D1_FACTORY_TYPE_SINGLE_THREADED: u32 = 0;

pub const D2D1_ANTIALIAS_MODE_PER_PRIMITIVE: u32 = 0;
pub const D2D1_ANTIALIAS_MODE_ALIASED: u32 = 1;
pub const D2D1_TEXT_ANTIALIAS_MODE_DEFAULT: u32 = 0;
pub const D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE: u32 = 1;
pub const D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE: u32 = 2;
pub const D2D1_TEXT_ANTIALIAS_MODE_ALIASED: u32 = 3;

pub const D2D1_CAP_STYLE_FLAT: u32 = 0;
pub const D2D1_CAP_STYLE_SQUARE: u32 = 1;
pub const D2D1_CAP_STYLE_ROUND: u32 = 2;
pub const D2D1_LINE_JOIN_MITER: u32 = 0;
pub const D2D1_LINE_JOIN_ROUND: u32 = 2;
pub const D2D1_DASH_STYLE_SOLID: u32 = 0;
pub const D2D1_DASH_STYLE_DASH: u32 = 1;
pub const D2D1_DASH_STYLE_DOT: u32 = 2;

pub const D2D1_FILL_MODE_ALTERNATE: u32 = 0;
pub const D2D1_FILL_MODE_WINDING: u32 = 1;
pub const D2D1_PATH_SEGMENT_NONE: u32 = 0;
pub const D2D1_FIGURE_BEGIN_FILLED: u32 = 0;
pub const D2D1_FIGURE_BEGIN_HOLLOW: u32 = 1;
pub const D2D1_FIGURE_END_OPEN: u32 = 0;
pub const D2D1_FIGURE_END_CLOSED: u32 = 1;
pub const D2D1_SWEEP_DIRECTION_CLOCKWISE: u32 = 0;
pub const D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE: u32 = 1;
pub const D2D1_ARC_SIZE_SMALL: u32 = 0;
pub const D2D1_ARC_SIZE_LARGE: u32 = 1;

pub const D2D1_DRAW_TEXT_OPTIONS_NONE: u32 = 0;
pub const D2D1_DRAW_TEXT_OPTIONS_NO_SNAP: u32 = 1;

pub const D2D1_GAMMA_2_2: u32 = 0;
pub const D2D1_EXTEND_MODE_CLAMP: u32 = 0;

// ---------------------------------------------------------------------------
// ID2D1Resource
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct ID2D1ResourceVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub get_factory: unsafe extern "system" fn(P, *mut P),
}

unsafe impl ComInterface for ID2D1Resource {
    type Vtbl = ID2D1ResourceVtbl;
    const IID: GUID = guid!(0x2cd9_0691, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1Resource {
    vtbl: *const ID2D1ResourceVtbl,
}

// ---------------------------------------------------------------------------
// ID2D1Factory
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct ID2D1FactoryVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub reload_system_metrics: unsafe extern "system" fn(P) -> HRESULT,
    pub get_desktop_dpi: unsafe extern "system" fn(P, *mut F, *mut F),
    pub create_rectangle_geometry: unsafe extern "system" fn(P, *const D2D1_RECT_F, *mut P) -> HRESULT,
    pub create_rounded_rectangle_geometry:
        unsafe extern "system" fn(P, *const D2D1_ROUNDED_RECT, *mut P) -> HRESULT,
    pub create_ellipse_geometry: unsafe extern "system" fn(P, *const D2D1_ELLIPSE, *mut P) -> HRESULT,
    pub create_geometry_group: usize,
    pub create_transformed_geometry: usize,
    pub create_path_geometry: unsafe extern "system" fn(P, *mut P) -> HRESULT,
    pub create_stroke_style:
        unsafe extern "system" fn(P, *const D2D1_STROKE_STYLE_PROPERTIES, *const F, u32, *mut P)
            -> HRESULT,
    pub create_drawing_state_block: usize,
    pub create_wic_bitmap_render_target: usize,
    pub create_hwnd_render_target: unsafe extern "system" fn(
        P,
        *const D2D1_RENDER_TARGET_PROPERTIES,
        *const D2D1_HWND_RENDER_TARGET_PROPERTIES,
        *mut P,
    ) -> HRESULT,
    pub create_dxgi_surface_render_target: usize,
    pub create_dc_render_target:
        unsafe extern "system" fn(P, *const D2D1_RENDER_TARGET_PROPERTIES, *mut P) -> HRESULT,
}

unsafe impl ComInterface for ID2D1Factory {
    type Vtbl = ID2D1FactoryVtbl;
    const IID: GUID = guid!(0x0615_2247, 0x6f50, 0x465a, 0x92, 0x45, 0x11, 0x8b, 0xfd, 0x3b, 0x60, 0x07);
}

#[repr(C)]
pub struct ID2D1Factory {
    vtbl: *const ID2D1FactoryVtbl,
}

impl Com<ID2D1Factory> {
    pub fn create_hwnd_render_target(
        &self,
        hwnd: HWND,
        width: u32,
        height: u32,
    ) -> Result<Com<ID2D1HwndRenderTarget>, HRESULT> {
        let rt = D2D1_RENDER_TARGET_PROPERTIES {
            type_: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixel_format: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alpha_mode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpi_x: 0.0,
            dpi_y: 0.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            min_level: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hw = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixel_size: D2D1_SIZE_U { width, height },
            present_options: D2D1_PRESENT_OPTIONS_NONE,
        };
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_hwnd_render_target)(
                self.as_raw(),
                &rt as *const _,
                &hw as *const _,
                &mut out as *mut *mut c_void,
            )
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1HwndRenderTarget>::from_raw(out) }.ok_or(E_POINTER)
    }

    pub fn create_dc_render_target(
        &self,
        dpi: f32,
        premultiplied: bool,
    ) -> Result<Com<ID2D1DCRenderTarget>, HRESULT> {
        let rt = D2D1_RENDER_TARGET_PROPERTIES {
            type_: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixel_format: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alpha_mode: if premultiplied {
                    D2D1_ALPHA_MODE_PREMULTIPLIED
                } else {
                    D2D1_ALPHA_MODE_IGNORE
                },
            },
            dpi_x: dpi,
            dpi_y: dpi,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            min_level: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_dc_render_target)(self.as_raw(), &rt as *const _, &mut out as *mut *mut c_void)
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1DCRenderTarget>::from_raw(out) }.ok_or(E_POINTER)
    }

    pub fn create_path_geometry(&self) -> Result<Com<ID2D1PathGeometry>, HRESULT> {
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_path_geometry)(self.as_raw(), &mut out as *mut *mut c_void)
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1PathGeometry>::from_raw(out) }.ok_or(E_POINTER)
    }

    pub fn create_stroke_style(
        &self,
        props: &D2D1_STROKE_STYLE_PROPERTIES,
        dashes: &[f32],
    ) -> Result<Com<ID2D1StrokeStyle>, HRESULT> {
        let mut out: *mut c_void = ptr::null_mut();
        let dashes_ptr = if dashes.is_empty() {
            ptr::null()
        } else {
            dashes.as_ptr()
        };
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_stroke_style)(
                self.as_raw(),
                props as *const _,
                dashes_ptr,
                dashes.len() as u32,
                &mut out as *mut *mut c_void,
            )
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1StrokeStyle>::from_raw(out) }.ok_or(E_POINTER)
    }
}

/// Create the Direct2D factory (single-threaded; all drawing is on the UI thread).
pub fn create_factory() -> Result<Com<ID2D1Factory>, HRESULT> {
    let mut out: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        ffi::D2D1CreateFactory(
            D2D1_FACTORY_TYPE_SINGLE_THREADED,
            &<ID2D1Factory as ComInterface>::IID as *const GUID,
            ptr::null(),
            &mut out as *mut *mut c_void,
        )
    };
    if failed(hr) {
        return Err(hr);
    }
    unsafe { Com::<ID2D1Factory>::from_raw(out) }.ok_or(E_POINTER)
}

// ---------------------------------------------------------------------------
// ID2D1RenderTarget (IUnknown + GetFactory + 53 methods)
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct ID2D1RenderTargetVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub get_factory: unsafe extern "system" fn(P, *mut P),

    pub create_bitmap: usize,
    pub create_bitmap_from_wic_bitmap: usize,
    pub create_shared_bitmap: usize,
    pub create_bitmap_brush: usize,

    pub create_solid_color_brush:
        unsafe extern "system" fn(P, *const D2D1_COLOR_F, *const D2D1_BRUSH_PROPERTIES, *mut P)
            -> HRESULT,
    pub create_gradient_stop_collection:
        unsafe extern "system" fn(P, *const D2D1_GRADIENT_STOP, u32, u32, u32, *mut P) -> HRESULT,
    pub create_linear_gradient_brush: unsafe extern "system" fn(
        P,
        *const D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
        *const D2D1_BRUSH_PROPERTIES,
        P,
        *mut P,
    ) -> HRESULT,
    pub create_radial_gradient_brush: unsafe extern "system" fn(
        P,
        *const D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
        *const D2D1_BRUSH_PROPERTIES,
        P,
        *mut P,
    ) -> HRESULT,
    pub create_compatible_render_target: usize,
    pub create_layer: usize,
    pub create_mesh: usize,

    pub draw_line: unsafe extern "system" fn(
        P,
        D2D1_POINT_2F,
        D2D1_POINT_2F,
        P,
        F,
        P,
    ),
    pub draw_rectangle: unsafe extern "system" fn(P, *const D2D1_RECT_F, P, F, P),
    pub fill_rectangle: unsafe extern "system" fn(P, *const D2D1_RECT_F, P),
    pub draw_rounded_rectangle: unsafe extern "system" fn(P, *const D2D1_ROUNDED_RECT, P, F, P),
    pub fill_rounded_rectangle: unsafe extern "system" fn(P, *const D2D1_ROUNDED_RECT, P),
    pub draw_ellipse: unsafe extern "system" fn(P, *const D2D1_ELLIPSE, P, F, P),
    pub fill_ellipse: unsafe extern "system" fn(P, *const D2D1_ELLIPSE, P),
    pub draw_geometry: unsafe extern "system" fn(P, P, P, F, P),
    pub fill_geometry: unsafe extern "system" fn(P, P, P, P),
    pub fill_mesh: usize,
    pub fill_opacity_mask: usize,
    pub draw_bitmap: usize,
    pub draw_text: unsafe extern "system" fn(P, *const u16, u32, P, *const D2D1_RECT_F, P, u32, u32),
    pub draw_text_layout: usize,
    pub draw_glyph_run: usize,
    pub set_transform: unsafe extern "system" fn(P, *const D2D1_MATRIX_3X2_F),
    pub get_transform: unsafe extern "system" fn(P, *mut D2D1_MATRIX_3X2_F),
    pub set_antialias_mode: unsafe extern "system" fn(P, u32),
    pub get_antialias_mode: unsafe extern "system" fn(P) -> u32,
    pub set_text_antialias_mode: unsafe extern "system" fn(P, u32),
    pub get_text_antialias_mode: unsafe extern "system" fn(P) -> u32,
    pub set_text_rendering_params: unsafe extern "system" fn(P, P),
    pub get_text_rendering_params: unsafe extern "system" fn(P, *mut P),
    pub set_tags: unsafe extern "system" fn(P, u64, u64),
    pub get_tags: unsafe extern "system" fn(P, *mut u64, *mut u64),
    pub push_layer: usize,
    pub pop_layer: unsafe extern "system" fn(P),
    pub flush: unsafe extern "system" fn(P, *mut u64, *mut u64) -> HRESULT,
    pub save_drawing_state: usize,
    pub restore_drawing_state: usize,
    pub push_axis_aligned_clip: unsafe extern "system" fn(P, *const D2D1_RECT_F, u32),
    pub pop_axis_aligned_clip: unsafe extern "system" fn(P),
    pub clear: unsafe extern "system" fn(P, *const D2D1_COLOR_F),
    pub begin_draw: unsafe extern "system" fn(P),
    pub end_draw: unsafe extern "system" fn(P, *mut u64, *mut u64) -> HRESULT,
    pub get_pixel_format: unsafe extern "system" fn(P, *mut D2D1_PIXEL_FORMAT),
    pub set_dpi: unsafe extern "system" fn(P, F, F),
    pub get_dpi: unsafe extern "system" fn(P, *mut F, *mut F),
    pub get_size: unsafe extern "system" fn(P, *mut D2D1_SIZE_F),
    pub get_pixel_size: unsafe extern "system" fn(P, *mut D2D1_SIZE_U),
    pub get_maximum_bitmap_size: unsafe extern "system" fn(P) -> u32,
    pub is_supported: unsafe extern "system" fn(P, *const D2D1_RENDER_TARGET_PROPERTIES) -> BOOL,
}

const _: () = assert!(core::mem::size_of::<ID2D1RenderTargetVtbl>() == 57 * 8);

unsafe impl ComInterface for ID2D1RenderTarget {
    type Vtbl = ID2D1RenderTargetVtbl;
    const IID: GUID = guid!(0x2cd9_0694, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1RenderTarget {
    vtbl: *const ID2D1RenderTargetVtbl,
}

#[repr(C)]
pub struct ID2D1HwndRenderTargetVtbl {
    pub base: ID2D1RenderTargetVtbl,
    pub check_window_state: unsafe extern "system" fn(P) -> u32,
    pub resize: unsafe extern "system" fn(P, *const D2D1_SIZE_U) -> HRESULT,
    pub get_hwnd: unsafe extern "system" fn(P) -> HWND,
}

unsafe impl ComInterface for ID2D1HwndRenderTarget {
    type Vtbl = ID2D1HwndRenderTargetVtbl;
    const IID: GUID = guid!(0x2cd9_0698, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1HwndRenderTarget {
    vtbl: *const ID2D1HwndRenderTargetVtbl,
}

#[repr(C)]
pub struct ID2D1DCRenderTargetVtbl {
    pub base: ID2D1RenderTargetVtbl,
    pub bind_dc: unsafe extern "system" fn(P, HDC, *const RECT) -> HRESULT,
}

unsafe impl ComInterface for ID2D1DCRenderTarget {
    type Vtbl = ID2D1DCRenderTargetVtbl;
    const IID: GUID = guid!(0x1c51_bc64, 0xde61, 0x46fd, 0x98, 0x99, 0x63, 0xa5, 0xd8, 0xf0, 0x39, 0x50);
}

#[repr(C)]
pub struct ID2D1DCRenderTarget {
    vtbl: *const ID2D1DCRenderTargetVtbl,
}

impl Com<ID2D1HwndRenderTarget> {
    pub fn resize(&self, width: u32, height: u32) -> Result<(), HRESULT> {
        let size = D2D1_SIZE_U { width, height };
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.resize)(self.as_raw(), &size as *const _)
        };
        if failed(hr) {
            Err(hr)
        } else {
            Ok(())
        }
    }
    pub fn hwnd(&self) -> HWND {
        unsafe {
            let vt = self.vtbl();
            (vt.get_hwnd)(self.as_raw())
        }
    }
}

impl Com<ID2D1DCRenderTarget> {
    pub fn bind_dc(&self, hdc: HDC, rect: &RECT) -> Result<(), HRESULT> {
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.bind_dc)(self.as_raw(), hdc, rect as *const RECT)
        };
        if failed(hr) {
            Err(hr)
        } else {
            Ok(())
        }
    }
}

impl Com<ID2D1RenderTarget> {
    pub fn begin_draw(&self) {
        unsafe {
            let vt = self.vtbl();
            (vt.begin_draw)(self.as_raw());
        }
    }

    pub fn end_draw(&self) -> HRESULT {
        unsafe {
            let vt = self.vtbl();
            (vt.end_draw)(self.as_raw(), ptr::null_mut(), ptr::null_mut())
        }
    }

    pub fn set_dpi(&self, dpi: f32) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_dpi)(self.as_raw(), dpi, dpi);
        }
    }

    pub fn set_antialias_mode(&self, mode: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_antialias_mode)(self.as_raw(), mode);
        }
    }

    pub fn set_text_antialias_mode(&self, mode: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_text_antialias_mode)(self.as_raw(), mode);
        }
    }

    pub fn clear(&self, color: &D2D1_COLOR_F) {
        unsafe {
            let vt = self.vtbl();
            (vt.clear)(self.as_raw(), color as *const _);
        }
    }

    pub fn set_transform(&self, m: &D2D1_MATRIX_3X2_F) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_transform)(self.as_raw(), m as *const _);
        }
    }

    pub fn create_solid_brush(
        &self,
        color: D2D1_COLOR_F,
    ) -> Result<Com<ID2D1SolidColorBrush>, HRESULT> {
        let props = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: D2D1_MATRIX_3X2_F::IDENTITY,
        };
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_solid_color_brush)(
                self.as_raw(),
                &color as *const _,
                &props as *const _,
                &mut out as *mut *mut c_void,
            )
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1SolidColorBrush>::from_raw(out) }.ok_or(E_POINTER)
    }

    pub fn create_linear_gradient_brush(
        &self,
        start: D2D1_POINT_2F,
        end: D2D1_POINT_2F,
        stops: &[D2D1_GRADIENT_STOP],
    ) -> Result<Com<ID2D1LinearGradientBrush>, HRESULT> {
        if stops.len() < 2 {
            return Err(E_INVALIDARG);
        }
        let collection = self.create_gradient_stop_collection(stops)?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            start_point: start,
            end_point: end,
        };
        let brush_props = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: D2D1_MATRIX_3X2_F::IDENTITY,
        };
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_linear_gradient_brush)(
                self.as_raw(),
                &props as *const _,
                &brush_props as *const _,
                collection.as_raw(),
                &mut out as *mut *mut c_void,
            )
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1LinearGradientBrush>::from_raw(out) }.ok_or(E_POINTER)
    }

    pub fn create_radial_gradient_brush(
        &self,
        center: D2D1_POINT_2F,
        radius: f32,
        stops: &[D2D1_GRADIENT_STOP],
    ) -> Result<Com<ID2D1RadialGradientBrush>, HRESULT> {
        if stops.len() < 2 {
            return Err(E_INVALIDARG);
        }
        let collection = self.create_gradient_stop_collection(stops)?;
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center,
            gradient_origin_offset: D2D1_POINT_2F { x: 0.0, y: 0.0 },
            radius_x: radius,
            radius_y: radius,
        };
        let brush_props = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: D2D1_MATRIX_3X2_F::IDENTITY,
        };
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_radial_gradient_brush)(
                self.as_raw(),
                &props as *const _,
                &brush_props as *const _,
                collection.as_raw(),
                &mut out as *mut *mut c_void,
            )
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1RadialGradientBrush>::from_raw(out) }.ok_or(E_POINTER)
    }

    fn create_gradient_stop_collection(
        &self,
        stops: &[D2D1_GRADIENT_STOP],
    ) -> Result<Com<ID2D1GradientStopCollection>, HRESULT> {
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.create_gradient_stop_collection)(
                self.as_raw(),
                stops.as_ptr(),
                stops.len() as u32,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
                &mut out as *mut *mut c_void,
            )
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1GradientStopCollection>::from_raw(out) }.ok_or(E_POINTER)
    }

    pub fn clear_color(&self, color: D2D1_COLOR_F) {
        self.clear(&color);
    }

    pub fn draw_line(&self, a: D2D1_POINT_2F, b: D2D1_POINT_2F, brush: &Brush, width: f32) {
        unsafe {
            let vt = self.vtbl();
            (vt.draw_line)(
                self.as_raw(),
                a,
                b,
                brush.raw(),
                width,
                ptr::null_mut(),
            );
        }
    }

    pub fn draw_rect(&self, rect: &D2D1_RECT_F, brush: &Brush, width: f32) {
        unsafe {
            let vt = self.vtbl();
            (vt.draw_rectangle)(
                self.as_raw(),
                rect as *const _,
                brush.raw(),
                width,
                ptr::null_mut(),
            );
        }
    }

    pub fn fill_rect(&self, rect: &D2D1_RECT_F, brush: &Brush) {
        unsafe {
            let vt = self.vtbl();
            (vt.fill_rectangle)(self.as_raw(), rect as *const _, brush.raw());
        }
    }

    pub fn draw_rounded_rect(&self, rect: &D2D1_ROUNDED_RECT, brush: &Brush, width: f32) {
        unsafe {
            let vt = self.vtbl();
            (vt.draw_rounded_rectangle)(
                self.as_raw(),
                rect as *const _,
                brush.raw(),
                width,
                ptr::null_mut(),
            );
        }
    }

    pub fn fill_rounded_rect(&self, rect: &D2D1_ROUNDED_RECT, brush: &Brush) {
        unsafe {
            let vt = self.vtbl();
            (vt.fill_rounded_rectangle)(self.as_raw(), rect as *const _, brush.raw());
        }
    }

    pub fn fill_ellipse(&self, ellipse: &D2D1_ELLIPSE, brush: &Brush) {
        unsafe {
            let vt = self.vtbl();
            (vt.fill_ellipse)(self.as_raw(), ellipse as *const _, brush.raw());
        }
    }

    pub fn draw_ellipse(&self, ellipse: &D2D1_ELLIPSE, brush: &Brush, width: f32) {
        unsafe {
            let vt = self.vtbl();
            (vt.draw_ellipse)(
                self.as_raw(),
                ellipse as *const _,
                brush.raw(),
                width,
                ptr::null_mut(),
            );
        }
    }

    pub fn fill_geometry(&self, geometry: &Com<ID2D1PathGeometry>, brush: &Brush) {
        unsafe {
            let vt = self.vtbl();
            (vt.fill_geometry)(
                self.as_raw(),
                geometry.as_raw(),
                brush.raw(),
                ptr::null_mut(),
            );
        }
    }

    pub fn draw_geometry(
        &self,
        geometry: &Com<ID2D1PathGeometry>,
        brush: &Brush,
        width: f32,
        stroke: Option<&Com<ID2D1StrokeStyle>>,
    ) {
        unsafe {
            let vt = self.vtbl();
            (vt.draw_geometry)(
                self.as_raw(),
                geometry.as_raw(),
                brush.raw(),
                width,
                stroke.map(|s| s.as_raw()).unwrap_or(ptr::null_mut()),
            );
        }
    }

    pub fn push_clip(&self, rect: &D2D1_RECT_F) {
        unsafe {
            let vt = self.vtbl();
            (vt.push_axis_aligned_clip)(
                self.as_raw(),
                rect as *const _,
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            let vt = self.vtbl();
            (vt.pop_axis_aligned_clip)(self.as_raw());
        }
    }

    /// Draw UTF-16 text. `format` must be a `IDWriteTextFormat`.
    pub fn draw_text_utf16(
        &self,
        text: &[u16],
        format: &Com<IDWriteTextFormat>,
        rect: &D2D1_RECT_F,
        brush: &Brush,
    ) {
        unsafe {
            let vt = self.vtbl();
            (vt.draw_text)(
                self.as_raw(),
                text.as_ptr(),
                text.len() as u32,
                format.as_raw(),
                rect as *const _,
                brush.raw(),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                0,
            );
        }
    }

    pub fn size(&self) -> D2D1_SIZE_F {
        let mut s = D2D1_SIZE_F::default();
        unsafe {
            let vt = self.vtbl();
            (vt.get_size)(self.as_raw(), &mut s as *mut _);
        }
        s
    }
}

// ---------------------------------------------------------------------------
// Brushes
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct ID2D1BrushVtbl {
    pub base: ID2D1ResourceVtbl,
    pub set_opacity: unsafe extern "system" fn(P, F),
    pub set_transform: unsafe extern "system" fn(P, *const D2D1_MATRIX_3X2_F),
    pub get_opacity: unsafe extern "system" fn(P) -> F,
    pub get_transform: unsafe extern "system" fn(P, *mut D2D1_MATRIX_3X2_F),
}

#[repr(C)]
pub struct ID2D1Brush {
    vtbl: *const ID2D1BrushVtbl,
}

#[repr(C)]
pub struct ID2D1SolidColorBrushVtbl {
    pub base: ID2D1BrushVtbl,
    pub set_color: unsafe extern "system" fn(P, *const D2D1_COLOR_F),
    pub get_color: unsafe extern "system" fn(P, *mut D2D1_COLOR_F),
}

unsafe impl ComInterface for ID2D1SolidColorBrush {
    type Vtbl = ID2D1SolidColorBrushVtbl;
    const IID: GUID = guid!(0x2cd9_06a9, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1SolidColorBrush {
    vtbl: *const ID2D1SolidColorBrushVtbl,
}

#[repr(C)]
pub struct ID2D1LinearGradientBrushVtbl {
    pub base: ID2D1BrushVtbl,
    pub set_start_point: unsafe extern "system" fn(P, D2D1_POINT_2F),
    pub set_end_point: unsafe extern "system" fn(P, D2D1_POINT_2F),
    pub get_start_point: unsafe extern "system" fn(P, *mut D2D1_POINT_2F),
    pub get_end_point: unsafe extern "system" fn(P, *mut D2D1_POINT_2F),
    pub get_gradient_stop_collection: unsafe extern "system" fn(P, *mut P),
}

unsafe impl ComInterface for ID2D1LinearGradientBrush {
    type Vtbl = ID2D1LinearGradientBrushVtbl;
    const IID: GUID = guid!(0x2cd9_06ab, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1LinearGradientBrush {
    vtbl: *const ID2D1LinearGradientBrushVtbl,
}

#[repr(C)]
pub struct ID2D1RadialGradientBrushVtbl {
    pub base: ID2D1BrushVtbl,
    pub set_center: unsafe extern "system" fn(P, D2D1_POINT_2F),
    pub set_gradient_origin_offset: unsafe extern "system" fn(P, D2D1_POINT_2F),
    pub set_radius_x: unsafe extern "system" fn(P, F),
    pub set_radius_y: unsafe extern "system" fn(P, F),
    pub get_center: unsafe extern "system" fn(P, *mut D2D1_POINT_2F),
    pub get_gradient_origin_offset: unsafe extern "system" fn(P, *mut D2D1_POINT_2F),
    pub get_radius_x: unsafe extern "system" fn(P) -> F,
    pub get_radius_y: unsafe extern "system" fn(P) -> F,
    pub get_gradient_stop_collection: unsafe extern "system" fn(P, *mut P),
}

unsafe impl ComInterface for ID2D1RadialGradientBrush {
    type Vtbl = ID2D1RadialGradientBrushVtbl;
    const IID: GUID = guid!(0x2cd9_06ac, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1RadialGradientBrush {
    vtbl: *const ID2D1RadialGradientBrushVtbl,
}

#[repr(C)]
pub struct ID2D1GradientStopCollectionVtbl {
    pub base: ID2D1ResourceVtbl,
    pub get_gradient_stop_count: unsafe extern "system" fn(P) -> u32,
    pub get_gradient_stops: unsafe extern "system" fn(P, *mut D2D1_GRADIENT_STOP),
    pub get_color_interpolation_gamma: unsafe extern "system" fn(P) -> u32,
    pub get_extend_mode: unsafe extern "system" fn(P) -> u32,
}

unsafe impl ComInterface for ID2D1GradientStopCollection {
    type Vtbl = ID2D1GradientStopCollectionVtbl;
    const IID: GUID = guid!(0x2cd9_06a7, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1GradientStopCollection {
    vtbl: *const ID2D1GradientStopCollectionVtbl,
}

/// Erased brush pointer used by the draw methods.
#[derive(Clone, Copy)]
pub struct Brush {
    raw: *mut c_void,
}

impl Brush {
    pub fn from_solid(b: &Com<ID2D1SolidColorBrush>) -> Self {
        Self { raw: b.as_raw() }
    }
    pub fn from_linear(b: &Com<ID2D1LinearGradientBrush>) -> Self {
        Self { raw: b.as_raw() }
    }
    pub fn from_radial(b: &Com<ID2D1RadialGradientBrush>) -> Self {
        Self { raw: b.as_raw() }
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw
    }
}

impl Com<ID2D1SolidColorBrush> {
    pub fn set_color(&self, color: D2D1_COLOR_F) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_color)(self.as_raw(), &color as *const _);
        }
    }
    pub fn set_opacity(&self, opacity: f32) {
        unsafe {
            let vt = self.vtbl();
            (vt.base.set_opacity)(self.as_raw(), opacity);
        }
    }
}

impl Com<ID2D1LinearGradientBrush> {
    pub fn set_start_point(&self, p: D2D1_POINT_2F) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_start_point)(self.as_raw(), p);
        }
    }
    pub fn set_end_point(&self, p: D2D1_POINT_2F) {
        unsafe {
            let vt = self.vtbl();
            (vt.set_end_point)(self.as_raw(), p);
        }
    }
}

// ---------------------------------------------------------------------------
// ID2D1StrokeStyle
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct ID2D1StrokeStyleVtbl {
    pub base: ID2D1ResourceVtbl,
    pub get_start_cap: unsafe extern "system" fn(P) -> u32,
    pub get_end_cap: unsafe extern "system" fn(P) -> u32,
    pub get_dash_cap: unsafe extern "system" fn(P) -> u32,
    pub get_miter_limit: unsafe extern "system" fn(P) -> F,
    pub get_line_join: unsafe extern "system" fn(P) -> u32,
    pub get_dash_offset: unsafe extern "system" fn(P) -> F,
    pub get_dash_style: unsafe extern "system" fn(P) -> u32,
    pub get_dashes_count: unsafe extern "system" fn(P) -> u32,
    pub get_dashes: unsafe extern "system" fn(P, *mut F) -> HRESULT,
}

unsafe impl ComInterface for ID2D1StrokeStyle {
    type Vtbl = ID2D1StrokeStyleVtbl;
    const IID: GUID = guid!(0x2cd9_069d, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1StrokeStyle {
    vtbl: *const ID2D1StrokeStyleVtbl,
}

// ---------------------------------------------------------------------------
// Geometry / path geometry / sink
// ---------------------------------------------------------------------------

#[repr(C)]
pub struct ID2D1GeometryVtbl {
    pub base: ID2D1ResourceVtbl,
    pub get_bounds: usize,
    pub get_widened_bounds: usize,
    pub stroke_contains_point: usize,
    pub fill_contains_point: usize,
    pub compare_with_geometry: usize,
    pub simplify: usize,
    pub tessellate: usize,
    pub combine_with_geometry: usize,
    pub outline: usize,
    pub compute_area: usize,
    pub compute_length: usize,
    pub compute_point_at_length: usize,
    pub widen: usize,
}

#[repr(C)]
pub struct ID2D1Geometry {
    vtbl: *const ID2D1GeometryVtbl,
}

#[repr(C)]
pub struct ID2D1PathGeometryVtbl {
    pub base: ID2D1GeometryVtbl,
    pub open: unsafe extern "system" fn(P, *mut P) -> HRESULT,
    pub stream: usize,
    pub get_segment_count: unsafe extern "system" fn(P, *mut u32) -> HRESULT,
    pub get_figure_count: unsafe extern "system" fn(P, *mut u32) -> HRESULT,
}

unsafe impl ComInterface for ID2D1PathGeometry {
    type Vtbl = ID2D1PathGeometryVtbl;
    const IID: GUID = guid!(0x2cd9_06a5, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1PathGeometry {
    vtbl: *const ID2D1PathGeometryVtbl,
}

impl Com<ID2D1PathGeometry> {
    pub fn open(&self) -> Result<Com<ID2D1GeometrySink>, HRESULT> {
        let mut out: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            let vt = self.vtbl();
            (vt.open)(self.as_raw(), &mut out as *mut *mut c_void)
        };
        if failed(hr) {
            return Err(hr);
        }
        unsafe { Com::<ID2D1GeometrySink>::from_raw(out) }.ok_or(E_POINTER)
    }
}

#[repr(C)]
pub struct ID2D1SimplifiedGeometrySinkVtbl {
    pub query_interface: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT,
    pub add_ref: unsafe extern "system" fn(P) -> u32,
    pub release: unsafe extern "system" fn(P) -> u32,
    pub set_fill_mode: unsafe extern "system" fn(P, u32),
    pub set_segment_flags: unsafe extern "system" fn(P, u32),
    pub begin_figure: unsafe extern "system" fn(P, D2D1_POINT_2F, u32),
    pub add_lines: unsafe extern "system" fn(P, *const D2D1_POINT_2F, u32),
    pub add_beziers: unsafe extern "system" fn(P, *const D2D1_BEZIER_SEGMENT, u32),
    pub end_figure: unsafe extern "system" fn(P, u32),
    pub close: unsafe extern "system" fn(P) -> HRESULT,
}

#[repr(C)]
pub struct ID2D1GeometrySinkVtbl {
    pub base: ID2D1SimplifiedGeometrySinkVtbl,
    pub add_line: unsafe extern "system" fn(P, D2D1_POINT_2F),
    pub add_bezier: unsafe extern "system" fn(P, *const D2D1_BEZIER_SEGMENT),
    pub add_quadratic_bezier: unsafe extern "system" fn(P, *const D2D1_QUADRATIC_BEZIER_SEGMENT),
    pub add_quadratic_beziers:
        unsafe extern "system" fn(P, *const D2D1_QUADRATIC_BEZIER_SEGMENT, u32),
    pub add_arc: unsafe extern "system" fn(P, *const D2D1_ARC_SEGMENT),
}

#[repr(C)]
pub struct ID2D1SimplifiedGeometrySink {
    vtbl: *const ID2D1SimplifiedGeometrySinkVtbl,
}

unsafe impl ComInterface for ID2D1GeometrySink {
    type Vtbl = ID2D1GeometrySinkVtbl;
    const IID: GUID = guid!(0x2cd9_069f, 0x12e2, 0x11dc, 0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9);
}

#[repr(C)]
pub struct ID2D1GeometrySink {
    vtbl: *const ID2D1GeometrySinkVtbl,
}

impl Com<ID2D1GeometrySink> {
    pub fn set_fill_mode(&self, mode: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.base.set_fill_mode)(self.as_raw(), mode);
        }
    }
    pub fn set_segment_flags(&self, flags: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.base.set_segment_flags)(self.as_raw(), flags);
        }
    }
    pub fn begin_figure(&self, start: D2D1_POINT_2F, begin: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.base.begin_figure)(self.as_raw(), start, begin);
        }
    }
    pub fn add_lines(&self, points: &[D2D1_POINT_2F]) {
        unsafe {
            let vt = self.vtbl();
            (vt.base.add_lines)(self.as_raw(), points.as_ptr(), points.len() as u32);
        }
    }
    pub fn add_beziers(&self, beziers: &[D2D1_BEZIER_SEGMENT]) {
        unsafe {
            let vt = self.vtbl();
            (vt.base.add_beziers)(self.as_raw(), beziers.as_ptr(), beziers.len() as u32);
        }
    }
    pub fn end_figure(&self, end: u32) {
        unsafe {
            let vt = self.vtbl();
            (vt.base.end_figure)(self.as_raw(), end);
        }
    }
    pub fn close(&self) -> HRESULT {
        unsafe {
            let vt = self.vtbl();
            (vt.base.close)(self.as_raw())
        }
    }
    pub fn add_arc(&self, arc: &D2D1_ARC_SEGMENT) {
        unsafe {
            let vt = self.vtbl();
            (vt.add_arc)(self.as_raw(), arc as *const _);
        }
    }
    pub fn add_line(&self, p: D2D1_POINT_2F) {
        unsafe {
            let vt = self.vtbl();
            (vt.add_line)(self.as_raw(), p);
        }
    }
}
