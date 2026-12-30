mod theme;

use eframe::egui;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, RichText, Sense, Stroke, Vec2,
};
use fan_core::power::{POWER_PRESETS, PowerStatus};
use fan_core::{
    AppSettings, CurvePoint, ProfileConfig, TEMPERATURE_NODES, evaluate_curve,
};
use fan_engine::{Engine, Snapshot};
use fan_platform::InstanceGuard;
use fan_power::{PowerApplyResult, power_apply, power_read};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use theme::*;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Curve,
    Power,
    Settings,
}

enum PowerMsg {
    Status(Result<PowerStatus, String>),
    Applied(Result<PowerApplyResult, String>),
}

struct Tray {
    _icon: TrayIcon,
    show_id: MenuId,
    firmware_id: MenuId,
    quit_id: MenuId,
}

const PROFILE_COLORS: [&str; 8] = [
    "#4E9BF0", "#3B7F8E", "#1F8A70", "#6D5AA8", "#B8551C", "#C04B35", "#E5A34D", "#EE7A6B",
];

pub struct FanApp {
    engine: Engine,
    guard: InstanceGuard,
    settings: AppSettings,
    page: Page,
    tray: Option<Tray>,
    window_visible: bool,
    quit: bool,
    dirty: bool,
    active_node: Option<usize>,
    message: Option<(String, Instant)>,
    power_status: Option<PowerStatus>,
    power_error: Option<String>,
    power_preset: String,
    power_custom_text: String,
    power_busy: bool,
    power_result: Option<String>,
    reboot_suggested: bool,
    confirm_power: bool,
    confirm_reboot: bool,
    confirm_delete_profile: bool,
    power_tx: Sender<PowerMsg>,
    power_rx: Receiver<PowerMsg>,
    auto_start_checked: bool,
    system_light: bool,
    last_theme_check: Instant,
    applied_dark: Option<bool>,
    fit_window: bool,
    background_start: bool,
    hidden_once: bool,
}

impl FanApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: Engine,
        guard: InstanceGuard,
        background: bool,
    ) -> Self {
        setup_fonts(&cc.egui_ctx);
        style_ctx(&cc.egui_ctx);
        let settings = engine.settings();
        let (power_tx, power_rx) = channel();
        let tx = power_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(PowerMsg::Status(power_read()));
        });
        let auto_start_checked = fan_platform::is_autostart_enabled();
        let system_light = fan_platform::system_prefers_light_theme();
        // 隐藏到托盘时 eframe 不会跑 UI pass，只调用 App::logic；
        // 需要从外部定期 request_repaint 唤醒事件循环，才能持续轮询托盘/单实例事件。
        let wake_ctx = cc.egui_ctx.clone();
        std::thread::Builder::new()
            .name("ui-wake".to_string())
            .spawn(move || loop {
                wake_ctx.request_repaint();
                std::thread::sleep(Duration::from_millis(100));
            })
            .ok();
        Self {
            engine,
            guard,
            settings,
            page: Page::Overview,
            tray: create_tray(),
            window_visible: !background,
            quit: false,
            dirty: false,
            active_node: None,
            message: None,
            power_status: None,
            power_error: None,
            power_preset: String::new(),
            power_custom_text: "30".to_string(),
            power_busy: false,
            power_result: None,
            reboot_suggested: false,
            confirm_power: false,
            confirm_reboot: false,
            confirm_delete_profile: false,
            power_tx,
            power_rx,
            auto_start_checked,
            system_light,
            last_theme_check: Instant::now(),
            applied_dark: None,
            fit_window: true,
            background_start: background,
            hidden_once: !background,
        }
    }

    fn set_message(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }

    fn save_and_apply(&mut self) {
        if let Err(err) = fan_platform::save_settings(&self.settings) {
            self.set_message(format!("保存设置失败：{err}"));
            return;
        }
        self.engine.update_settings(self.settings.clone());
        self.dirty = false;
    }

    fn set_firmware_mode(&mut self) {
        self.settings.mode = "firmware".to_string();
        self.save_and_apply();
        self.set_message("已交还固件自动控制");
    }

    fn set_profile_mode(&mut self, key: Option<String>) {
        if let Some(key) = key {
            if self.settings.profiles.contains_key(&key) {
                self.settings.selected_profile = key;
            }
        }
        self.settings.mode = "profile".to_string();
        self.save_and_apply();
        self.set_message("已切换档位并立即应用");
    }

    fn create_profile(&mut self) {
        let mut index = 1;
        let key = loop {
            let candidate = format!("custom{index}");
            if !self.settings.profiles.contains_key(&candidate) {
                break candidate;
            }
            index += 1;
        };
        let mut profile = ProfileConfig {
            name: format!("自定义档位 {index}"),
            description: "自建档位".to_string(),
            built_in: false,
            color: "#4E9BF0".to_string(),
            curve: TEMPERATURE_NODES
                .iter()
                .enumerate()
                .map(|(i, t)| CurvePoint {
                    temperature: *t,
                    rpm: 3600 + (i as i32) * 300,
                })
                .collect(),
        };
        fan_core::normalize_profile(&key, &mut profile);
        self.settings.profiles.insert(key.clone(), profile);
        self.settings.profile_order.push(key.clone());
        self.settings.selected_profile = key;
        self.settings.mode = "profile".to_string();
        self.dirty = true;
        self.page = Page::Curve;
        self.save_and_apply();
    }

    fn resolve_dark(&mut self) -> bool {
        match self.settings.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => {
                if self.last_theme_check.elapsed() > Duration::from_secs(2) {
                    self.system_light = fan_platform::system_prefers_light_theme();
                    self.last_theme_check = Instant::now();
                }
                !self.system_light
            }
        }
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        self.window_visible = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        if self.window_visible {
            self.window_visible = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    fn request_power_refresh(&mut self) {
        let tx = self.power_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(PowerMsg::Status(power_read()));
        });
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        let mut show = false;
        let mut firmware = false;
        let mut quit = false;
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if let Some(tray) = &self.tray {
                if event.id == tray.show_id {
                    show = true;
                } else if event.id == tray.firmware_id {
                    firmware = true;
                } else if event.id == tray.quit_id {
                    quit = true;
                }
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::DoubleClick { .. } => show = true,
                TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } => show = true,
                _ => {}
            }
        }
        if show {
            self.show_window(ctx);
        }
        if firmware {
            self.set_firmware_mode();
        }
        if quit {
            self.quit = true;
            self.engine.stop();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn poll_instance(&mut self, ctx: &egui::Context) {
        if self.guard.show_requested() {
            // 启动器可通过 --page=curve|power|settings 指定打开时显示的页面。
            if let Some(base) = std::env::var_os("LOCALAPPDATA") {
                let path = std::path::PathBuf::from(base)
                    .join("MateBookFanControl")
                    .join(".show_page");
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let _ = std::fs::remove_file(&path);
                    self.page = match text.trim() {
                        "curve" => Page::Curve,
                        "power" => Page::Power,
                        "settings" => Page::Settings,
                        _ => Page::Overview,
                    };
                }
            }
            self.show_window(ctx);
        }
    }

    fn poll_power(&mut self) {
        while let Ok(msg) = self.power_rx.try_recv() {
            match msg {
                PowerMsg::Status(Ok(status)) => {
                    if self.power_preset.is_empty() {
                        self.power_preset = if status.preset.is_empty() {
                            "1.5".to_string()
                        } else {
                            status.preset.clone()
                        };
                    }
                    self.power_error = None;
                    self.power_status = Some(status);
                    self.power_busy = false;
                }
                PowerMsg::Status(Err(err)) => {
                    self.power_error = Some(err);
                    self.power_busy = false;
                }
                PowerMsg::Applied(Ok(result)) => {
                    self.power_result = Some(format!(
                        "已写入：{} · PL1 {:.1} W · IMON {} · 约 {} W。重启后生效。出厂原始基线固定为 power_baseline_original.txt，不会重复备份。",
                        result.label,
                        result.pl1_mw as f64 / 1000.0,
                        result
                            .imon_pct
                            .map(|p| format!("{p}%"))
                            .unwrap_or_else(|| "混合".to_string()),
                        result
                            .effective_w
                            .map(|w| format!("{w:.1}"))
                            .unwrap_or_else(|| "?".to_string())
                    ));
                    self.reboot_suggested = true;
                    self.power_error = None;
                    self.power_busy = false;
                    self.request_power_refresh();
                }
                PowerMsg::Applied(Err(err)) => {
                    self.power_error = Some(err);
                    self.power_busy = false;
                }
            }
        }
    }
}

