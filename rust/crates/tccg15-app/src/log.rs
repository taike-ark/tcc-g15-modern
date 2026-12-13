//! Rolling file log (2 MB x 2), line-flushed for crash safety.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use tccg15_win::sys;

pub struct Log {
    path: PathBuf,
    file: Mutex<Option<File>>,
    max_bytes: u64,
}

impl Log {
    pub fn open(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        let log = Self {
            path,
            file: Mutex::new(file),
            max_bytes: 2 * 1024 * 1024,
        };
        log.info("==== 启动 TCC-G15 Modern (Rust) ====");
        log
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn info(&self, message: &str) {
        let stamp = timestamp();
        let line = format!("[{stamp}] {message}\n");
        let mut guard = match self.file.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if let Some(file) = guard.as_mut() {
            let _ = file.write_all(line.as_bytes());
            let _ = file.flush();
            if file.metadata().map(|m| m.len() > self.max_bytes).unwrap_or(false) {
                *guard = None;
                self.rotate();
            }
        }
    }

    fn rotate(&self) {
        let old = self.path.with_extension("1.log");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&self.path, &old);
        *self.file.lock().unwrap_or_else(|p| p.into_inner()) =
            OpenOptions::new().create(true).append(true).open(&self.path).ok();
    }
}

pub fn timestamp() -> String {
    let st = sys::local_time();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    )
}
