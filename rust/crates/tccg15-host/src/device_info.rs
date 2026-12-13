//! Machine identity from the BIOS registry keys (no WMI needed).

use tccg15_win::sys;
use tccg15_win::types::HKEY_LOCAL_MACHINE;

#[derive(Clone, Debug, Default)]
pub struct DeviceInfo {
    pub manufacturer: String,
    pub product: String,
    pub bios: String,
}

impl DeviceInfo {
    pub fn read() -> Self {
        let key = r"HARDWARE\DESCRIPTION\System\BIOS";
        let manufacturer = sys::reg_string(HKEY_LOCAL_MACHINE, key, "SystemManufacturer")
            .unwrap_or_default()
            .trim()
            .to_string();
        let product = sys::reg_string(HKEY_LOCAL_MACHINE, key, "SystemProductName")
            .unwrap_or_default()
            .trim()
            .to_string();
        let bios = sys::reg_string(HKEY_LOCAL_MACHINE, key, "BIOSVersion")
            .unwrap_or_default()
            .trim()
            .to_string();
        Self {
            manufacturer,
            product,
            bios,
        }
    }

    pub fn display_name(&self) -> String {
        let text = format!("{} {}", self.manufacturer, self.product);
        let text = text.trim().to_string();
        if text.is_empty() {
            "设备未知".to_string()
        } else {
            text
        }
    }

    pub fn bios_label(&self) -> String {
        if self.bios.is_empty() {
            "BIOS 未知".to_string()
        } else {
            format!("BIOS {}", self.bios)
        }
    }
}
