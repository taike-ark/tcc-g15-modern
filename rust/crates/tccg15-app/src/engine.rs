//! Hardware worker: owns the WMI session and pumps one tick per period.
//!
//! The UI never touches COM. It reads an immutable snapshot through a seqlock
//! and sends commands through a channel, so a stalled driver can never freeze
//! the interface.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use std::time::Instant;

use tccg15_core::devices::{
    discover_fans, restore_fans, topology_matches, AwccChannel, AwccDevice, AwccDeviceOptions,
};
use tccg15_core::history::HistoryBuffer;
use tccg15_core::model::{AwccDeviceStats, ChannelHealth, FanDescriptor, ThermalSnapshot};
use tccg15_core::protocol::ThermalMode;
use tccg15_core::safety::FailSafeStateMachine;
use tccg15_core::session::{GpuTemperatureSource, ThermalSession, ThermalSessionOptions};
use tccg15_core::settings::{self, AppSettings};
use tccg15_core::time::MonotonicClock;
use tccg15_hw::{NvmlGpu, SimulatedChannel, UnavailableChannel, WmiChannel};

use crate::fans_cache;
use crate::log::Log;
use crate::seqlock::SnapshotCell;

/// Hidden-to-tray sampling relaxation (the biggest CPU win on real hardware).
pub const HIDDEN_PERIOD_MS: u64 = 3000;

#[derive(Clone, Debug)]
pub enum Backend {
    Real,
    Simulated { sine: bool },
    Unavailable(String),
}

#[derive(Clone, Debug)]
pub struct DiagState {
    pub backend: String,
    pub channel_error: Option<String>,
    pub gpu_source: Option<String>,
    pub gpu_error: Option<String>,
    pub fans: Vec<FanDescriptor>,
    pub stats: AwccDeviceStats,
    pub mode: ThermalMode,
    pub ustt_balanced_works: Option<bool>,
    pub last_error: Option<String>,
    pub tick_count: u64,
    pub stalled: bool,
    pub history_len: usize,
    pub sample_period_ms: u64,
    pub hidden: bool,
    pub safe_mode: bool,
    pub mode_write_seq: u64,
    pub mode_write_mode: Option<ThermalMode>,
    pub mode_write_ok: Option<bool>,
}

impl Default for DiagState {
    fn default() -> Self {
        Self {
            backend: "未初始化".into(),
            channel_error: None,
            gpu_source: None,
            gpu_error: None,
            fans: Vec::new(),
            stats: AwccDeviceStats {
                reads: 0,
                writes: 0,
                failures: 0,
                health: ChannelHealth::Unknown,
                ustt_balanced_works: None,
            },
            mode: ThermalMode::Balanced,
            ustt_balanced_works: None,
            last_error: None,
            tick_count: 0,
            stalled: false,
            history_len: 0,
            sample_period_ms: 1000,
            hidden: false,
            safe_mode: false,
            mode_write_seq: 0,
            mode_write_mode: None,
            mode_write_ok: None,
        }
    }
}

pub enum EngineCommand {
    SetMode(ThermalMode),
    ApplySettings(Box<AppSettings>),
    SetHidden(bool),
    Stop,
}

pub struct EngineOptions {
    pub backend: Backend,
    pub settings: AppSettings,
    pub history: Arc<Mutex<HistoryBuffer>>,
    pub cached_fans: Vec<(u32, Vec<u32>)>,
    pub fans_cache_path: Option<PathBuf>,
    pub safe_mode: bool,
    pub log: Arc<Log>,
    pub on_update: Box<dyn Fn() + Send>,
}

pub struct EngineHandle {
    tx: Sender<EngineCommand>,
    snapshot: Arc<SnapshotCell>,
    diag: Arc<Mutex<DiagState>>,
    history: Arc<Mutex<HistoryBuffer>>,
    join: Option<JoinHandle<()>>,
    restore_ok: Arc<AtomicBool>,
}

