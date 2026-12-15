//! Autostart via a Task Scheduler task (`HighestAvailable`, logon trigger).

use std::path::Path;

use tccg15_win::sys;

/// The Rust edition must own a separate task so it can never overwrite or
/// delete the C# edition's `TCC-G15-Modern` autostart entry.
pub const TASK_NAME: &str = "TCC-G15-Modern-Rust";
const LEGACY_TASK: &str = "TCC_G15";

pub fn is_enabled() -> bool {
    let cmd = format!("schtasks /Query /TN \"{TASK_NAME}\" >nul 2>nul");
    sys::run_hidden(&cmd).map(|code| code == 0).unwrap_or(false)
}

pub fn legacy_task_present() -> bool {
    let cmd = format!("schtasks /Query /TN \"{LEGACY_TASK}\" >nul 2>nul");
    sys::run_hidden(&cmd).map(|code| code == 0).unwrap_or(false)
}

pub fn set_enabled(exe: &Path, enabled: bool) -> Result<(), String> {
    if enabled {
        let xml = task_xml(exe);
        let temp = std::env::temp_dir().join("tccg15-autostart.xml");
        let mut bytes: Vec<u8> = vec![0xFF, 0xFE];
        for unit in xml.encode_utf16() {
            bytes.push((unit & 0xFF) as u8);
            bytes.push((unit >> 8) as u8);
        }
        std::fs::write(&temp, bytes).map_err(|e| format!("写入任务定义失败:{e}"))?;
        let cmd = format!(
            "schtasks /Create /TN \"{TASK_NAME}\" /XML \"{}\" /F",
            temp.display()
        );
        let code = sys::run_hidden(&cmd).ok_or_else(|| "无法运行 schtasks。".to_string())?;
        let _ = std::fs::remove_file(&temp);
        if code == 0 {
            Ok(())
        } else {
            Err(format!("创建自启任务失败(schtasks exit {code})。"))
        }
    } else {
        let cmd = format!("schtasks /Delete /TN \"{TASK_NAME}\" /F >nul 2>nul");
        let code = sys::run_hidden(&cmd).ok_or_else(|| "无法运行 schtasks。".to_string())?;
        if code == 0 {
            Ok(())
        } else {
            Err(format!("删除自启任务失败(schtasks exit {code})。"))
        }
    }
}

fn task_xml(exe: &Path) -> String {
    let exe = xml_escape(&exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>TCC-G15 Modern 开机自启</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <GroupId>S-1-5-32-545</GroupId>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--minimized</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    #[test]
    fn rust_task_name_never_collides_with_the_csharp_edition() {
        assert_eq!(super::TASK_NAME, "TCC-G15-Modern-Rust");
        assert_ne!(super::TASK_NAME, "TCC-G15-Modern");
    }
}
