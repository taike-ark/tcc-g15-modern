#![windows_subsystem = "windows"]

//! TCC-G15 Modern (Rust edition): zero-dependency thermal control.

mod app;
mod cli;
mod console;
mod device_info;
mod diagnostics;
mod elevate;
mod flyout;
mod shot;
mod tray_icon;
mod window;

use std::sync::Arc;

use tccg15_app::log::Log;
use tccg15_app::paths::DataPaths;
use tccg15_app::single_instance::{SingleInstance, INSTANCE_MUTEX};
use tccg15_app::store::SettingsStore;
use tccg15_win::types::*;
use tccg15_win::sys;

use app::Host;

fn main() {
    tccg15_win::gui::enable_dpi_awareness();
    let cli = cli::parse(std::env::args().skip(1));
    if cli.perf_trace {
        std::env::set_var("TCCG15_PERF_TRACE", "1");
    }
    if cli.help {
        console::info("TCC-G15 Modern", &cli::help_text());
        return;
    }

    sys::set_dpi_awareness();

    let paths = DataPaths::resolve();
    paths.ensure();
    let log = Arc::new(Log::open(paths.log_file.clone()));
    boot("main: log open");
    // Panic reports go to the per-user data directory under a fresh name and
    // never include the command line (which may contain imported file paths).
    let panic_dir = paths.dir.clone();
    std::panic::set_hook(Box::new(move |info| {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = panic_dir.join(format!("panic-{}-{nonce:x}.log", std::process::id()));
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            use std::io::Write;
            let _ = writeln!(file, "{info}");
        }
    }));
    if paths.used_fallback {
        log.info(&format!(
            "数据目录回退到:{}",
            paths.dir.display()
        ));
    }

    let mut store = SettingsStore::new(paths.settings.clone());
    let mut settings = store.load();
    boot("main: settings loaded");
    for issue in &store.last_load_issues {
        log.info(&format!("[配置] {}: {}", issue.field, issue.message));
    }

    // One-time import from the C# edition when the Rust config does not exist.
    if !paths.settings.exists() {
        let roaming =
            tccg15_win::sys::known_folder(&tccg15_win::com::guid::FOLDERID_ROAMING_APP_DATA)
                .or_else(|| std::env::var_os("APPDATA").map(std::path::PathBuf::from));
        if let Some(roaming) = roaming {
            let legacy = roaming.join("TccG15Modern").join("settings.json");
            if legacy.exists() {
                match SettingsStore::load_from(&legacy) {
                    Ok(imported) => {
                        settings = imported;
                        let _ = store.save(&settings);
                        log.info(&format!("已从 C# 版迁移配置:{}", legacy.display()));
                    }
                    Err(error) => log.info(&format!("迁移 C# 配置失败:{error}")),
                }
            } else {
                log.info(&format!("未找到 C# 版配置:{}", legacy.display()));
            }
        }
    }

    if let Some(path) = &cli.import_settings {
        match SettingsStore::load_from(path) {
            Ok(imported) => {
                settings = imported;
                let _ = store.save(&settings);
                log.info(&format!("已导入配置:{}", path.display()));
            }
            Err(error) => log.info(&format!("导入配置失败:{error}")),
        }
    }

    if let Some(path) = &cli.export_settings {
        let _ = store.save_to(path, &settings);
        console::info(
            "TCC-G15 Modern",
            &format!("配置已导出:\n{}", path.display()),
        );
        return;
    }

    if let Some(path) = &cli.shot {
        match shot::render(&cli, path, &settings) {
            Ok(()) => {
                log.info(&format!("截图已生成:{}", path.display()));
                console::info("TCC-G15 Modern", &format!("截图已生成:\n{}", path.display()));
            }
            Err(error) => {
                log.info(&format!("截图失败:{error}"));
                console::info("TCC-G15 Modern", &format!("截图失败:{error}"));
            }
        }
        return;
    }

    if let Some(dir) = &cli.shot_all {
        match shot::render_all(dir, &settings) {
            Ok(count) => {
                log.info(&format!("已生成 {count} 张截图:{}", dir.display()));
                console::info("TCC-G15 Modern", &format!("已生成 {count} 张截图"));
            }
            Err(error) => {
                log.info(&format!("批量截图失败:{error}"));
                console::info("TCC-G15 Modern", &format!("批量截图失败:{error}"));
            }
        }
        return;
    }

    if cli.diagnostics {
        boot("main: diagnostics start");
        let report = diagnostics::run(&cli, &paths.dir);
        boot("main: diagnostics done");
        log.info(&format!("诊断报告:{}", report.display()));
        return;
    }

    if elevate::should_elevate(&cli) {
        log.info("当前不是管理员,请求提权重启。");
        if elevate::relaunch(&cli) {
            return;
        }
        log.info("提权被取消,以只读模式继续。");
    }

    let instance = match SingleInstance::acquire(INSTANCE_MUTEX) {
        Some(instance) => instance,
        None => {
            console::alert("TCC-G15 Modern", "已在运行(托盘区)。");
            return;
        }
    };

    log.info(&format!(
        "启动参数:simulate={} safe_mode={} admin={}",
        cli.simulate,
        cli.safe_mode,
        sys::is_admin()
    ));

    if let Err(error) = window::register_classes() {
        log.info(&error);
        console::info("TCC-G15 Modern", &error);
        return;
    }
    log.info("窗口类已注册。");

    let Some(hwnd) = window::create_main() else {
        log.info("创建主窗口失败。");
        return;
    };
    log.info("主窗口已创建。");

    let mut host = Box::new(Host::new(
        hwnd,
        cli,
        paths,
        log.clone(),
        settings,
        store,
    ));
    log.info("Host 已创建。");
    let host_ptr: *mut Host = &mut *host;
    unsafe {
        tccg15_win::ffi::SetWindowLongPtrW(hwnd, GWLP_USERDATA, host_ptr as isize);
    }
    host.apply_initial_window_geometry();
    host.set_dark_chrome();

    if host.cli.minimized {
        host.hide_to_tray();
    } else {
        unsafe {
            tccg15_win::ffi::ShowWindow(hwnd, SW_SHOW);
            tccg15_win::ffi::SetForegroundWindow(hwnd);
        }
        host.invalidate();
    }

    if host.cli.smoke || host.cli.bench_seconds.is_some() {
        let hwnd_value = hwnd as usize;
        let millis = host
            .cli
            .bench_seconds
            .map(|s| s.saturating_mul(1000))
            .unwrap_or(3500);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(millis));
            unsafe {
                tccg15_win::ffi::PostMessageW(hwnd_value as HWND, app::WM_SMOKE_QUIT, 0, 0);
            }
        });
    }

    log.info("进入消息循环。");
    window::run_message_loop();
    log.info("消息循环结束。");

    // WM_DESTROY already shut the host down; make sure the mutex lives until here.
    drop(instance);
    drop(host);
}

fn boot(_message: &str) {}
