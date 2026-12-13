//! "Thermal Field" design tokens: a new visual language for the Rust edition.
//!
//! Distinctive choices versus the WPF edition:
//! * near-black graphite field with a warm-to-cool vertical wash;
//! * one luminous accent that switches with the thermal mode;
//! * hairline strokes and flat cards (no shadows, no blur, no bitmap sampling);
//! * large tabular numerals and a segmented tick gauge as the signature element.

use tccg15_core::model::{ChannelHealth, FailSafeState};
use tccg15_core::protocol::ThermalMode;
use tccg15_core::settings::ThemePreference;
use tccg15_win::d2d::D2D1_COLOR_F;

pub type Color = D2D1_COLOR_F;

pub fn rgb(hex: u32) -> Color {
    Color::from_rgb(hex)
}

pub fn rgba(hex: u32, a: f32) -> Color {
    Color::from_rgb(hex).with_alpha(a)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    a.mix(b, t)
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    pub field_top: Color,
    pub field_bottom: Color,
    pub rail: Color,
    pub card: Color,
    pub card_alt: Color,
    pub inset: Color,
    pub stroke: Color,
    pub divider: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_tertiary: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub on_accent: Color,
    pub hover: Color,
    pub pressed: Color,
    pub ok: Color,
    pub warn: Color,
    pub danger: Color,
    pub gmode: Color,
    pub custom: Color,
    pub balanced: Color,
    pub track: Color,
    pub glow: Color,
}

pub const DARK: Palette = Palette {
    dark: true,
    field_top: Color {
        r: 0.054,
        g: 0.067,
        b: 0.086,
        a: 1.0,
    },
    field_bottom: Color {
        r: 0.027,
        g: 0.034,
        b: 0.046,
        a: 1.0,
    },
    rail: Color {
        r: 0.043,
        g: 0.054,
        b: 0.070,
        a: 1.0,
    },
    card: Color {
        r: 0.062,
        g: 0.077,
        b: 0.098,
        a: 1.0,
    },
    card_alt: Color {
        r: 0.078,
        g: 0.094,
        b: 0.118,
        a: 1.0,
    },
    inset: Color {
        r: 0.090,
        g: 0.110,
        b: 0.137,
        a: 1.0,
    },
    stroke: Color {
        r: 0.118,
        g: 0.141,
        b: 0.176,
        a: 1.0,
    },
    divider: Color {
        r: 0.098,
        g: 0.118,
        b: 0.149,
        a: 1.0,
    },
    text: Color {
        r: 0.918,
        g: 0.941,
        b: 0.965,
        a: 1.0,
    },
    text_secondary: Color {
        r: 0.549,
        g: 0.600,
        b: 0.663,
        a: 1.0,
    },
    text_tertiary: Color {
        r: 0.357,
        g: 0.404,
        b: 0.459,
        a: 1.0,
    },
    accent: Color {
        r: 0.486,
        g: 0.620,
        b: 1.000,
        a: 1.0,
    },
    accent_soft: Color {
        r: 0.486,
        g: 0.620,
        b: 1.000,
        a: 0.14,
    },
    on_accent: Color {
        r: 0.047,
        g: 0.055,
        b: 0.070,
        a: 1.0,
    },
    hover: Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.055,
    },
    pressed: Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.10,
    },
    ok: Color {
        r: 0.373,
        g: 0.839,
        b: 0.541,
        a: 1.0,
    },
    warn: Color {
        r: 0.949,
        g: 0.757,
        b: 0.306,
        a: 1.0,
    },
    danger: Color {
        r: 1.000,
        g: 0.361,
        b: 0.361,
        a: 1.0,
    },
    gmode: Color {
        r: 1.000,
        g: 0.541,
        b: 0.298,
        a: 1.0,
    },
    custom: Color {
        r: 0.643,
        g: 0.545,
        b: 1.000,
        a: 1.0,
    },
    balanced: Color {
        r: 0.392,
        g: 0.847,
        b: 0.776,
        a: 1.0,
    },
    track: Color {
        r: 0.145,
        g: 0.173,
        b: 0.212,
        a: 1.0,
    },
    glow: Color {
        r: 0.486,
        g: 0.620,
        b: 1.000,
        a: 0.20,
    },
};

