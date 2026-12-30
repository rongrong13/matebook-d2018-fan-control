#![windows_subsystem = "windows"]

//! 无管理员权限的“显示主窗口”启动器：
//! 1) 后台实例已在运行时，通过命名事件通知它显示窗口（不弹 UAC）；
//! 2) 没有后台实例时，用 ShellExecuteW 启动 MateBookFan.exe（由清单触发一次 UAC）。

use windows::Win32::System::Threading::{OpenEventW, SYNCHRONIZATION_ACCESS_RIGHTS, SetEvent};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() {
    // 可选：--page=curve|power|settings，让主窗口打开时直接切到指定页面。
    if let Some(page) = std::env::args()
        .find_map(|a| a.strip_prefix("--page=").map(|v| v.to_string()))
    {
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            let dir = std::path::PathBuf::from(base).join("MateBookFanControl");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(".show_page"), page);
        }
    }
    let event_name = wide("Local\\MateBookFanControlRustShow");
    unsafe {
        if let Ok(event) = OpenEventW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0002),
            false,
            PCWSTR(event_name.as_ptr()),
        ) {
            let _ = SetEvent(event);
            return;
        }
    }
    let exe_path = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.join("MateBookFan.exe")))
        .unwrap_or_else(|| std::path::PathBuf::from("MateBookFan.exe"));
    let exe_wide = wide(&exe_path.to_string_lossy());
    let verb = wide("open");
    unsafe {
        let result = ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(exe_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        if result.0 as isize <= 32 {
            eprintln!("无法启动 MateBookFan.exe（错误码 {}）", result.0 as isize);
            std::process::exit(1);
        }
    }
}
