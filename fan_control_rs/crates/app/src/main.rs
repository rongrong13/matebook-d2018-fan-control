#![windows_subsystem = "windows"]

use fan_hw::EcDevice;
use fan_platform::InstanceGuard;
use fan_engine::Engine;
use fan_ui::FanApp;
use std::time::Duration;

fn print_probe(count: usize) {
    match EcDevice::open() {
        Ok(device) => {
            for i in 0..count {
                match device.read_snapshot() {
                    Ok(s) => println!("{i:03} fan={} cpu={} system={} gpu={} pch={} target={} state=0x{:02X}",
                        s.fan_rpm, s.cpu, s.system, s.gpu, s.pch, s.firmware_target, s.state_byte),
                    Err(err) => {
                        eprintln!("read error: {err}");
                        std::process::exit(2);
                    }
                }
                if i + 1 < count {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        Err(err) => {
            eprintln!("open error: {err}");
            std::process::exit(1);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "probe") {
        let count = args
            .iter()
            .find_map(|a| a.strip_prefix("--count="))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1);
        print_probe(count);
        return;
    }
    if args.iter().any(|a| a == "write-test") {
        // 开发自测用：向 EC 目标寄存器写入一个安全范围内的 RPM（用于验证后台抢占速度）。
        let rpm = args
            .iter()
            .find_map(|a| a.strip_prefix("--rpm="))
            .and_then(|v| v.parse::<i32>().ok());
        match (rpm, EcDevice::open()) {
            (Some(rpm), Ok(device)) => match device.write_rpm(rpm) {
                Ok(readback) => {
                    println!("wrote rpm={rpm} readback={readback}");
                    let started = std::time::Instant::now();
                    loop {
                        if let Ok(current) = device.read_target_rpm() {
                            if current >= 2800 && current != rpm {
                                println!(
                                    "background restored rpm={current} after {:.0} ms",
                                    started.elapsed().as_secs_f64() * 1000.0
                                );
                                break;
                            }
                        }
                        if started.elapsed() > Duration::from_millis(2500) {
                            println!("background did NOT restore within 2500 ms");
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                Err(err) => {
                    eprintln!("write error: {err}");
                    std::process::exit(2);
                }
            },
            (None, _) => {
                eprintln!("usage: MateBookFan.exe write-test --rpm=4000");
                std::process::exit(2);
            }
            (_, Err(err)) => {
                eprintln!("open error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "power-apply") {
        // 命令行写入功耗墙（与界面“写入”按钮走同一逻辑）；示例：power-apply --preset=1.5 或 power-apply --watts=22.5
        let preset = args
            .iter()
            .find_map(|a| a.strip_prefix("--preset="))
            .map(|v| v.to_string());
        let watts = args
            .iter()
            .find_map(|a| a.strip_prefix("--watts="))
            .and_then(|v| v.parse::<f64>().ok());
        if preset.is_none() && watts.is_none() {
            eprintln!("usage: MateBookFan.exe power-apply --preset=1.5 | --watts=22.5");
            std::process::exit(2);
        }
        let result = if let Some(watts) = watts {
            fan_power::power_apply("custom", Some(watts))
        } else {
            fan_power::power_apply(preset.as_deref().unwrap_or(""), None)
        };
        match result {
            Ok(info) => println!("{}", serde_json::to_string_pretty(&info).unwrap_or_default()),
            Err(err) => {
                eprintln!("power apply error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "power-status") {
        match fan_power::power_read() {
            Ok(status) => println!("{}", serde_json::to_string_pretty(&status).unwrap_or_default()),
            Err(err) => {
                eprintln!("power read error: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--install-autostart") {
        let exe = std::env::current_exe().unwrap_or_default();
        match fan_platform::enable_autostart(&exe) {
            Ok(()) => println!("autostart installed: {}", fan_platform::AUTOSTART_TASK_NAME),
            Err(err) => {
                eprintln!("autostart install failed: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--uninstall-autostart") {
        match fan_platform::disable_autostart() {
            Ok(()) => println!("autostart removed"),
            Err(err) => {
                eprintln!("autostart remove failed: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    let background = args.iter().any(|a| a == "--background");
    // 后台启动（开机任务）遇到已有实例时静默退出，绝不能把窗口弹出来；
    // 只有用户主动运行（无 --background）才通知已有实例显示主窗口。
    let Some(guard) = InstanceGuard::acquire(!background) else {
        return;
    };

    let settings = fan_platform::load_settings();
    // 静默清掉旧版代理任务/Run 键；若启用自启但任务被人为删除则补注册。
    fan_platform::cleanup_legacy();
    if settings.auto_start {
        let exe = std::env::current_exe().unwrap_or_default();
        fan_platform::ensure_autostart(&exe);
    }
    let log_path = fan_platform::log_path();
    fan_engine::log_message(&log_path, &format!("app start background={background} args={args:?}"));
    let engine = Engine::start(settings, log_path);

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1080.0, 680.0])
        .with_min_inner_size([860.0, 560.0])
        .with_title("MateBook D 风扇控制")
        .with_visible(!background);
    if let Some(icon) = fan_ui::app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let result = eframe::run_native(
        "MateBookFan",
        options,
        Box::new(move |cc| {
            Ok(Box::new(FanApp::new(cc, engine, guard, background)))
        }),
    );
    if let Err(err) = result {
        eprintln!("启动界面失败: {err}");
        std::process::exit(1);
    }
}