impl EngineHandle {
    pub fn snapshot(&self) -> ThermalSnapshot {
        self.snapshot.read()
    }
    pub fn diag(&self) -> DiagState {
        self.diag
            .lock()
            .map(|d| d.clone())
            .unwrap_or_else(|p| p.into_inner().clone())
    }
    pub fn history(&self) -> Arc<Mutex<HistoryBuffer>> {
        self.history.clone()
    }
    pub fn send(&self, command: EngineCommand) {
        let _ = self.tx.send(command);
    }
    pub fn set_mode(&self, mode: ThermalMode) {
        self.send(EngineCommand::SetMode(mode));
    }
    pub fn apply_settings(&self, settings: AppSettings) {
        self.send(EngineCommand::ApplySettings(Box::new(settings)));
    }
    pub fn set_hidden(&self, hidden: bool) {
        self.send(EngineCommand::SetHidden(hidden));
    }

    /// Stop the worker, restoring Balanced unless in safe mode. Returns true
    /// only when the worker confirmed the restore (or safe mode needs none).
    /// A false result means the caller must retain the dirty-session marker.
    pub fn shutdown(mut self) -> bool {
        let _ = self.tx.send(EngineCommand::Stop);
        if let Some(join) = self.join.take() {
            let (done_tx, done_rx) = mpsc::channel::<()>();
            thread::spawn(move || {
                let _ = join.join();
                let _ = done_tx.send(());
            });
            let _ = done_rx.recv_timeout(Duration::from_secs(2));
        }
        self.restore_ok.load(Ordering::Acquire)
    }
}

pub fn spawn(options: EngineOptions) -> EngineHandle {
    let (tx, rx) = mpsc::channel();
    let snapshot = Arc::new(SnapshotCell::new(ThermalSnapshot::default()));
    let diag = Arc::new(Mutex::new(DiagState::default()));
    let history = options.history.clone();
    let heartbeat = Arc::new(AtomicU64::new(0));
    let running = Arc::new(AtomicBool::new(true));
    let restore_ok = Arc::new(AtomicBool::new(false));

    {
        let diag = diag.clone();
        let heartbeat = heartbeat.clone();
        let running = running.clone();
        let log = options.log.clone();
        thread::spawn(move || {
            let clock = MonotonicClock::new();
            let mut warned = false;
            while running.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1500));
                let now = clock.now_ms();
                let beat = heartbeat.load(Ordering::Acquire);
                if beat > 0 && now.saturating_sub(beat) > 10_000 {
                    if let Ok(mut d) = diag.lock() {
                        d.stalled = true;
                    }
                    if !warned {
                        log.info("采样线程超过 10 s 无心跳,标记硬件通道无响应。");
                        warned = true;
                    }
                }
            }
        });
    }

    let snapshot_for_thread = snapshot.clone();
    let diag_for_thread = diag.clone();
    let restore_for_thread = restore_ok.clone();
    let join = thread::spawn(move || {
        run_engine(
            options,
            rx,
            snapshot_for_thread,
            diag_for_thread,
            heartbeat,
            running,
            restore_for_thread,
        );
    });

    EngineHandle {
        tx,
        snapshot,
        diag,
        history,
        join: Some(join),
        restore_ok,
    }
}

