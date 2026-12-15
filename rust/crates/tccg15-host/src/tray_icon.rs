//! Tray icon: the embedded application icon from the main project.
//!
//! The icon is a shared HICON loaded from the executable's resource 101.
//! It must not be destroyed by this module.

use tccg15_core::protocol::ThermalMode;
use tccg15_win::gui;
use tccg15_win::types::HICON;

pub struct TrayIcons {
    icon: HICON,
}

impl TrayIcons {
    pub fn new() -> Self {
        Self {
            icon: gui::load_app_icon(),
        }
    }

    pub fn icon(
        &mut self,
        _size: u32,
        _temp: Option<i32>,
        _mode: ThermalMode,
        _dark: bool,
    ) -> Option<HICON> {
        if self.icon.is_null() {
            None
        } else {
            Some(self.icon)
        }
    }
}
