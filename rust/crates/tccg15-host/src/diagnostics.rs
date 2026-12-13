//! `--diagnostics`: read-only probe report.

use std::path::PathBuf;

use tccg15_core::devices::AwccChannel;
use tccg15_core::protocol::AwccMethod;
use tccg15_hw::{run_probe, ProbeOptions, SimulatedChannel, UnavailableChannel, WmiChannel};
use tccg15_win::{com::wide, ffi, sys};

use crate::cli::Cli;

fn trace(message: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("tccg15-boot.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

pub fn open_channel(simulated: bool) -> (Box<dyn AwccChannel>, Vec<(String, Option<String>)>, Option<String>) {
    if simulated {
        return (Box::new(SimulatedChannel::new()), Vec::new(), None);
    }
    match WmiChannel::open() {
        Ok(channel) => {
            let names = [
                AwccMethod::ThermalInformation,
                AwccMethod::FanSensors,
                AwccMethod::ThermalControl,
            ]
            .iter()
            .map(|m| (m.wmi_name().to_string(), channel.in_parameter_name(*m)))
            .collect();
            (Box::new(channel), names, None)
        }
        Err(error) => {
            let channel = UnavailableChannel::new(error.clone());
            (Box::new(channel), Vec::new(), Some(error))
        }
    }
}

pub fn run(cli: &Cli, data_dir: &std::path::Path) -> PathBuf {
    trace("diag: start");
    let (channel, names, channel_error) = open_channel(cli.simulate);
    trace("diag: channel opened");
    let report = run_probe(
        channel,
        ProbeOptions {
            scan_sensors: true,
            is_admin: sys::is_admin(),
        },
        names,
    );
    trace("diag: probe done");

    let header = format!(
        "# TCC-G15 Modern 诊断报告\n\n- 时间:{}\n- 版本:{}\n- 程序:{}\n- 管理员:{}\n- 模拟后端:{}\n- 通道错误:{}\n\n",
        crate::app::time_label(),
        env!("CARGO_PKG_VERSION"),
        sys::exe_path().display(),
        sys::is_admin(),
        cli.simulate,
        channel_error.unwrap_or_else(|| "无".to_string())
    );
    let text = format!("{header}{}", report.to_markdown());

    let path = resolve_output(cli.diagnostics_out.clone(), data_dir);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, text);
    trace("diag: report written");

    // Copy the path to the clipboard (like the C# runner).
    let path_w = path.to_string_lossy().to_string();
    copy_text(&path_w);
    crate::console::info("TCC-G15 诊断报告", &format!("诊断报告已生成:\n{path_w}"));
    path
}

fn resolve_output(out: Option<PathBuf>, data_dir: &std::path::Path) -> PathBuf {
    let name = format!("diagnostics-{}.md", crate::app::stamp_for_file());
    match out {
        Some(path) => {
            let text = path.to_string_lossy().to_string();
            if text.to_ascii_lowercase().ends_with(".md") {
                path
            } else {
                path.join(name)
            }
        }
        None => data_dir.join(name),
    }
}

pub fn copy_text(text: &str) {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * 2;
    unsafe {
        if ffi::OpenClipboard(core::ptr::null_mut()) == 0 {
            return;
        }
        ffi::EmptyClipboard();
        let mem = ffi::GlobalAlloc(0x0042, bytes);
        if mem.is_null() {
            ffi::CloseClipboard();
            return;
        }
        let dst = ffi::GlobalLock(mem) as *mut u16;
        if !dst.is_null() {
            core::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
            ffi::GlobalUnlock(mem);
            ffi::SetClipboardData(13, mem);
        }
        ffi::CloseClipboard();
    }
    let _ = wide("");
}
