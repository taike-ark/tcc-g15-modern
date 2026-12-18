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
        Self::open_with_limit(path, 2 * 1024 * 1024)
    }

    fn open_with_limit(path: PathBuf, max_bytes: u64) -> Self {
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
            max_bytes,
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
        let need_rotate = {
            let mut guard = match self.file.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            match guard.as_mut() {
                Some(file) => {
                    let _ = file.write_all(line.as_bytes());
                    let _ = file.flush();
                    file.metadata().map(|m| m.len() > self.max_bytes).unwrap_or(false)
                }
                None => false,
            }
        };
        // Must drop the mutex guard before rotating: rotate() locks it again,
        // and std::sync::Mutex is not re-entrant.
        if need_rotate {
            self.rotate();
        }
    }

    fn rotate(&self) {
        let mut guard = match self.file.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let first = self.path.with_extension("1.log");
        let second = self.path.with_extension("2.log");
        // Align with the C# edition's keepFiles=2: app.log -> app.1.log -> app.2.log.
        let _ = std::fs::remove_file(&second);
        let _ = std::fs::rename(&first, &second);
        let _ = std::fs::rename(&self.path, &first);
        *guard = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
    }
}

pub fn timestamp() -> String {
    let st = sys::local_time();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_under_the_lock_without_deadlock() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("tccg15-log-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("app.log");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("1.log"));
        let _ = std::fs::remove_file(path.with_extension("2.log"));

        let log = Log::open_with_limit(path.clone(), 256);
        for i in 0..200 {
            log.info(&format!("line {i} padding-padding-padding-padding"));
        }

        // Reaching here proves info() returned (the old code deadlocked on the
        // second lock). Rotated files must exist and a new line must land in app.log.
        assert!(path.exists(), "new app.log was not recreated");
        assert!(path.with_extension("1.log").exists(), "app.1.log missing");
        log.info("after rotation");
        let content = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(content.contains("after rotation"));

        drop(log);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("1.log"));
        let _ = std::fs::remove_file(path.with_extension("2.log"));
    }
}