impl Drop for FanApp {
    fn drop(&mut self) {
        self.engine.stop();
    }
}

impl eframe::App for FanApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 后台启动时主动隐藏窗口；eframe/winit 在部分环境下 with_visible(false) 不生效。
        if self.background_start && !self.hidden_once {
            self.hidden_once = true;
            self.window_visible = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        self.poll_tray(ctx);
        self.poll_instance(ctx);
        self.poll_power();
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.background_start && !self.hidden_once {
            self.hidden_once = true;
            self.window_visible = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            return;
        }
        self.poll_tray(&ctx);
        self.poll_instance(&ctx);
        self.poll_power();

        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(&ctx);
        }

        let dark = self.resolve_dark();
        let palette = if dark {
            Palette::dark()
        } else {
            Palette::light()
        };
        if self.applied_dark != Some(dark) {
            ctx.set_visuals(palette.visuals());
            self.applied_dark = Some(dark);
        }
        // 首次显示时按当前显示器尺寸自适应窗口大小并居中（兼容竖屏/小分辨率远程桌面）。
        // 只在窗口已显示时做，避免隐藏在托盘的启动阶段发窗口命令导致窗口被弹出来。
        if self.fit_window && self.window_visible {
            let (monitor, inner) = ctx.input(|i| {
                let vp = i.viewport();
                (vp.monitor_size, vp.inner_rect)
            });
            if let Some(mon) = monitor {
                if mon.x > 1.0 && mon.y > 1.0 {
                    // egui 给出的 monitor_size 已是逻辑点（已乘过缩放），无需再除 pixels_per_point。
                    let mon_w = mon.x;
                    let mon_h = mon.y;
                    let width = 1180.0_f32.min((mon_w - 32.0).max(860.0));
                    let height = 700.0_f32.min((mon_h - 90.0).max(560.0));
                    let need_resize = inner
                        .map(|r| (r.width() - width).abs() > 24.0 || (r.height() - height).abs() > 24.0)
                        .unwrap_or(true);
                    if need_resize {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(width, height)));
                    }
                    let x = ((mon_w - width) * 0.5).max(8.0);
                    let y = ((mon_h - height - 40.0) * 0.5).max(8.0);
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
                    self.fit_window = false;
                }
            }
        }
        if let Some((_, at)) = &self.message {
            if at.elapsed() > Duration::from_secs(5) {
                self.message = None;
            }
        }

        let snapshot = self.engine.snapshot();
        self.draw(&ctx, ui, &palette, &snapshot);
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        let dark = self.applied_dark.unwrap_or(visuals.dark_mode);
        let palette = if dark {
            Palette::dark()
        } else {
            Palette::light()
        };
        palette.window_bg.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.stop();
    }
}

pub fn app_icon() -> Option<egui::IconData> {
    let icon_bytes = include_bytes!("../../../assets/icon.ico");
    let image = image::load_from_memory_with_format(icon_bytes, image::ImageFormat::Ico).ok()?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn create_tray() -> Option<Tray> {
    let icon_bytes = include_bytes!("../../../assets/icon.ico");
    let image = image::load_from_memory_with_format(icon_bytes, image::ImageFormat::Ico).ok()?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let icon = tray_icon::Icon::from_rgba(rgba.into_raw(), width, height).ok()?;
    let menu = Menu::new();
    let show = MenuItem::with_id("show", "显示主窗口", true, None);
    let firmware = MenuItem::with_id("firmware", "交还固件自动", true, None);
    let separator = tray_icon::menu::PredefinedMenuItem::separator();
    let quit = MenuItem::with_id("quit", "退出程序", true, None);
    menu.append(&show).ok()?;
    menu.append(&firmware).ok()?;
    menu.append(&separator).ok()?;
    menu.append(&quit).ok()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("MateBook D 风扇控制")
        .with_icon(icon)
        .build()
        .ok()?;
    Some(Tray {
        _icon: tray,
        show_id: show.id().clone(),
        firmware_id: firmware.id().clone(),
        quit_id: quit.id().clone(),
    })
}

fn policy_label(settings: &AppSettings, snapshot: &Snapshot) -> String {
    match snapshot.policy.as_str() {
        "manual" => "固定转速".to_string(),
        "firmware" => "交还固件".to_string(),
        "error" => "错误".to_string(),
        "startup" => "启动中".to_string(),
        "stopped" => "已停止".to_string(),
        "firmware_floor" => "固件较高目标".to_string(),
        other => settings
            .profiles
            .get(other)
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "档位曲线".to_string()),
    }
}

fn temperature_color(p: &Palette, temp: i32) -> Color32 {
    if temp >= 93 {
        p.danger
    } else if temp >= 85 {
        p.warning
    } else if temp >= 75 {
        Color32::from_rgb(210, 180, 90)
    } else {
        p.success
    }
}

