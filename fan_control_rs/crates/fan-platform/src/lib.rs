//! Windows 平台层：路径、单实例、任务计划自启、重启、主题读取、系统字体。

use fan_core::{AppSettings, load_settings_from_str, save_settings_to_str};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SYNCHRONIZATION_ACCESS_RIGHTS, SetEvent,
    WaitForSingleObject,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const AUTOSTART_TASK_NAME: &str = "MateBookFanControlRust";
const INSTANCE_MUTEX_NAME: &str = "Local\\MateBookFanControlRust";
const SHOW_EVENT_NAME: &str = "Local\\MateBookFanControlRustShow";

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("MateBookFanControl")
}

pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn log_path() -> PathBuf {
    data_dir().join("daemon.log")
}

pub fn rust_install_dir() -> PathBuf {
    data_dir().join("rust")
}

pub fn load_settings() -> AppSettings {
    let path = settings_path();
    let settings = match fs::read_to_string(&path) {
        Ok(text) => load_settings_from_str(&text),
        Err(_) => AppSettings::default(),
    };
    // 与旧 C# 版一致：加载后立即归一化并写回（版本迁移落盘）。
    let _ = save_settings(&settings);
    settings
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let text = save_settings_to_str(settings);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let temporary = path.with_file_name(format!(
        "settings.json.{}.{}.tmp",
        std::process::id(),
        millis
    ));
    fs::write(&temporary, text).map_err(|e| format!("写入设置临时文件失败: {e}"))?;
    fs::rename(&temporary, &path).map_err(|e| {
        let _ = fs::remove_file(&temporary);
        format!("保存设置失败: {e}")
    })
}

/// 单实例守卫：第一个实例持有互斥体和“显示窗口”事件。
pub struct InstanceGuard {
    mutex: HANDLE,
    show_event: HANDLE,
}

unsafe impl Send for InstanceGuard {}

impl InstanceGuard {
    /// 尝试成为唯一实例。已有实例时返回 None：
    /// - `signal_show = true`（用户主动打开界面）：通知已有实例显示主窗口；
    /// - `signal_show = false`（任务计划/开机后台启动）：静默退出，不弹窗口。
    pub fn acquire(signal_show: bool) -> Option<Self> {
        let mutex_name: Vec<u16> = INSTANCE_MUTEX_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let event_name: Vec<u16> = SHOW_EVENT_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let mutex = match CreateMutexW(None, false, windows::core::PCWSTR(mutex_name.as_ptr()))
            {
                Ok(handle) => handle,
                Err(_) => return None,
            };
            let already = GetLastError() == ERROR_ALREADY_EXISTS;
            if already {
                let _ = CloseHandle(mutex);
                if signal_show {
                    if let Ok(event) = OpenEventW(
                        SYNCHRONIZATION_ACCESS_RIGHTS(0x0002), // EVENT_MODIFY_STATE
                        false,
                        windows::core::PCWSTR(event_name.as_ptr()),
                    ) {
                        let _ = SetEvent(event);
                        let _ = CloseHandle(event);
                    }
                }
                return None;
            }
            let show_event = CreateEventW(
                None,
                false,
                false,
                windows::core::PCWSTR(event_name.as_ptr()),
            )
            .ok()?;
            Some(Self {
                mutex,
                show_event,
            })
        }
    }

    /// 第二个实例是否请求显示窗口。
    pub fn show_requested(&self) -> bool {
        unsafe { WaitForSingleObject(self.show_event, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.show_event);
            let _ = CloseHandle(self.mutex);
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    // 本机 schtasks 在部分环境下返回异常，这里统一用 PowerShell ScheduledTasks 模块查询。
    let script = format!(
        "if (Get-ScheduledTask -TaskName '{AUTOSTART_TASK_NAME}' -ErrorAction SilentlyContinue) {{ exit 0 }} else {{ exit 1 }}"
    );
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

pub fn enable_autostart(exe_path: &Path) -> Result<(), String> {
    // 用 PowerShell 的 ScheduledTasks 模块注册（实测本机 schtasks /Create 返回 -1）。
    // 登录触发 + HighestAvailable，与旧版 install_hardware_channel.ps1 的做法一致。
    let exe = exe_path.to_string_lossy().replace('\'', "''");
    let dir = exe_path
        .parent()
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();
    let script = format!(
        r#"$ErrorActionPreference='Stop'
$user=[Security.Principal.WindowsIdentity]::GetCurrent().Name
$action=New-ScheduledTaskAction -Execute '{exe}' -Argument '--background' -WorkingDirectory '{dir}'
$trigger=New-ScheduledTaskTrigger -AtLogOn -User $user
$principal=New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName '{name}' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Description 'MateBook D fan control (Rust) background autostart' -Force | Out-Null
"#,
        exe = exe,
        dir = dir,
        name = AUTOSTART_TASK_NAME
    );
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 PowerShell 注册任务计划失败: {e}"))?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "注册任务计划失败 rc={:?}: {} {}",
            output.status.code(),
            stdout.trim(),
            stderr.trim()
        ));
    }
    Ok(())
}

