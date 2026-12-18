//! Atomic JSON settings persistence.

use std::fs;
use std::path::{Path, PathBuf};

use tccg15_core::settings::{self, AppSettings, SettingsIssue};

pub struct SettingsStore {
    path: PathBuf,
    pub last_load_issues: Vec<SettingsIssue>,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            last_load_issues: Vec::new(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&mut self) -> AppSettings {
        let mut issues = Vec::new();
        let raw = if self.path.exists() {
            match fs::read_to_string(&self.path) {
                Ok(text) => match AppSettings::parse_json_with_issues(&text) {
                    Ok((s, parse_issues)) => {
                        issues.extend(parse_issues);
                        Some(s)
                    }
                    Err(e) => {
                        issues.push(SettingsIssue::new("file", format!("读取配置失败,使用默认值:{e}")));
                        None
                    }
                },
                Err(e) => {
                    issues.push(SettingsIssue::new(
                        "file",
                        format!("读取配置失败,使用默认值:{e}"),
                    ));
                    None
                }
            }
        } else {
            issues.push(SettingsIssue::new(
                "file",
                format!("配置文件不存在,使用默认值:{}", self.path.display()),
            ));
            None
        };

        let normalized = settings::normalize(raw.unwrap_or_default());
        issues.extend(normalized.issues);
        self.last_load_issues = issues;
        normalized.settings
    }

    pub fn save(&self, settings: &AppSettings) -> Result<(), String> {
        self.save_to(&self.path, settings)
    }

    pub fn save_to(&self, path: &Path, settings: &AppSettings) -> Result<(), String> {
        let directory = path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(directory).map_err(|e| format!("创建目录失败:{e}"))?;
        let text = settings.to_json();
        let temp = with_suffix(path, ".tmp");
        {
            let mut file = fs::File::create(&temp).map_err(|e| format!("写入失败:{e}"))?;
            use std::io::Write;
            file.write_all(text.as_bytes())
                .map_err(|e| format!("写入失败:{e}"))?;
            file.sync_all().map_err(|e| format!("刷盘失败:{e}"))?;
        }
        fs::rename(&temp, path).map_err(|e| {
            let _ = fs::remove_file(&temp);
            format!("替换配置失败:{e}")
        })
    }

    pub fn load_from(path: &Path) -> Result<AppSettings, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("读取失败:{e}"))?;
        let raw = AppSettings::parse_json(&text)?;
        Ok(settings::normalize(raw).settings)
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_owned();
    os.push(suffix);
    PathBuf::from(os)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_then_load() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("tccg15-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        let store = SettingsStore::new(&path);
        let mut s = AppSettings::default();
        s.cpu_fan_speed = 123;
        store.save(&s).unwrap();
        let mut loader = SettingsStore::new(&path);
        let loaded = loader.load();
        assert_eq!(loaded.cpu_fan_speed, 123);
        assert!(!dir.join("settings.json.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