impl FanApp {
    fn draw(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, p: &Palette, snapshot: &Snapshot) {
        let header = egui::Frame::new()
            .fill(p.window_bg)
            .inner_margin(egui::Margin::symmetric(18, 10));
        egui::Panel::top("header")
            .frame(header)
            .show(ui, |ui| {
                self.draw_header(ui, p, snapshot);
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left() - 18.0, rect.bottom() + 6.0),
                        egui::pos2(rect.right() + 18.0, rect.bottom() + 6.0),
                    ],
                    Stroke::new(1.0, p.border_soft),
                );
            });

        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(214.0)
            .frame(
                egui::Frame::new()
                    .fill(p.sidebar_bg)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ui, |ui| self.draw_sidebar(ui, p, snapshot));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.window_bg)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        Page::Overview => self.draw_overview(ui, p, snapshot),
                        Page::Curve => self.draw_curve_page(ui, p),
                        Page::Power => self.draw_power_page(ui, p),
                        Page::Settings => self.draw_settings_page(ui, p),
                    });
            });

        self.draw_confirm_windows(ctx, p);
    }

    fn draw_header(&mut self, ui: &mut egui::Ui, p: &Palette, snapshot: &Snapshot) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("MateBook Fan Control")
                        .size(17.0)
                        .strong()
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new("HUAWEI MateBook D 2018 · MRC-WX0 · 真实 EC 控制")
                        .size(10.5)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("隐藏到托盘").clicked() {
                    let ctx = ui.ctx().clone();
                    self.hide_window(&ctx);
                }
                let (dot, status_text) = if !snapshot.running {
                    (p.warning, "后台已停止".to_string())
                } else if !snapshot.port_ok {
                    (p.danger, "EC 离线".to_string())
                } else if snapshot.override_active {
                    (p.success, "EC 在线 · 正在接管".to_string())
                } else {
                    (p.accent, "EC 在线 · 固件控制".to_string())
                };
                pill(ui, p, dot, &status_text);
                let temp = snapshot.max_temp.unwrap_or(0);
                pill(
                    ui,
                    p,
                    temperature_color(p, temp),
                    &format!("最高 {}°C", snapshot.max_temp.map(|v| v.to_string()).unwrap_or_else(|| "—".to_string())),
                );
                pill(
                    ui,
                    p,
                    p.accent,
                    &format!(
                        "{} RPM",
                        snapshot
                            .fan_rpm
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "—".to_string())
                    ),
                );
            });
        });
    }

    fn draw_sidebar(&mut self, ui: &mut egui::Ui, p: &Palette, snapshot: &Snapshot) {
        // 品牌区
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(36.0, 36.0), Sense::hover());
            ui.painter().rect_filled(rect, 10.0, p.accent_soft);
            draw_icon(
                ui.painter(),
                egui::Rect::from_center_size(rect.center(), Vec2::new(22.0, 22.0)),
                IconKind::FanLogo,
                p.accent,
            );
            ui.vertical(|ui| {
                ui.label(RichText::new("MateBook Fan").size(14.0).strong().color(p.text_primary));
                ui.label(RichText::new("Rust Native · v0.1").size(10.0).color(p.text_muted));
            });
        });
        ui.add_space(14.0);
        section_title(ui, p, "导航");
        ui.add_space(4.0);

        for (page, label, icon) in [
            (Page::Overview, "控制面板", IconKind::Overview),
            (Page::Curve, "曲线调校", IconKind::Curve),
            (Page::Power, "功耗墙", IconKind::Power),
            (Page::Settings, "设置", IconKind::Settings),
        ] {
            let selected = self.page == page;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let fill = if selected {
                p.selected_bg
            } else if resp.hovered() {
                p.card_hover
            } else {
                Color32::TRANSPARENT
            };
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(rect, CornerRadius::same(9), fill);
            }
            if selected {
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(
                        egui::pos2(rect.left(), rect.top() + 8.0),
                        Vec2::new(3.0, rect.height() - 16.0),
                    ),
                    2.0,
                    p.accent,
                );
            }
            draw_icon(
                ui.painter(),
                egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 24.0, rect.center().y),
                    Vec2::new(18.0, 18.0),
                ),
                icon,
                if selected { p.accent } else { p.text_secondary },
            );
            ui.painter().text(
                egui::pos2(rect.left() + 44.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.5),
                if selected { p.text_primary } else { p.text_secondary },
            );
            if resp.clicked() {
                self.page = page;
            }
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        section_title(ui, p, "当前状态");
        ui.add_space(4.0);

        let mode_text = match snapshot.mode.as_str() {
            "manual" => format!("固定 {} RPM", snapshot.requested_rpm.unwrap_or(self.settings.manual_rpm)),
            "firmware" => "交还固件自动".to_string(),
            _ => format!("档位 · {}", policy_label(&self.settings, snapshot)),
        };
        egui::Frame::new()
            .fill(p.card_bg)
            .stroke(Stroke::new(1.0, p.border_soft))
            .corner_radius(12)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(mode_text).size(12.5).strong().color(p.text_primary));
                let target = snapshot
                    .requested_rpm
                    .map(|v| format!("目标 {v} RPM"))
                    .unwrap_or_else(|| "软件未写入".to_string());
                ui.label(RichText::new(target).size(11.0).color(p.text_secondary));
                if snapshot.hard_safety_active {
                    ui.label(RichText::new("● 高温保护已触发").size(10.5).color(p.warning));
                } else if snapshot.firmware_floor_active {
                    ui.label(RichText::new("● 采用固件较高目标").size(10.5).color(p.accent));
                }
                ui.add_space(4.0);
                if self.settings.mode == "firmware" {
                    if ui.button("恢复档位曲线").clicked() {
                        self.set_profile_mode(None);
                    }
                } else if ui.button("交还固件自动").clicked() {
                    self.set_firmware_mode();
                }
            });
        if let Some((message, _)) = &self.message {
            ui.add_space(6.0);
            ui.label(RichText::new(message).size(10.5).color(p.accent));
        }

        // 底部版本信息
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.label(RichText::new("WinRing0 · ITE IT8987").size(9.5).color(p.text_muted));
            ui.label(RichText::new("单进程管理员模式 · 比例 125%").size(9.5).color(p.text_muted));
        });
    }

    fn draw_overview(&mut self, ui: &mut egui::Ui, p: &Palette, snapshot: &Snapshot) {
        let max_temp = snapshot.max_temp.unwrap_or(0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("控制面板").size(20.0).strong().color(p.text_primary));
                ui.label(
                    RichText::new("实时状态 · 档位切换 · 固定转速")
                        .size(11.0)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("＋ 新建档位").clicked() {
                    self.create_profile();
                }
                if self.dirty {
                    ui.label(RichText::new("● 有未保存修改").size(11.0).color(p.warning));
                }
            });
        });
        ui.add_space(6.0);

        // 总览卡片
        let fan = snapshot
            .fan_rpm
            .map(|v| v.to_string())
            .unwrap_or_else(|| "—".to_string());
        let applied = snapshot
            .applied_rpm
            .or(snapshot.requested_rpm)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "—".to_string());
        let firmware_target = snapshot
            .firmware_target
            .map(|v| format!("固件目标 {v} RPM · 回读 {}", snapshot.target_readback.unwrap_or(v)))
            .unwrap_or_else(|| "等待 EC 反馈".to_string());
        let safety_text = if snapshot.hard_safety_active {
            "高温保护已触发"
        } else if snapshot.firmware_floor_active {
            "采用固件较高目标"
        } else {
            "高温保护待命"
        };
        let fan_frac = snapshot
            .fan_rpm
            .map(|v| ((v - 2800) as f32 / 2800.0).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let temp_frac = ((max_temp - 40) as f32 / 60.0).clamp(0.0, 1.0);

        ui.columns(4, |cols| {
            stat_card(
                &mut cols[0],
                p,
                "实时风扇转速",
                &fan,
                "RPM",
                "EC 测速寄存器 0x0354/55",
                Some((fan_frac, p.accent)),
            );
            stat_card(
                &mut cols[1],
                p,
                "最高温度",
                &max_temp.to_string(),
                "°C",
                "CPU / 主板 / GPU / PCH 取最大",
                Some((temp_frac, temperature_color(p, max_temp))),
            );
            stat_card(
                &mut cols[2],
                p,
                "当前应用目标",
                &applied,
                "RPM",
                safety_text,
                Some((
                    snapshot
                        .requested_rpm
                        .map(|v| ((v - 2800) as f32 / 2800.0).clamp(0.0, 1.0))
                        .unwrap_or(0.0),
                    p.success,
                )),
            );
            stat_card(
                &mut cols[3],
                p,
                "控制后端",
                "Rust",
                "直接 EC",
                &firmware_target,
                None,
            );
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "温度  CPU {}°C  ·  主板 {}°C  ·  GPU {}°C  ·  PCH {}°C      策略：{}",
                snapshot.temperatures.cpu,
                snapshot.temperatures.system,
                snapshot.temperatures.gpu,
                snapshot.temperatures.pch,
                policy_label(&self.settings, snapshot),
            ))
            .size(11.5)
            .color(p.text_secondary),
        );
        if let Some(err) = &snapshot.last_error {
            ui.label(RichText::new(format!("错误：{err}")).size(11.0).color(p.danger));
        }

        ui.add_space(8.0);

        // 运行模式三选一
        let mode = self.settings.mode.clone();
        let selected_profile_name = self
            .settings
            .profiles
            .get(&self.settings.selected_profile)
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "未选择".to_string());
        let mut mode_action: Option<&'static str> = None;
        ui.columns(3, |cols| {
            if mode_tile(
                &mut cols[0],
                p,
                IconKind::Curve,
                "档位曲线",
                &format!("当前档位：{selected_profile_name}"),
                mode == "profile",
            )
            .clicked()
            {
                mode_action = Some("profile");
            }
            if mode_tile(
                &mut cols[1],
                p,
                IconKind::Overview,
                "固定转速",
                "锁定一个恒定转速运行",
                mode == "manual",
            )
            .clicked()
            {
                mode_action = Some("manual");
            }
            if mode_tile(
                &mut cols[2],
                p,
                IconKind::FanLogo,
                "交还固件",
                "停止覆盖，由 EC 固件自主调速",
                mode == "firmware",
            )
            .clicked()
            {
                mode_action = Some("firmware");
            }
        });
        match mode_action {
            Some("profile") => self.set_profile_mode(None),
            Some("manual") => {
                self.settings.mode = "manual".to_string();
                self.save_and_apply();
                self.set_message("已切换为固定转速");
            }
            Some("firmware") => self.set_firmware_mode(),
            _ => {}
        }

        if self.settings.mode == "manual" {
            ui.add_space(4.0);
            card_frame(p)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("固定转速").size(12.5).strong().color(p.text_secondary));
                        ui.add(
                            egui::Slider::new(&mut self.settings.manual_rpm, 3000..=5500)
                                .show_value(false)
                                .clamping(egui::SliderClamping::Always),
                        );
                        ui.add(
                            egui::DragValue::new(&mut self.settings.manual_rpm)
                                .range(3000..=5500)
                                .speed(20)
                                .suffix(" RPM"),
                        );
                        if primary_button(ui, p, "应用", true).clicked() {
                            self.settings.mode = "manual".to_string();
                            self.save_and_apply();
                            self.set_message("已应用固定转速");
                        }
                    });
                });
        } else if self.settings.mode == "firmware" {
            ui.add_space(2.0);
            ui.label(
                RichText::new("已交还固件：软件停止写入，EC 固件会在约 1–2 秒内按自带曲线接管。")
                    .size(11.0)
                    .color(p.text_secondary),
            );
        } else {
            ui.add_space(2.0);
            ui.label(
                RichText::new("点击下方档位卡片立即切换并应用；曲线细节可在“曲线调校”页拖动调整。")
                    .size(11.0)
                    .color(p.text_muted),
            );
        }

        ui.add_space(8.0);

        // 档位卡片网格
        ui.horizontal(|ui| {
            ui.label(RichText::new("调速档位").size(14.0).strong().color(p.text_primary));
            ui.label(RichText::new(format!("{} 个档位", self.settings.profiles.len())).size(11.0).color(p.text_muted));
        });
        ui.add_space(2.0);
        let order = self.settings.profile_order.clone();
        let gap = 10.0;
        let cell_w = ((ui.available_width() - gap - 24.0) / 2.0).max(200.0);
        let mut clicked_profile: Option<String> = None;
        let mut new_clicked = false;
        egui::Grid::new("profile_grid")
            .num_columns(2)
            .spacing(Vec2::new(gap, gap))
            .show(ui, |ui| {
                let mut index = 0;
                for key in &order {
                    let Some(profile) = self.settings.profiles.get(key) else { continue };
                    let selected = self.settings.mode == "profile" && self.settings.selected_profile == *key;
                    let resp = profile_card(ui, p, profile, selected, cell_w);
                    if resp.clicked() {
                        clicked_profile = Some(key.clone());
                    }
                    index += 1;
                    if index % 2 == 0 {
                        ui.end_row();
                    }
                }
                if index % 2 == 0 {
                    // 新建卡另起一行
                }
                let resp = new_profile_card(ui, p, cell_w);
                if resp.clicked() {
                    new_clicked = true;
                }
            });
        if let Some(key) = clicked_profile {
            self.set_profile_mode(Some(key));
        }
        if new_clicked {
            self.create_profile();
        }
    }

    fn draw_curve_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("曲线调校").size(20.0).strong().color(p.text_primary));
                ui.label(
                    RichText::new("温度—转速曲线 · 拖动节点上下调整 · 单调三次平滑插值")
                        .size(11.0)
                        .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let current_name = self
                    .settings
                    .profiles
                    .get(&self.settings.selected_profile)
                    .map(|profile| profile.name.clone())
                    .unwrap_or_else(|| "未选择".to_string());
                egui::ComboBox::from_id_salt("curve_profile_combo")
                    .selected_text(current_name)
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        let keys = self.settings.profile_order.clone();
                        for key in keys {
                            if let Some(profile) = self.settings.profiles.get(&key) {
                                if ui
                                    .selectable_label(self.settings.selected_profile == key, &profile.name)
                                    .clicked()
                                {
                                    self.settings.selected_profile = key.clone();
                                    self.settings.mode = "profile".to_string();
                                    self.save_and_apply();
                                }
                            }
                        }
                    });
                ui.label(RichText::new("编辑档位").size(11.5).color(p.text_muted));
            });
        });
        ui.add_space(6.0);

        let selected_key = self.settings.selected_profile.clone();
        let Some(mut profile) = self.settings.profiles.get(&selected_key).cloned() else {
            ui.label("未选择档位");
            return;
        };
        let profile_color = hex(&profile.color);
        let mut changed = false;

        let total_w = ui.available_width();
        let editor_w = 256.0;
        let chart_w = (total_w - editor_w - 12.0).max(320.0);
        ui.horizontal_top(|ui| {
            // 左侧图表卡片
            card_frame(p)
                .inner_margin(14)
                .show(ui, |ui| {
                    ui.set_width(chart_w - 28.0);
                    ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} 曲线", profile.name)).size(13.0).strong().color(p.text_primary));
                        ui.label(RichText::new("拖动圆点调整转速").size(10.5).color(p.text_muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let first = profile.curve.first().map(|c| c.rpm).unwrap_or(0);
                            let last = profile.curve.last().map(|c| c.rpm).unwrap_or(0);
                            ui.label(RichText::new(format!("{first} → {last} RPM")).size(11.0).color(p.text_secondary));
                        });
                    });
                    ui.add_space(4.0);
                    let (response, painter) = ui.allocate_painter(
                        Vec2::new(ui.available_width(), 380.0),
                        Sense::click_and_drag(),
                    );
                    let rect = response.rect;
                    let plot = egui::Rect::from_min_max(
                        rect.min + Vec2::new(46.0, 18.0),
                        rect.max - Vec2::new(14.0, 26.0),
                    );
                    let t_min = 45.0f64;
                    let t_max = 100.0f64;
                    let r_min = 2800.0f64;
                    let r_max = 5600.0f64;
                    let to_x = |t: f64| plot.left() + ((t - t_min) / (t_max - t_min)) as f32 * plot.width();
                    let to_y = |rpm: f64| plot.bottom() - ((rpm - r_min) / (r_max - r_min)) as f32 * plot.height();
                    let from_y = |y: f32| {
                        let ratio = ((plot.bottom() - y) / plot.height()) as f64;
                        r_min + ratio * (r_max - r_min)
                    };

                    // 横向网格与 Y 轴标签
                    for rpm in (3000..=5500).step_by(500) {
                        let y = to_y(rpm as f64);
                        painter.line_segment(
                            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                            Stroke::new(1.0, p.chart_grid),
                        );
                        painter.text(
                            egui::pos2(plot.left() - 8.0, y),
                            Align2::RIGHT_CENTER,
                            rpm.to_string(),
                            FontId::proportional(10.5),
                            p.text_muted,
                        );
                    }
                    // 纵向网格与 X 轴标签
                    for temp in (50..=100).step_by(10) {
                        let x = to_x(temp as f64);
                        painter.line_segment(
                            [egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
                            Stroke::new(1.0, p.chart_grid),
                        );
                        painter.text(
                            egui::pos2(x, plot.bottom() + 8.0),
                            Align2::CENTER_TOP,
                            format!("{temp}°C"),
                            FontId::proportional(10.5),
                            p.text_muted,
                        );
                    }
                    painter.line_segment(
                        [egui::pos2(plot.left(), plot.bottom()), egui::pos2(plot.right(), plot.bottom())],
                        Stroke::new(1.2, p.chart_axis),
                    );

                    // 曲线与渐变填充
                    let mut points: Vec<egui::Pos2> = Vec::new();
                    let mut temp = t_min;
                    while temp <= t_max + 0.01 {
                        let rpm = evaluate_curve(&profile.curve, temp);
                        points.push(egui::pos2(to_x(temp), to_y(rpm)));
                        temp += 0.5;
                    }
                    let fill_color = Color32::from_rgba_unmultiplied(
                        profile_color.r(),
                        profile_color.g(),
                        profile_color.b(),
                        34,
                    );
                    for pair in points.windows(2) {
                        let quad = vec![
                            pair[0],
                            pair[1],
                            egui::pos2(pair[1].x, plot.bottom()),
                            egui::pos2(pair[0].x, plot.bottom()),
                        ];
                        painter.add(egui::Shape::convex_polygon(
                            quad,
                            fill_color,
                            Stroke::NONE,
                        ));
                    }
                    painter.add(egui::Shape::line(points, Stroke::new(2.6, profile_color)));

                    // 节点交互
                    if response.drag_started() || response.clicked() {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let mut nearest: Option<(usize, f32)> = None;
                            for (index, point) in profile.curve.iter().enumerate() {
                                let node = egui::pos2(
                                    to_x(point.temperature as f64),
                                    to_y(point.rpm as f64),
                                );
                                let distance = node.distance(pos);
                                if nearest.map(|(_, d)| distance < d).unwrap_or(true) {
                                    nearest = Some((index, distance));
                                }
                            }
                            if let Some((index, distance)) = nearest {
                                if distance <= 28.0 {
                                    self.active_node = Some(index);
                                }
                            }
                        }
                    }
                    if response.dragged() {
                        if let (Some(index), Some(pos)) = (self.active_node, response.interact_pointer_pos()) {
                            if let Some(point) = profile.curve.get_mut(index) {
                                let rpm = (from_y(pos.y).round() as i32 / 10 * 10).clamp(3000, 5500);
                                if point.rpm != rpm {
                                    point.rpm = rpm;
                                    changed = true;
                                }
                            }
                        }
                    }
                    if response.drag_stopped() {
                        self.active_node = None;
                    }
                    for (index, point) in profile.curve.iter().enumerate() {
                        let node = egui::pos2(
                            to_x(point.temperature as f64),
                            to_y(point.rpm as f64),
                        );
                        let active = self.active_node == Some(index);
                        let radius = if active { 8.5 } else { 6.5 };
                        if active {
                            painter.circle_filled(node, radius + 4.0, Color32::from_rgba_unmultiplied(
                                profile_color.r(), profile_color.g(), profile_color.b(), 70));
                        }
                        painter.circle_filled(node, radius, profile_color);
                        painter.circle_stroke(
                            node,
                            radius,
                            Stroke::new(2.0, if active { Color32::WHITE } else { p.card_bg }),
                        );
                        painter.text(
                            egui::pos2(node.x, node.y - radius - 6.0),
                            Align2::CENTER_BOTTOM,
                            point.rpm.to_string(),
                            FontId::proportional(10.5),
                            p.text_secondary,
                        );
                    }
                    });
                });

            ui.add_space(12.0);

            // 右侧编辑卡片
            card_frame(p)
                .inner_margin(14)
                .show(ui, |ui| {
                    ui.set_width(editor_w - 28.0);
                    ui.vertical(|ui| {
                    ui.label(RichText::new("档位信息").size(13.0).strong().color(p.text_primary));
                    ui.add_space(4.0);

                    let mut name = profile.name.clone();
                    ui.label(RichText::new("名称").size(10.5).color(p.text_muted));
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).changed() {
                        profile.name = name;
                        changed = true;
                    }
                    let mut desc = profile.description.clone();
                    ui.label(RichText::new("备注").size(10.5).color(p.text_muted));
                    if ui
                        .add(egui::TextEdit::multiline(&mut desc).desired_rows(2).desired_width(f32::INFINITY))
                        .changed()
                    {
                        profile.description = desc;
                        changed = true;
                    }

                    ui.add_space(2.0);
                    ui.label(RichText::new("主题色").size(10.5).color(p.text_muted));
                    ui.horizontal_wrapped(|ui| {
                        for color_hex in PROFILE_COLORS {
                            let color = hex(color_hex);
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let selected = profile.color.eq_ignore_ascii_case(color_hex);
                            ui.painter().circle_filled(rect.center(), 7.0, color);
                            if selected {
                                ui.painter().circle_stroke(rect.center(), 9.5, Stroke::new(1.8, p.text_primary));
                            }
                            if resp.clicked() && !selected {
                                profile.color = color_hex.to_string();
                                changed = true;
                            }
                        }
                    });

                    ui.add_space(4.0);
                    ui.label(RichText::new("温度节点（RPM）").size(10.5).color(p.text_muted));
                    egui::Grid::new("curve_nodes_grid")
                        .num_columns(4)
                        .spacing(Vec2::new(6.0, 5.0))
                        .show(ui, |ui| {
                            for (index, (temp_node, point)) in TEMPERATURE_NODES
                                .iter()
                                .zip(profile.curve.iter_mut())
                                .enumerate()
                            {
                                ui.label(
                                    RichText::new(format!("{}°C", temp_node))
                                        .size(11.0)
                                        .color(p.text_secondary),
                                );
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut point.rpm)
                                            .range(3000..=5500)
                                            .speed(10),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                                if (index + 1) % 2 == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                    // Grid 用两列 × 六行更整齐
                    ui.label(
                        RichText::new(format!(
                            "当前：{}°C {} → {}°C {} RPM",
                            profile.curve.first().map(|c| c.temperature).unwrap_or(50),
                            profile.curve.first().map(|c| c.rpm).unwrap_or(0),
                            profile.curve.last().map(|c| c.temperature).unwrap_or(95),
                            profile.curve.last().map(|c| c.rpm).unwrap_or(0),
                        ))
                        .size(10.0)
                        .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                    if primary_button(ui, p, "保存并应用", true).clicked() {
                        self.settings.profiles.insert(selected_key.clone(), profile.clone());
                        self.settings.mode = "profile".to_string();
                        self.save_and_apply();
                        self.set_message("已保存曲线并应用到后台");
                    }
                    ui.horizontal(|ui| {
                        if ui.button("重新载入").clicked() {
                            self.settings = fan_platform::load_settings();
                            self.engine.update_settings(self.settings.clone());
                            self.dirty = false;
                            self.set_message("已从磁盘重新载入设置");
                        }
                        if !profile.built_in && danger_button(ui, p, "删除档位").clicked() {
                            self.confirm_delete_profile = true;
                        }
                    });
                    if self.dirty {
                        ui.label(RichText::new("● 修改仅预览中，点“保存并应用”写入磁盘").size(10.0).color(p.warning));
                    }
                    });
                });
        });

        if changed {
            self.settings.profiles.insert(selected_key.clone(), profile);
            self.dirty = true;
            if self.settings.mode == "profile" && self.settings.selected_profile == selected_key {
                self.engine.update_settings(self.settings.clone());
            }
        }
    }

    fn draw_power_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.vertical(|ui| {
            ui.label(RichText::new("功耗墙").size(20.0).strong().color(p.text_primary));
            ui.label(
                RichText::new("BIOS NVRAM · 写入 CpuSetup 的 PL1 与 IMON Slope · 重启后生效")
                    .size(11.0)
                    .color(p.text_muted),
            );
        });
        ui.add_space(8.0);

        let total_w = ui.available_width();
        let left_w = (total_w * 0.36).clamp(258.0, 330.0);
        let right_w = (total_w - left_w - 12.0).max(300.0);

        ui.horizontal_top(|ui| {
            // 左：当前状态
            card_frame(p)
                .inner_margin(16)
                .show(ui, |ui| {
                    ui.set_width(left_w - 32.0);
                    ui.vertical(|ui| {
                    section_title(ui, p, "当前 BIOS 设置");
                    if let Some(status) = &self.power_status {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&status.ratio_label)
                                    .size(36.0)
                                    .strong()
                                    .color(p.accent),
                            );
                            ui.vertical(|ui| {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(if status.preset.is_empty() {
                                        "自定义设置"
                                    } else {
                                        "内置预设"
                                    })
                                    .size(11.0)
                                    .color(p.text_secondary),
                                );
                                ui.label(RichText::new("重启后生效").size(10.5).color(p.text_muted));
                            });
                        });
                        ui.add_space(6.0);
                        power_info_row(
                            ui,
                            p,
                            "PL1 长时功耗限制",
                            &format!("{:.1} W", status.pl1_mw as f64 / 1000.0),
                        );
                        power_info_row(
                            ui,
                            p,
                            "IMON Slope",
                            &status
                                .imon_pct
                                .map(|v| format!("{v}%"))
                                .unwrap_or_else(|| format!("混合 {}", status.imon_bytes.join(" "))),
                        );
                        power_info_row(
                            ui,
                            p,
                            "实际等效功耗",
                            &status
                                .effective_w
                                .map(|v| format!("约 {v:.1} W"))
                                .unwrap_or_else(|| "—".to_string()),
                        );
                        ui.add_space(8.0);
                        let watts = status.effective_w.unwrap_or(15.0).clamp(15.0, 40.0) as f32;
                        let frac = (watts - 15.0) / 25.0;
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
                        ui.painter().rect_filled(rect, 4.0, p.input_bg);
                        let mut bar = rect;
                        bar.set_width((rect.width() * frac).max(6.0));
                        ui.painter().rect_filled(bar, 4.0, p.accent);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("15 W").size(10.0).color(p.text_muted));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new("40 W").size(10.0).color(p.text_muted));
                            });
                        });
                    } else if let Some(err) = &self.power_error {
                        ui.add_space(10.0);
                        ui.label(RichText::new("读取失败").size(14.0).strong().color(p.danger));
                        ui.label(RichText::new(err).size(11.0).color(p.text_secondary));
                        if ui.button("重试读取").clicked() {
                            self.power_busy = true;
                            self.request_power_refresh();
                        }
                    } else {
                        ui.add_space(24.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("正在读取 BIOS NVRAM…").size(12.5).color(p.text_secondary));
                        });
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("出厂基线备份（唯一一份）")
                            .size(10.5)
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(r"C:\t\h2ouve\power_baseline_original.txt")
                            .font(FontId::monospace(10.5))
                            .color(p.text_secondary),
                    );
                    });
                });

            ui.add_space(12.0);

            // 右：写入新档位
            card_frame(p)
                .inner_margin(16)
                .show(ui, |ui| {
                    ui.set_width(right_w - 32.0);
                    ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        section_title(ui, p, "写入新档位");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let busy = self.power_busy;
                            if ui.add_enabled(!busy, egui::Button::new("刷新读取")).clicked() {
                                self.power_busy = true;
                                self.request_power_refresh();
                            }
                            if busy {
                                ui.spinner();
                            }
                        });
                    });
                    ui.add_space(4.0);
                    let selected = self.power_preset.clone();
                    let cols = 4;
                    let gap = 8.0;
                    let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).max(64.0);
                    let mut chosen = selected.clone();
                    egui::Grid::new("power_presets_grid")
                        .num_columns(cols as usize)
                        .spacing(Vec2::new(gap, gap))
                        .show(ui, |ui| {
                            for (i, preset) in POWER_PRESETS.iter().enumerate() {
                                let pct = if preset.imon_byte == 0 { 100 } else { preset.imon_byte as i32 };
                                let eff = 15000.0 * 100.0 / pct as f64 / 1000.0;
                                let resp = preset_tile(
                                    ui,
                                    p,
                                    preset.key,
                                    &format!("约 {eff:.1} W"),
                                    tile_w,
                                    chosen == preset.key,
                                );
                                if resp.clicked() {
                                    chosen = preset.key.to_string();
                                }
                                if (i + 1) % cols == 0 {
                                    ui.end_row();
                                }
                            }
                            let custom_selected = chosen == "custom";
                            let resp = preset_tile(ui, p, "自定义", "15–40 W", tile_w, custom_selected);
                            if resp.clicked() {
                                chosen = "custom".to_string();
                            }
                        });
                    if chosen != self.power_preset {
                        self.power_preset = chosen;
                    }
                    ui.add_space(6.0);
                    if self.power_preset == "custom" {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("目标有效功率").size(12.0).color(p.text_secondary));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.power_custom_text)
                                    .desired_width(64.0),
                            );
                            ui.label(RichText::new("W（15–40）").size(12.0).color(p.text_muted));
                        });
                    }
                    ui.add_space(2.0);
                    if let Some(line) = self.power_preview_line() {
                        ui.label(RichText::new(line).size(11.5).color(p.text_secondary));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, p, "写入功耗墙", !self.power_busy).clicked() {
                            self.confirm_power = true;
                        }
                        ui.label(
                            RichText::new("写入前会回读校验；不会生成多余备份文件")
                                .size(10.5)
                                .color(p.text_muted),
                        );
                    });
                    if let Some(err) = &self.power_error {
                        if self.power_status.is_some() {
                            ui.label(RichText::new(format!("错误：{err}")).size(11.0).color(p.danger));
                        }
                    }
                    if let Some(result) = &self.power_result {
                        ui.add_space(4.0);
                        ui.label(RichText::new(result).size(11.0).color(p.success));
                    }
                    if self.reboot_suggested {
                        ui.add_space(4.0);
                        let reboot_btn = egui::Button::new(
                            RichText::new("立即重启使功耗设置生效").size(12.5).color(Color32::WHITE),
                        )
                        .fill(p.warning)
                        .stroke(Stroke::new(1.0, p.warning))
                        .corner_radius(8);
                        if ui.add(reboot_btn).clicked() {
                            self.confirm_reboot = true;
                        }
                    }
                    });
                });
        });

        ui.add_space(10.0);
        card_frame(p)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("原理与提醒")
                        .size(12.0)
                        .strong()
                        .color(p.text_secondary),
                );
                ui.label(
                    RichText::new("IMON Slope 缩放 CPU 功耗上报值：有效功耗 ≈ 15 W ÷ (IMON% / 100)。例如 67% → 约 22.4 W，50% → 约 30 W。")
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new("25 W 以上满载温度明显上升；30 W 及以上只建议短时或轻负载使用，并配合较高风扇档位。写入后必须重启电脑才会在 BIOS POST 生效。")
                        .size(11.0)
                        .color(p.text_muted),
                );
            });
    }

    fn power_preview_line(&self) -> Option<String> {
        if self.power_preset == "custom" {
            let watts = self.power_custom_text.trim().parse::<f64>().ok()?;
            if !(15.0..=40.0).contains(&watts) {
                return Some("自定义功率需在 15–40 W 之间".to_string());
            }
            let pct = ((1500.0 / watts).round_ties_even() as i32).clamp(1, 100);
            return Some(format!(
                "将写入：PL1 {} mW · IMON {}% · 约 {:.1} W",
                (watts * 1000.0).round() as i64,
                pct,
                watts
            ));
        }
        let preset = POWER_PRESETS.iter().find(|x| x.key == self.power_preset)?;
        let pct = if preset.imon_byte == 0 {
            100
        } else {
            preset.imon_byte as i32
        };
        let eff = 15000.0 * 100.0 / pct as f64 / 1000.0;
        Some(format!(
            "将写入：PL1 {} mW · IMON {}% · 约 {:.1} W",
            preset.pl1_mw, pct, eff
        ))
    }

    fn draw_settings_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.vertical(|ui| {
            ui.label(RichText::new("设置").size(20.0).strong().color(p.text_primary));
            ui.label(
                RichText::new("外观 · 启动 · 安全策略 · 诊断信息")
                    .size(11.0)
                    .color(p.text_muted),
            );
        });
        ui.add_space(8.0);

        ui.columns(2, |cols| {
            // 左列：外观 + 启动
            cols[0].vertical(|ui| {
                card_frame(p)
                    .inner_margin(16)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("外观").size(13.0).strong().color(p.text_primary));
                        ui.label(RichText::new("主题模式").size(10.5).color(p.text_muted));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            for (key, label) in [("dark", "深色"), ("light", "浅色"), ("system", "跟随系统")] {
                                let selected = self.settings.theme == key;
                                let btn = egui::Button::new(
                                    RichText::new(label).size(12.0).color(if selected { Color32::WHITE } else { p.text_primary }),
                                )
                                .fill(if selected { p.accent } else { p.button_bg })
                                .stroke(Stroke::new(1.0, if selected { p.accent } else { p.border_soft }));
                                if ui.add(btn).clicked() && !selected {
                                    self.settings.theme = key.to_string();
                                    self.save_and_apply();
                                }
                            }
                        });
                        ui.label(RichText::new("中文字体：微软雅黑；数字/西文：Segoe UI；等宽：Consolas").size(10.0).color(p.text_muted));
                    });
                ui.add_space(10.0);
                card_frame(p)
                    .inner_margin(16)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("启动").size(13.0).strong().color(p.text_primary));
                        let mut auto_start = self.auto_start_checked;
                        if ui.checkbox(&mut auto_start, "开机后台自启（登录时静默启动到托盘）").changed() {
                            self.auto_start_checked = auto_start;
                            self.settings.auto_start = auto_start;
                            let exe = std::env::current_exe().unwrap_or_default();
                            let result = if auto_start {
                                fan_platform::enable_autostart(&exe)
                            } else {
                                fan_platform::disable_autostart()
                            };
                            match result {
                                Ok(()) => {
                                    self.save_and_apply();
                                    self.set_message(if auto_start {
                                        "已注册登录任务计划 MateBookFanControlRust"
                                    } else {
                                        "已取消开机自启"
                                    });
                                }
                                Err(err) => self.set_message(format!("自启设置失败：{err}")),
                            }
                        }
                        ui.label(RichText::new("任务计划：MateBookFanControlRust（最高权限，登录触发）").size(10.5).color(p.text_muted));
                        ui.label(RichText::new("关闭窗口只会隐藏到托盘，后台控制保持运行；托盘菜单可退出。").size(10.5).color(p.text_muted));
                    });
            });

            // 右列：安全策略 + 关于
            cols[1].vertical(|ui| {
                card_frame(p)
                    .inner_margin(16)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("安全策略").size(13.0).strong().color(p.text_primary));
                        ui.label(RichText::new("超过阈值时强制提高目标转速，避免闷罐").size(10.5).color(p.text_muted));
                        ui.add_space(4.0);
                        let mut safety = self.settings.safety.clone();
                        let mut changed = false;
                        egui::Grid::new("safety_grid")
                            .num_columns(4)
                            .spacing(Vec2::new(8.0, 6.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new("警告温度").size(11.5).color(p.text_secondary));
                                changed |= ui.add(egui::DragValue::new(&mut safety.warning_temp).range(60..=95).suffix("°C")).changed();
                                ui.label(RichText::new("强制温度").size(11.5).color(p.text_secondary));
                                changed |= ui.add(egui::DragValue::new(&mut safety.hard_temp).range(70..=100).suffix("°C")).changed();
                                ui.end_row();
                                ui.label(RichText::new("强制转速").size(11.5).color(p.text_secondary));
                                changed |= ui.add(egui::DragValue::new(&mut safety.hard_rpm).range(3000..=5500).suffix(" RPM")).changed();
                                ui.label(RichText::new("临界温度").size(11.5).color(p.text_secondary));
                                changed |= ui.add(egui::DragValue::new(&mut safety.critical_temp).range(80..=100).suffix("°C")).changed();
                                ui.end_row();
                                ui.label(RichText::new("临界转速").size(11.5).color(p.text_secondary));
                                changed |= ui.add(egui::DragValue::new(&mut safety.critical_rpm).range(3000..=5500).suffix(" RPM")).changed();
                                ui.end_row();
                            });
                        ui.label(
                            RichText::new("规则：≥警告温度时若固件目标更高则采用固件值；≥强制温度至少强制转速；≥临界温度至少临界转速。")
                                .size(10.0)
                                .color(p.text_muted),
                        );
                        if changed {
                            self.settings.safety = safety;
                            self.dirty = true;
                        }
                        ui.add_space(4.0);
                        if primary_button(ui, p, "保存策略", true).clicked() {
                            self.save_and_apply();
                            self.set_message("安全策略已保存并生效");
                        }
                    });
                ui.add_space(10.0);
                card_frame(p)
                    .inner_margin(16)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("关于与诊断").size(13.0).strong().color(p.text_primary));
                        ui.label(RichText::new("MateBook Fan Control · Rust 原生版 v0.1.0").size(11.0).color(p.text_secondary));
                        ui.label(
                            RichText::new("驱动：WinRing0_1_2_0（SYSTEM_START）· ITE IT8987 MB PnP 0x2E/0x2F")
                                .size(10.5)
                                .color(p.text_secondary),
                        );
                        ui.label(
                            RichText::new("写入白名单：仅 EC 0x0534/0x0535（2800–5600 RPM）")
                                .size(10.5)
                                .color(p.text_secondary),
                        );
                        ui.add_space(4.0);
                        ui.label(RichText::new("设置文件").size(10.0).color(p.text_muted));
                        ui.label(
                            RichText::new(r"%LOCALAPPDATA%\MateBookFanControl\settings.json")
                                .font(FontId::monospace(10.0))
                                .color(p.text_muted),
                        );
                        ui.label(RichText::new("后台日志").size(10.0).color(p.text_muted));
                        ui.label(
                            RichText::new(r"%LOCALAPPDATA%\MateBookFanControl\daemon.log")
                                .font(FontId::monospace(10.0))
                                .color(p.text_muted),
                        );
                        ui.label(RichText::new("H2OUVE 工具目录：C:\\t\\h2ouve（不要删除）").size(10.0).color(p.text_muted));
                    });
            });
        });
    }

    fn draw_confirm_windows(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.confirm_power {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("确认写入功耗墙")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    ui.label("将修改 BIOS NVRAM 的 CpuSetup：PL1 与 IMON Slope。写入后必须重启电脑才会生效。");
                    ui.label("只保留一份出厂基线备份 power_baseline_original.txt。");
                    ui.add_space(8.0);
                    if let Some(line) = self.power_preview_line() {
                        ui.label(RichText::new(line).size(12.0).color(p.accent));
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, p, "确认写入", true).clicked() {
                            confirm = true;
                        }
                        if ui.button("取消").clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                let preset = self.power_preset.clone();
                let watts = if preset == "custom" {
                    match self.power_custom_text.trim().parse::<f64>() {
                        Ok(value) if (15.0..=40.0).contains(&value) => Some(value),
                        _ => {
                            self.power_error = Some("自定义目标功率需在 15–40 W 之间".to_string());
                            None
                        }
                    }
                } else {
                    None
                };
                if !(preset == "custom" && watts.is_none()) {
                    self.confirm_power = false;
                    self.power_busy = true;
                    let tx = self.power_tx.clone();
                    std::thread::spawn(move || {
                        let result = if preset == "custom" {
                            power_apply("custom", watts)
                        } else {
                            power_apply(&preset, None)
                        };
                        let _ = tx.send(PowerMsg::Applied(result));
                    });
                }
            }
            if cancel || !open {
                self.confirm_power = false;
            }
        }

        if self.confirm_reboot {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("确认立即重启")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_min_width(300.0);
                    ui.label("将立即重启电脑，请先保存其他工作。");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, p, "立即重启", true).clicked() {
                            confirm = true;
                        }
                        if ui.button("取消").clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.confirm_reboot = false;
                let _ = fan_platform::reboot_now();
            }
            if cancel || !open {
                self.confirm_reboot = false;
            }
        }

        if self.confirm_delete_profile {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("删除自定义档位")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_min_width(300.0);
                    ui.label("将删除当前自定义档位，内置档位不可删除。");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if danger_button(ui, p, "确认删除").clicked() {
                            confirm = true;
                        }
                        if ui.button("取消").clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.confirm_delete_profile = false;
                let key = self.settings.selected_profile.clone();
                if !self.settings.profiles.get(&key).map(|x| x.built_in).unwrap_or(true) {
                    self.settings.profiles.remove(&key);
                    self.settings.profile_order.retain(|k| k != &key);
                    let fallback = self
                        .settings
                        .profile_order
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "office".to_string());
                    self.settings.selected_profile = fallback;
                    self.save_and_apply();
                    self.set_message("已删除自定义档位");
                }
            }
            if cancel || !open {
                self.confirm_delete_profile = false;
            }
        }
    }
}

