//! 后台控制引擎：独立线程里按固定周期读 EC → 计算目标 → 必要时原子写入目标转速。
//! 状态保存在进程内共享快照中，UI/托盘直接读，不再经过 JSON 文件 IPC。

use fan_core::{AppSettings, Temperatures, desired_target};
use fan_hw::EcDevice;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// 快速守护周期：只读 2 字节目标值，发现被 EC 固件改掉就立刻写回（温度仍按 poll_ms 采样）。
const TARGET_GUARD_INTERVAL_MS: u64 = 12;
const GUARD_LOG_INTERVAL_SECS: u64 = 5;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub updated_at: f64,
    pub running: bool,
    pub port_ok: bool,
    pub mode: String,
    pub policy: String,
    pub selected_profile: String,
    pub requested_rpm: Option<i32>,
    pub applied_rpm: Option<i32>,
    pub target_readback: Option<i32>,
    pub firmware_target: Option<i32>,
    pub fan_rpm: Option<i32>,
    pub temperatures: Temperatures,
    pub max_temp: Option<i32>,
    pub firmware_floor_active: bool,
    pub hard_safety_active: bool,
    pub override_active: bool,
    pub last_error: Option<String>,
}

struct Shared {
    snapshot: RwLock<Snapshot>,
    settings: RwLock<AppSettings>,
    settings_version: AtomicU64,
    stop: AtomicBool,
    log_path: PathBuf,
}

pub struct Engine {
    shared: Arc<Shared>,
    join: Option<JoinHandle<()>>,
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn log_message(path: &std::path::Path, message: &str) {
    log_line(&path.to_path_buf(), message);
}

fn log_line(path: &PathBuf, message: &str) {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > LOG_MAX_BYTES {
            let old_path = path.with_file_name("daemon.old.log");
            let _ = fs::rename(path, old_path);
        }
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "{timestamp} {message}");
    }
}

