//! Data-directory resolution (same order as the C# host).

use std::path::PathBuf;

use tccg15_win::sys;

#[derive(Clone, Debug)]
pub struct DataPaths {
    pub dir: PathBuf,
    pub settings: PathBuf,
    pub log_dir: PathBuf,
    pub log_file: PathBuf,
    pub session_marker: PathBuf,
    pub fans_cache: PathBuf,
    pub used_fallback: bool,
}

impl DataPaths {
    pub fn resolve() -> Self {
        let resolved = sys::resolve_data_dir();
        let dir = resolved.path;
        let log_dir = dir.join("logs");
        let _ = std::fs::create_dir_all(&log_dir);
        Self {
            settings: dir.join("settings.json"),
            log_file: log_dir.join("app.log"),
            log_dir,
            session_marker: dir.join("session.marker"),
            fans_cache: dir.join("fans.json"),
            used_fallback: resolved.used_fallback,
            dir,
        }
    }

    pub fn ensure(&self) {
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::create_dir_all(&self.log_dir);
    }
}