pub const LIGHT: Palette = Palette {
    dark: false,
    field_top: Color {
        r: 0.973,
        g: 0.980,
        b: 0.988,
        a: 1.0,
    },
    field_bottom: Color {
        r: 0.906,
        g: 0.925,
        b: 0.945,
        a: 1.0,
    },
    rail: Color {
        r: 0.984,
        g: 0.988,
        b: 0.992,
        a: 1.0,
    },
    card: Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    },
    card_alt: Color {
        r: 0.973,
        g: 0.980,
        b: 0.988,
        a: 1.0,
    },
    inset: Color {
        r: 0.941,
        g: 0.953,
        b: 0.969,
        a: 1.0,
    },
    stroke: Color {
        r: 0.851,
        g: 0.878,
        b: 0.910,
        a: 1.0,
    },
    divider: Color {
        r: 0.898,
        g: 0.918,
        b: 0.941,
        a: 1.0,
    },
    text: Color {
        r: 0.071,
        g: 0.090,
        b: 0.114,
        a: 1.0,
    },
    text_secondary: Color {
        r: 0.365,
        g: 0.408,
        b: 0.459,
        a: 1.0,
    },
    text_tertiary: Color {
        r: 0.545,
        g: 0.588,
        b: 0.639,
        a: 1.0,
    },
    accent: Color {
        r: 0.239,
        g: 0.388,
        b: 0.851,
        a: 1.0,
    },
    accent_soft: Color {
        r: 0.239,
        g: 0.388,
        b: 0.851,
        a: 0.12,
    },
    on_accent: Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    },
    hover: Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.045,
    },
    pressed: Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.09,
    },
    ok: Color {
        r: 0.102,
        g: 0.549,
        b: 0.263,
        a: 1.0,
    },
    warn: Color {
        r: 0.749,
        g: 0.529,
        b: 0.0,
        a: 1.0,
    },
    danger: Color {
        r: 0.812,
        g: 0.133,
        b: 0.180,
        a: 1.0,
    },
    gmode: Color {
        r: 0.851,
        g: 0.318,
        b: 0.102,
        a: 1.0,
    },
    custom: Color {
        r: 0.353,
        g: 0.278,
        b: 0.839,
        a: 1.0,
    },
    balanced: Color {
        r: 0.055,
        g: 0.549,
        b: 0.502,
        a: 1.0,
    },
    track: Color {
        r: 0.882,
        g: 0.902,
        b: 0.925,
        a: 1.0,
    },
    glow: Color {
        r: 0.239,
        g: 0.388,
        b: 0.851,
        a: 0.12,
    },
};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub palette: Palette,
}

pub fn resolve(preference: ThemePreference, system_light: bool) -> Theme {
    let dark = match preference {
        ThemePreference::Dark => true,
        ThemePreference::Light => false,
        ThemePreference::System => !system_light,
    };
    Theme {
        palette: if dark { DARK } else { LIGHT },
    }
}

impl Theme {
    pub fn mode_color(&self, mode: ThermalMode) -> Color {
        match mode {
            ThermalMode::Custom => self.palette.custom,
            ThermalMode::GMode => self.palette.gmode,
            _ => self.palette.balanced,
        }
    }

    pub fn temp_role(&self, cpu: bool, temp: Option<i32>) -> (Color, &'static str) {
        let Some(t) = temp else {
            return (self.palette.text_secondary, "不可用");
        };
        let (warn, danger) = if cpu { (85, 95) } else { (72, 85) };
        if t >= danger {
            (self.palette.danger, "过热")
        } else if t >= warn {
            (self.palette.warn, "偏高")
        } else {
            (self.palette.ok, "正常")
        }
    }

    pub fn temp_color(&self, cpu: bool, temp: Option<i32>) -> Color {
        self.temp_role(cpu, temp).0
    }

    pub fn health_color(&self, health: ChannelHealth) -> Color {
        match health {
            ChannelHealth::Ok => self.palette.ok,
            ChannelHealth::Degraded => self.palette.warn,
            ChannelHealth::Unavailable => self.palette.danger,
            ChannelHealth::Unknown => self.palette.text_secondary,
        }
    }

    pub fn health_text(&self, health: ChannelHealth) -> &'static str {
        match health {
            ChannelHealth::Ok => "设备就绪",
            ChannelHealth::Degraded => "设备不稳定",
            ChannelHealth::Unavailable => "设备不可用",
            ChannelHealth::Unknown => "设备状态未知",
        }
    }

    pub fn fail_safe_color(&self, state: FailSafeState) -> Color {
        match state {
            FailSafeState::Idle => self.palette.ok,
            FailSafeState::Warning => self.palette.warn,
            FailSafeState::Tripped => self.palette.danger,
        }
    }

    pub fn fail_safe_text(&self, state: FailSafeState) -> &'static str {
        match state {
            FailSafeState::Idle => "失效保护:正常",
            FailSafeState::Warning => "失效保护:预警",
            FailSafeState::Tripped => "失效保护:已触发",
        }
    }
}

// Typography
pub const FONT_DISPLAY: &str = "Segoe UI Variable Display";
pub const FONT_TEXT: &str = "Segoe UI Variable Text";
pub const FONT_MONO: &str = "Cascadia Mono";

pub const FS_H1: f32 = 26.0;
pub const FS_H2: f32 = 15.0;
pub const FS_BODY: f32 = 13.0;
pub const FS_CAPTION: f32 = 11.5;
pub const FS_METRIC: f32 = 56.0;
pub const FS_NUM: f32 = 13.0;

pub const W_ICON: u32 = 400;
pub const W_BODY: u32 = 400;
pub const W_MEDIUM: u32 = 500;
pub const W_SEMI: u32 = 600;
pub const W_BOLD: u32 = 700;

pub const R_CARD: f32 = 14.0;
pub const R_CONTROL: f32 = 9.0;
pub const R_CHIP: f32 = 7.0;
pub const R_SMALL: f32 = 6.0;