fn run_engine(
    options: EngineOptions,
    rx: mpsc::Receiver<EngineCommand>,
    snapshot: Arc<SnapshotCell>,
    diag: Arc<Mutex<DiagState>>,
    heartbeat: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    restore_ok: Arc<AtomicBool>,
) {
    let clock = MonotonicClock::new();
    let mut settings = options.settings.clone();
    let mut hidden = false;
    let mut safe_mode = options.safe_mode;
    let log = options.log.clone();
    let on_update = options.on_update;

    // --- transport -------------------------------------------------------
    let (channel, backend_name, mut channel_error): (Box<dyn AwccChannel>, String, Option<String>) =
        match options.backend.clone() {
            Backend::Real => match WmiChannel::open() {
                Ok(channel) => (Box::new(channel), "WMI".to_string(), None),
                Err(error) => {
                    log.info(&format!("WMI 通道打开失败:{error}"));
                    (
                        Box::new(UnavailableChannel::new(error.clone())),
                        "不可用".to_string(),
                        Some(error),
                    )
                }
            },
            Backend::Simulated { sine } => {
                let mut sim = SimulatedChannel::new();
                if sine {
                    sim = sim.with_sine();
                    log.info("使用模拟硬件通道(--simulate):温度按正弦波生成。");
                }
                (Box::new(sim), "模拟".to_string(), None)
            }
            Backend::Unavailable(reason) => (
                Box::new(UnavailableChannel::new(reason.clone())),
                "不可用".to_string(),
                Some(reason),
            ),
        };

    // --- device + fan topology -------------------------------------------
    let mut device = AwccDevice::new(channel, AwccDeviceOptions::default());
    let now = clock.now_ms();
    let cached = options.cached_fans;
    let (mut fans, cached_hit) = if !cached.is_empty() && topology_matches(&mut device, now, &cached) {
        (restore_fans(&cached), true)
    } else {
        (discover_fans(&mut device, clock.now_ms()), false)
    };
    if !fans.is_empty() {
        log.info(&format!(
            "硬件发现:{} 个风扇({}),缓存{}",
            fans.len(),
            fans.iter()
                .map(|f| format!("fan{}({})", f.fan_id, f.role_label()))
                .collect::<Vec<_>>()
                .join(" / "),
            if cached_hit { "命中" } else { "未命中" }
        ));
        if !cached_hit {
            if let Some(path) = &options.fans_cache_path {
                if let Err(e) = fans_cache::save(path, &fans) {
                    log.info(&format!("风扇缓存写入失败:{e}"));
                }
            }
        }
    } else {
        log.info("未发现任何风扇(非 Dell 机型、非管理员或驱动缺失)。");
    }

    // --- GPU temperature source -------------------------------------------
    let (gpu_source, gpu_source_name, gpu_error): (
        Option<Box<dyn GpuTemperatureSource>>,
        Option<String>,
        Option<String>,
    ) = match options.backend {
        Backend::Real => match NvmlGpu::try_open() {
            (Some(gpu), _) => {
                let name = gpu.name().map(|s| s.to_string());
                log.info(&format!(
                    "GPU 温度源:NVML({})",
                    name.clone().unwrap_or_else(|| "未知型号".to_string())
                ));
                (Some(Box::new(gpu)), name, None)
            }
            (None, error) => {
                log.info(&format!(
                    "GPU 温度源:AWCC({})",
                    error.clone().unwrap_or_default()
                ));
                (None, None, error)
            }
        },
        _ => (None, None, None),
    };

    // --- session ----------------------------------------------------------
    let history = options.history.clone();
    let session_options = ThermalSessionOptions {
        fan_write_min_interval_ms: 200,
        fan_write_deadband: 3,
        history_enabled: settings.history_enabled,
        history_capacity: tccg15_core::history::DEFAULT_CAPACITY,
    };
    let fail_safe = FailSafeStateMachine::new(settings::fail_safe_options(&settings));
    let mut session = ThermalSession::new(
        device,
        std::mem::take(&mut fans),
        fail_safe,
        session_options,
        gpu_source,
        Some(history.clone()),
        settings.mode,
    );
    session.set_custom_speeds(settings.cpu_fan_speed as u32, settings.gpu_fan_speed as u32);
    apply_curves(&mut session, &settings);
    session.set_read_only(safe_mode);

    if !safe_mode {
        let ok = session.set_mode(clock.now_ms(), settings.mode);
        log.info(&format!(
            "初始模式写入:{} 成功={} USTT={:?}",
            settings.mode.display_name(),
            ok,
            session.device().ustt_balanced_works()
        ));
    }

    {
        let mut d = diag.lock().unwrap_or_else(|p| p.into_inner());
        d.backend = backend_name;
        d.channel_error = channel_error.take();
        d.gpu_source = gpu_source_name;
        d.gpu_error = gpu_error;
        d.fans = session.fans().to_vec();
        d.safe_mode = safe_mode;
        d.mode = settings.mode;
        d.sample_period_ms = settings.sample_period_ms as u64;
    }

    let mut tick_sum_us: u128 = 0;
    let mut tick_n: u64 = 0;
    let mut tick = |session: &mut ThermalSession, snapshot: &Arc<SnapshotCell>, now_ms: u64| {
        let started = Instant::now();
        let frame = session.tick(now_ms);
        let elapsed_us = started.elapsed().as_micros();
        snapshot.publish(frame);
        let mut d = diag.lock().unwrap_or_else(|p| p.into_inner());
        d.tick_count += 1;
        d.mode = frame.mode;
        d.stats = session.device().stats();
        d.ustt_balanced_works = session.device().ustt_balanced_works();
        d.last_error = session.device().last_error().map(|s| s.to_string());
        d.history_len = tccg15_history_len(&history);
        d.stalled = false;
        let reads = d.stats.reads;
        let failures = d.stats.failures;
        drop(d);
        if std::env::var_os("TCCG15_PERF_TRACE").is_some() {
            tick_sum_us += elapsed_us;
            tick_n += 1;
            if tick_n % 10 == 0 {
                log.info(&format!(
                    "[trace] tick avg={:.1}ms reads={} failures={}",
                    tick_sum_us as f64 / 1000.0 / tick_n as f64,
                    reads,
                    failures
                ));
                tick_sum_us = 0;
                tick_n = 0;
            }
        }
        on_update();
        frame
    };

    tick(&mut session, &snapshot, clock.now_ms());
    let mut period = effective_period(settings.sample_period_ms as u64, hidden);
    let mut next_tick = clock.now_ms() + period;

    while running.load(Ordering::Acquire) {
        let now = clock.now_ms();
        heartbeat.store(now, Ordering::Release);
        let wait = next_tick.saturating_sub(now).max(1);
        let mut force = false;
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Ok(EngineCommand::Stop) => {
                let ok = if safe_mode {
                    true
                } else {
                    let ok = session.set_mode(clock.now_ms(), ThermalMode::Balanced);
                    log.info(&format!("退出恢复 Balanced:成功={ok}"));
                    ok
                };
                restore_ok.store(ok, Ordering::Release);
                break;
            }
            Ok(command) => {
                handle_command(
                    command,
                    &mut session,
                    &mut settings,
                    &mut safe_mode,
                    &mut hidden,
                    &mut period,
                    clock.now_ms(),
                    &log,
                    &diag,
                );
                while let Ok(command) = rx.try_recv() {
                    if matches!(command, EngineCommand::Stop) {
                        let ok = if safe_mode {
                            true
                        } else {
                            let ok = session.set_mode(clock.now_ms(), ThermalMode::Balanced);
                            log.info(&format!("退出恢复 Balanced:成功={ok}"));
                            ok
                        };
                        restore_ok.store(ok, Ordering::Release);
                        running.store(false, Ordering::Release);
                        heartbeat.store(clock.now_ms(), Ordering::Release);
                        return;
                    }
                    handle_command(
                        command,
                        &mut session,
                        &mut settings,
                        &mut safe_mode,
                        &mut hidden,
                        &mut period,
                        clock.now_ms(),
                        &log,
                        &diag,
                    );
                }
                force = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        let now = clock.now_ms();
        if force || now >= next_tick {
            tick(&mut session, &snapshot, now);
            next_tick = now + period;
        }
    }

    running.store(false, Ordering::Release);
    log.info("采样线程已停止。");
}

fn effective_period(configured_ms: u64, hidden: bool) -> u64 {
    if hidden {
        configured_ms.max(HIDDEN_PERIOD_MS)
    } else {
        configured_ms
    }
}

fn tccg15_history_len(history: &Arc<Mutex<HistoryBuffer>>) -> usize {
    history.lock().map(|h| h.len()).unwrap_or(0)
}

fn apply_curves(session: &mut ThermalSession, settings: &AppSettings) {
    for fan in session.fans().to_vec() {
        if fan.role == tccg15_core::model::FanRole::Unknown {
            continue;
        }
        if settings.curve_enabled {
            session.set_curve(
                fan.fan_id,
                Some(settings::curve_for_role(settings, fan.role)),
            );
        } else {
            session.set_curve(fan.fan_id, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_command(
    command: EngineCommand,
    session: &mut ThermalSession,
    settings: &mut AppSettings,
    safe_mode: &mut bool,
    hidden: &mut bool,
    period: &mut u64,
    now_ms: u64,
    log: &Arc<Log>,
    diag: &Arc<Mutex<DiagState>>,
) {
    match command {
        EngineCommand::SetMode(mode) => {
            let ok = session.set_mode(now_ms, mode);
            {
                let mut d = diag.lock().unwrap_or_else(|p| p.into_inner());
                d.mode_write_seq = d.mode_write_seq.wrapping_add(1);
                d.mode_write_mode = Some(mode);
                d.mode_write_ok = Some(ok);
            }
            if ok {
                log.info(&format!("模式写入:{}", mode.display_name()));
            } else {
                log.info(&format!("模式写入失败:{}", mode.display_name()));
            }
        }
        EngineCommand::ApplySettings(next) => {
            *settings = *next;
            session.set_custom_speeds(
                settings.cpu_fan_speed as u32,
                settings.gpu_fan_speed as u32,
            );
            session.configure_fail_safe(settings::fail_safe_options(settings));
            session.set_history_enabled(settings.history_enabled);
            apply_curves(session, settings);
            *period = effective_period(settings.sample_period_ms as u64, *hidden);
            let _ = safe_mode;
        }
        EngineCommand::SetHidden(value) => {
            *hidden = value;
            *period = effective_period(settings.sample_period_ms as u64, *hidden);
        }
        EngineCommand::Stop => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_reports_whether_balanced_restore_was_confirmed() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("tccg15-engine-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let log = Arc::new(Log::open(dir.join("app.log")));
        let make = |backend| EngineOptions {
            backend,
            settings: AppSettings::default(),
            history: Arc::new(Mutex::new(HistoryBuffer::new(16))),
            cached_fans: vec![(50, vec![1]), (51, vec![6])],
            fans_cache_path: None,
            safe_mode: false,
            log: log.clone(),
            on_update: Box::new(|| {}),
        };

        assert!(
            spawn(make(Backend::Simulated { sine: true })).shutdown(),
            "a confirmed Balanced write must return true"
        );
        assert!(
            !spawn(make(Backend::Unavailable("test".into()))).shutdown(),
            "unavailable hardware must keep the dirty marker"
        );
    }

    #[test]
    fn set_mode_command_reports_hardware_result_to_host() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("tccg15-mode-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let log = Arc::new(Log::open(dir.join("app.log")));
        let handle = spawn(EngineOptions {
            backend: Backend::Simulated { sine: true },
            settings: AppSettings::default(),
            history: Arc::new(Mutex::new(HistoryBuffer::new(16))),
            cached_fans: vec![(50, vec![1]), (51, vec![6])],
            fans_cache_path: None,
            safe_mode: false,
            log,
            on_update: Box::new(|| {}),
        });
        handle.send(EngineCommand::SetMode(ThermalMode::Custom));
        let mut diag = handle.diag();
        for _ in 0..300 {
            diag = handle.diag();
            if diag.mode_write_seq > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(diag.mode_write_seq, 1);
        assert_eq!(diag.mode_write_mode, Some(ThermalMode::Custom));
        assert_eq!(diag.mode_write_ok, Some(true));
        assert!(handle.shutdown());
    }
}