fn stat_card(
    ui: &mut egui::Ui,
    p: &Palette,
    title: &str,
    value: &str,
    unit: &str,
    sub: &str,
    progress: Option<(f32, Color32)>,
) {
    let width = ui.available_width();
    card_frame(p)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.label(RichText::new(title).size(11.5).color(p.text_muted));
            ui.horizontal(|ui| {
                ui.label(RichText::new(value).size(27.0).strong().color(p.text_primary));
                ui.label(RichText::new(unit).size(11.5).color(p.text_secondary));
            });
            if let Some((frac, color)) = progress {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                ui.painter().rect_filled(rect, 2.0, p.input_bg);
                let mut bar = rect;
                bar.set_width((rect.width() * frac.clamp(0.0, 1.0)).max(4.0));
                ui.painter().rect_filled(bar, 2.0, color);
            } else {
                ui.add_space(4.0);
            }
            ui.label(RichText::new(sub).size(10.5).color(p.text_secondary));
        });
}

fn mode_tile(
    ui: &mut egui::Ui,
    p: &Palette,
    icon: IconKind,
    title: &str,
    subtitle: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width();
    egui::Frame::new()
        .fill(if selected { p.selected_bg } else { p.card_bg })
        .stroke(Stroke::new(if selected { 1.5 } else { 1.0 }, if selected { p.accent } else { p.border_soft }))
        .corner_radius(12)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(width - 24.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::hover());
                ui.painter().rect_filled(rect, 8.0, if selected { p.accent_soft } else { p.button_bg });
                draw_icon(
                    ui.painter(),
                    egui::Rect::from_center_size(rect.center(), Vec2::new(17.0, 17.0)),
                    icon,
                    if selected { p.accent } else { p.text_secondary },
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(title)
                            .size(13.0)
                            .strong()
                            .color(if selected { p.text_primary } else { p.text_secondary }),
                    );
                    ui.label(RichText::new(subtitle).size(10.0).color(p.text_muted));
                });
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn profile_card(
    ui: &mut egui::Ui,
    p: &Palette,
    profile: &ProfileConfig,
    selected: bool,
    cell_w: f32,
) -> egui::Response {
    let color = hex(&profile.color);
    let summary = format!(
        "{}°C {} → {}°C {} RPM",
        profile.curve.first().map(|c| c.temperature).unwrap_or(50),
        profile.curve.first().map(|c| c.rpm).unwrap_or(4200),
        profile.curve.last().map(|c| c.temperature).unwrap_or(95),
        profile.curve.last().map(|c| c.rpm).unwrap_or(5200)
    );
    let response = egui::Frame::new()
        .fill(if selected { p.selected_bg } else { p.card_bg })
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected { p.accent } else { p.border_soft },
        ))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(cell_w - 24.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(5.0, 44.0), Sense::hover());
                ui.painter().rect_filled(rect, 3.0, color);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&profile.name).size(13.5).strong().color(p.text_primary));
                        Frame::new()
                            .fill(if profile.built_in { p.button_bg } else { p.accent_soft })
                            .corner_radius(6)
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(if profile.built_in { "内置" } else { "自定义" })
                                        .size(9.5)
                                        .color(if profile.built_in { p.text_muted } else { p.accent }),
                                );
                            });
                        if selected {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new("● 使用中").size(10.0).color(p.accent));
                            });
                        }
                    });
                    ui.add(egui::Label::new(
                        RichText::new(&profile.description).size(10.5).color(p.text_secondary),
                    ).truncate());
                    ui.label(RichText::new(summary).size(10.0).color(p.text_muted));
                });
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response
}

fn new_profile_card(ui: &mut egui::Ui, p: &Palette, cell_w: f32) -> egui::Response {
    let response = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0, p.border_soft))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(cell_w - 24.0);
            ui.set_min_height(48.0);
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("＋ 新建自定义档位").size(12.0).color(p.text_muted));
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response
}

fn power_info_row(ui: &mut egui::Ui, p: &Palette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5).color(p.text_muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).size(13.0).strong().color(p.text_primary));
        });
    });
}

fn preset_tile(
    ui: &mut egui::Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    width: f32,
    selected: bool,
) -> egui::Response {
    egui::Frame::new()
        .fill(if selected { p.selected_bg } else { p.card_bg })
        .stroke(Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected { p.accent } else { p.border_soft },
        ))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(14.5)
                        .strong()
                        .color(if selected { p.accent } else { p.text_primary }),
                );
                ui.label(RichText::new(subtitle).size(10.0).color(p.text_muted));
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
