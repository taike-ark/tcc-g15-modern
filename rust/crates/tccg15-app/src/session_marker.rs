//! Dirty-shutdown marker: if it survives, the next start restores Balanced.

use std::fs;
use std::path::PathBuf;

use tccg15_core::protocol::ThermalMode;

pub struct SessionMarker {
    path: PathBuf,
}

impl SessionMarker {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn write(&self, mode: ThermalMode) -> bool {
        let text = format!(
            "mode={}\nstarted={}\n",
            mode.name(),
            crate::log::timestamp()
        );
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&self.path, text).is_ok()
    }

    pub fn read(&self) -> Option<ThermalMode> {
        let text = fs::read_to_string(&self.path).ok()?;
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("mode=") {
                return ThermalMode::parse_name(value);
            }
        }
        None
    }

    pub fn clear(&self) {
        let _ = fs::remove_file(&self.path);
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }
}