impl Engine {
    pub fn start(settings: AppSettings, log_path: PathBuf) -> Self {
        let shared = Arc::new(Shared {
            snapshot: RwLock::new(Snapshot {
                running: true,
                mode: settings.mode.clone(),
                selected_profile: settings.selected_profile.clone(),
                policy: "startup".to_string(),
                updated_at: now_secs(),
                ..Snapshot::default()
            }),
            settings: RwLock::new(settings),
            settings_version: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            log_path,
        });
        let worker_shared = shared.clone();
        let join = std::thread::Builder::new()
            .name("fan-control".to_string())
            .spawn(move || run_loop(worker_shared))
            .ok();
        Self { shared, join }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared
            .snapshot
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn settings(&self) -> AppSettings {
        self.shared
            .settings
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn update_settings(&self, settings: AppSettings) {
        if let Ok(mut guard) = self.shared.settings.write() {
            *guard = settings;
        }
        self.shared.settings_version.fetch_add(1, Ordering::SeqCst);
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        if let Ok(mut snapshot) = self.shared.snapshot.write() {
            snapshot.running = false;
            snapshot.policy = "stopped".to_string();
            snapshot.override_active = false;
            snapshot.applied_rpm = None;
            snapshot.requested_rpm = None;
            snapshot.updated_at = now_secs();
        }
        log_line(&self.shared.log_path, "native controller stopped");
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if self.join.is_some() {
            self.stop();
        }
    }
}

fn sleep_interruptible(shared: &Shared, duration: Duration) {
    let deadline = std::time::Instant::now() + duration;
    while std::time::Instant::now() < deadline {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run_loop(shared: Arc<Shared>) {
    log_line(&shared.log_path, "native rust controller started");
    let mut device: Option<EcDevice> = None;
    let mut last_mode = String::new();
    let mut last_profile = String::new();
    let mut last_version: u64 = u64::MAX;
    let mut last_full_cycle: Option<Instant> = None;
    let mut current_target: Option<i32> = None;
    let mut last_guard_log: Option<Instant> = None;

    while !shared.stop.load(Ordering::SeqCst) {
        let version = shared.settings_version.load(Ordering::SeqCst);
        let settings = shared
            .settings
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let poll_ms = settings.poll_ms.clamp(50, 1000);
        let settings_changed = version != last_version;

        if settings_changed && (settings.mode != last_mode || settings.selected_profile != last_profile) {
            log_line(
                &shared.log_path,
                &format!(
                    "settings reloaded mode={} profile={} manual_rpm={}",
                    settings.mode, settings.selected_profile, settings.manual_rpm
                ),
            );
            last_mode = settings.mode.clone();
            last_profile = settings.selected_profile.clone();
        }

        if device.is_none() {
            match EcDevice::open() {
                Ok(ec) => device = Some(ec),
                Err(error) => {
                    let snapshot = Snapshot {
                        updated_at: now_secs(),
                        running: true,
                        port_ok: false,
                        mode: settings.mode.clone(),
                        policy: "error".to_string(),
                        selected_profile: settings.selected_profile.clone(),
                        last_error: Some(error.to_string()),
                        ..Snapshot::default()
                    };
                    publish(&shared, snapshot);
                    sleep_interruptible(&shared, Duration::from_millis(300));
                    continue;
                }
            }
        }

        let full_due = settings_changed
            || last_full_cycle
                .map(|t| t.elapsed() >= Duration::from_millis(poll_ms))
                .unwrap_or(true);

        let ec = device.as_ref().expect("device opened above");
        if full_due {
            let mut snapshot = Snapshot {
                updated_at: now_secs(),
                running: true,
                port_ok: false,
                mode: settings.mode.clone(),
                policy: "error".to_string(),
                selected_profile: settings.selected_profile.clone(),
                ..Snapshot::default()
            };
            match control_cycle(ec, &settings, &mut snapshot) {
                Ok(desired) => {
                    current_target = desired;
                    last_version = version;
                    last_full_cycle = Some(Instant::now());
                    publish(&shared, snapshot);
                }
                Err(error) => {
                    let message = error.to_string();
                    log_line(&shared.log_path, &format!("cycle error: {message}"));
                    snapshot.last_error = Some(message);
                    snapshot.policy = "error".to_string();
                    snapshot.port_ok = false;
                    device = None;
                    last_full_cycle = None;
                    current_target = None;
                    publish(&shared, snapshot);
                    sleep_interruptible(&shared, Duration::from_millis(200));
                    continue;
                }
            }
        } else if let Some(target) = current_target {
            // 快速守护：EC 固件每次把目标改回自己的曲线值时，最多 12ms 就被覆盖回去，
            // 避免短暂的高/低目标让风扇电机冲高或回落（表现为低↔高循环）。
            match ec.read_target_rpm() {
                Ok(current) if current != target => match ec.write_rpm(target) {
                    Ok(readback) => {
                        if let Ok(mut guard) = shared.snapshot.write() {
                            guard.firmware_target = Some(readback);
                            guard.target_readback = Some(readback);
                            guard.applied_rpm = Some(target);
                            guard.updated_at = now_secs();
                        }
                        let should_log = last_guard_log
                            .map(|t| t.elapsed().as_secs() >= GUARD_LOG_INTERVAL_SECS)
                            .unwrap_or(true);
                        if should_log {
                            last_guard_log = Some(Instant::now());
                            log_line(
                                &shared.log_path,
                                &format!("fast guard restored target {target} (firmware wrote {current})"),
                            );
                        }
                    }
                    Err(error) => {
                        log_line(&shared.log_path, &format!("guard write error: {error}"));
                        device = None;
                        last_full_cycle = None;
                        current_target = None;
                    }
                },
                Ok(_) => {}
                Err(error) => {
                    log_line(&shared.log_path, &format!("guard read error: {error}"));
                    device = None;
                    last_full_cycle = None;
                    current_target = None;
                }
            }
        }

        sleep_interruptible(&shared, Duration::from_millis(TARGET_GUARD_INTERVAL_MS));
    }

    log_line(&shared.log_path, "native rust controller loop exited");
}

fn publish(shared: &Shared, snapshot: Snapshot) {
    if let Ok(mut guard) = shared.snapshot.write() {
        *guard = snapshot;
    }
}

fn control_cycle(
    ec: &EcDevice,
    settings: &AppSettings,
    snapshot: &mut Snapshot,
) -> std::io::Result<Option<i32>> {
    let ec_state = ec.read_snapshot()?;
    let temperatures = Temperatures {
        cpu: ec_state.cpu,
        system: ec_state.system,
        gpu: ec_state.gpu,
        pch: ec_state.pch,
    };
    let desired = desired_target(settings, &temperatures, ec_state.firmware_target);

    let mut firmware_target = ec_state.firmware_target;
    let mut applied = None;
    let mut readback = Some(ec_state.firmware_target);

    if let Some(target) = desired.target {
        if ec_state.firmware_target != target {
            let written = ec.write_rpm(target)?;
            firmware_target = written;
            readback = Some(written);
            applied = Some(target);
        } else {
            applied = Some(target);
        }
    }

    snapshot.updated_at = now_secs();
    snapshot.running = true;
    snapshot.port_ok = true;
    snapshot.mode = settings.mode.clone();
    snapshot.policy = desired.policy.clone();
    snapshot.selected_profile = settings.selected_profile.clone();
    snapshot.requested_rpm = desired.target;
    snapshot.applied_rpm = applied;
    snapshot.target_readback = readback;
    snapshot.firmware_target = Some(firmware_target);
    snapshot.fan_rpm = Some(ec_state.fan_rpm);
    snapshot.temperatures = temperatures;
    snapshot.max_temp = Some(temperatures.max());
    snapshot.firmware_floor_active = desired.firmware_floor;
    snapshot.hard_safety_active = desired.hard_safety;
    snapshot.override_active = desired.target.is_some();
    snapshot.last_error = None;
    Ok(desired.target)
}