pub fn disable_autostart() -> Result<(), String> {
    let script = format!(
        "Unregister-ScheduledTask -TaskName '{AUTOSTART_TASK_NAME}' -Confirm:$false -ErrorAction SilentlyContinue"
    );
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 PowerShell 删除任务计划失败: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "删除任务计划失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// 启动时静默清理旧版（C# WPF + Python 代理）留下的自启项与其他遗留任务：
/// - 任务计划 `MateBookFanHardwareBroker`（旧管理员代理）；
/// - 当前用户 Run 键 `MateBookFanControlBackground`（旧 WPF 后台）；
/// - 旧版后台代理脚本不再需要，避免重启后又拉起 Python 进程。
pub fn cleanup_legacy() {
    let script = r#"Unregister-ScheduledTask -TaskName 'MateBookFanHardwareBroker' -Confirm:$false -ErrorAction SilentlyContinue
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'MateBookFanControlBackground' -ErrorAction SilentlyContinue
"#;
    let _ = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

/// 若设置里启用了开机自启但任务计划不存在（比如被手动删掉），自动补注册。
pub fn ensure_autostart(exe_path: &Path) {
    if !is_autostart_enabled() {
        let _ = enable_autostart(exe_path);
    }
}

pub fn reboot_now() -> Result<(), String> {
    Command::new("shutdown")
        .args(["/r", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("启动重启命令失败: {e}"))
}

/// 读取 HKCU\\...\\Personalize\\AppsUseLightTheme（用 reg.exe 避免寄存器 FFI 细节）。
pub fn system_prefers_light_theme() -> bool {
    let output = Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "/v",
            "AppsUseLightTheme",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            // 最后一段为 0x0/0x1
            let value = text
                .lines()
                .filter_map(|line| line.split_whitespace().last())
                .find(|token| token.starts_with("0x"));
            match value {
                Some("0x0") => false,
                Some(_) => true,
                None => true,
            }
        }
        _ => true,
    }
}

/// 从系统字体目录加载中文字体（不打包微软字体）。
pub fn load_cjk_font() -> Option<(String, Vec<u8>)> {
    for name in ["msyh.ttf", "Deng.ttf", "msyh.ttc"] {
        let path = Path::new(r"C:\Windows\Fonts").join(name);
        if let Ok(bytes) = fs::read(&path) {
            if !bytes.is_empty() {
                return Some((name.to_string(), bytes));
            }
        }
    }
    None
}

pub fn create_shortcut(shortcut_path: &Path, target: &Path) -> Result<(), String> {
    // 使用 PowerShell WScript.Shell 创建 .lnk
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Save()",
        shortcut_path.to_string_lossy().replace('\'', "''"),
        target.to_string_lossy().replace('\'', "''"),
        target
            .parent()
            .map(|p| p.to_string_lossy().replace('\'', "''"))
            .unwrap_or_default(),
        target.to_string_lossy().replace('\'', "''")
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 PowerShell 创建快捷方式失败: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "创建快捷方式失败: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}
