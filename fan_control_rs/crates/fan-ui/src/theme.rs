use eframe::egui;
use egui::{Color32, FontData, FontDefinitions, FontFamily, Frame, Pos2, Response, RichText, Stroke, Vec2};

#[derive(Clone, Copy)]
pub struct Palette {
    pub window_bg: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,
    pub card_hover: Color32,
    pub selected_bg: Color32,
    pub border_soft: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub input_bg: Color32,
    pub button_bg: Color32,
    pub button_hover: Color32,
    pub chart_grid: Color32,
    pub chart_axis: Color32,
}

pub fn hex(hex_str: &str) -> Color32 {
    let s = hex_str.trim_start_matches('#');
    if s.len() < 6 {
        return Color32::GRAY;
    }
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(128);
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(128);
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(128);
    Color32::from_rgb(r, g, b)
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            window_bg: hex("#0E131A"),
            sidebar_bg: hex("#121923"),
            card_bg: hex("#151F2B"),
            card_hover: hex("#1C2A3A"),
            selected_bg: hex("#1B2F46"),
            border_soft: hex("#223144"),
            border_strong: hex("#34475E"),
            text_primary: hex("#F2F6FA"),
            text_secondary: hex("#A9B7C8"),
            text_muted: hex("#6E8094"),
            accent: hex("#4E9BF0"),
            accent_soft: hex("#1C3250"),
            success: hex("#4EC69B"),
            warning: hex("#E5A34D"),
            danger: hex("#EE7A6B"),
            input_bg: hex("#0D151E"),
            button_bg: hex("#1D2A39"),
            button_hover: hex("#26384C"),
            chart_grid: hex("#203044"),
            chart_axis: hex("#3E546C"),
        }
    }

    pub fn light() -> Self {
        Self {
            window_bg: hex("#F3F6FA"),
            sidebar_bg: hex("#FFFFFF"),
            card_bg: hex("#FFFFFF"),
            card_hover: hex("#F1F5F9"),
            selected_bg: hex("#E8F1FB"),
            border_soft: hex("#DCE4EC"),
            border_strong: hex("#BECBD8"),
            text_primary: hex("#172331"),
            text_secondary: hex("#4F6072"),
            text_muted: hex("#7C8997"),
            accent: hex("#2166AD"),
            accent_soft: hex("#E6F0FA"),
            success: hex("#1B8A62"),
            warning: hex("#B96918"),
            danger: hex("#C34A3A"),
            input_bg: hex("#FFFFFF"),
            button_bg: hex("#EEF3F8"),
            button_hover: hex("#E2EAF2"),
            chart_grid: hex("#E5EBF1"),
            chart_axis: hex("#B9C5D1"),
        }
    }

    /// 当前配色对应的 egui 基础控件样式（按钮/输入框/选中色等）。
    pub fn visuals(&self) -> egui::Visuals {
        let dark = self.window_bg.r() < 128;
        let mut v = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.panel_fill = self.window_bg;
        v.window_fill = self.card_bg;
        v.window_stroke = Stroke::new(1.0, self.border_soft);
        v.extreme_bg_color = self.input_bg;
        v.faint_bg_color = self.card_bg;
        v.override_text_color = Some(self.text_primary);
        v.selection.bg_fill = self.accent_soft;
        v.selection.stroke = Stroke::new(1.0, self.accent);
        v.hyperlink_color = self.accent;
        v.window_corner_radius = egui::CornerRadius::same(12);
        v.menu_corner_radius = egui::CornerRadius::same(10);
        v.warn_fg_color = self.warning;
        v.error_fg_color = self.danger;

        let s = &mut v.widgets;
        s.noninteractive.bg_fill = self.card_bg;
        s.noninteractive.bg_stroke = Stroke::new(1.0, self.border_soft);
        s.noninteractive.fg_stroke = Stroke::new(1.0, self.text_secondary);
        s.noninteractive.corner_radius = egui::CornerRadius::same(10);

        s.inactive.bg_fill = self.button_bg;
        s.inactive.weak_bg_fill = self.button_bg;
        s.inactive.bg_stroke = Stroke::new(1.0, self.border_soft);
        s.inactive.fg_stroke = Stroke::new(1.0, self.text_primary);
        s.inactive.corner_radius = egui::CornerRadius::same(8);

        s.hovered.bg_fill = self.button_hover;
        s.hovered.weak_bg_fill = self.button_hover;
        s.hovered.bg_stroke = Stroke::new(1.0, self.border_strong);
        s.hovered.fg_stroke = Stroke::new(1.0, self.text_primary);
        s.hovered.corner_radius = egui::CornerRadius::same(8);

        s.active.bg_fill = self.accent_soft;
        s.active.weak_bg_fill = self.accent_soft;
        s.active.bg_stroke = Stroke::new(1.0, self.accent);
        s.active.fg_stroke = Stroke::new(1.0, self.text_primary);
        s.active.corner_radius = egui::CornerRadius::same(8);

        s.open.bg_fill = self.button_hover;
        s.open.weak_bg_fill = self.button_hover;
        s.open.bg_stroke = Stroke::new(1.0, self.border_strong);
        s.open.fg_stroke = Stroke::new(1.0, self.text_primary);
        s.open.corner_radius = egui::CornerRadius::same(8);
        v
    }
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let load = |name: &str| -> Option<Vec<u8>> {
        let path = std::path::Path::new(r"C:\Windows\Fonts").join(name);
        std::fs::read(path).ok().filter(|bytes| !bytes.is_empty())
    };
    let mut add = |key: &str, file: &str, family: FontFamily, front: bool| {
        if let Some(bytes) = load(file) {
            fonts
                .font_data
                .insert(key.to_owned(), FontData::from_owned(bytes).into());
            let list = fonts.families.entry(family).or_default();
            if front {
                list.insert(0, key.to_owned());
            } else {
                list.push(key.to_owned());
            }
        }
    };
    // 西文与数字用 Segoe UI，中文回退到微软雅黑；等宽用 Consolas。
    add("segoe", "segoeui.ttf", FontFamily::Proportional, true);
    add("segoe-bold", "segoeuib.ttf", FontFamily::Proportional, false);
    add("yahei", "msyh.ttf", FontFamily::Proportional, false);
    add("consola", "consola.ttf", FontFamily::Monospace, true);
    add("yahei-mono", "msyh.ttf", FontFamily::Monospace, false);
    ctx.set_fonts(fonts);
}

pub fn style_ctx(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.scroll.bar_width = 8.0;
    ctx.set_global_style(style);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Overview,
    Curve,
    Power,
    Settings,
    FanLogo,
}

pub fn draw_icon(painter: &egui::Painter, rect: egui::Rect, kind: IconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let w = (r * 0.14).clamp(1.4, 2.0);
    match kind {
        IconKind::Overview => {
            let mut pts = Vec::new();
            for i in 0..=28 {
                let angle = std::f32::consts::PI * 0.8 + (i as f32 / 28.0) * std::f32::consts::PI * 1.4;
                pts.push(Pos2::new(c.x + r * 0.82 * angle.cos(), c.y + r * 0.82 * angle.sin() + r * 0.05));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(w, color)));
            painter.line_segment(
                [
                    c,
                    Pos2::new(c.x + r * 0.42, c.y - r * 0.36),
                ],
                Stroke::new(w, color),
            );
            painter.circle_filled(c, r * 0.14, color);
        }
        IconKind::Curve => {
            let left = rect.left() + r * 0.15;
            let right = rect.right() - r * 0.12;
            let top = rect.top() + r * 0.15;
            let bottom = rect.bottom() - r * 0.15;
            painter.line_segment([Pos2::new(left, top), Pos2::new(left, bottom)], Stroke::new(w, color));
            painter.line_segment([Pos2::new(left, bottom), Pos2::new(right, bottom)], Stroke::new(w, color));
            let pts = vec![
                Pos2::new(left + (right - left) * 0.12, bottom - (bottom - top) * 0.12),
                Pos2::new(left + (right - left) * 0.4, bottom - (bottom - top) * 0.36),
                Pos2::new(left + (right - left) * 0.68, bottom - (bottom - top) * 0.58),
                Pos2::new(left + (right - left) * 0.92, bottom - (bottom - top) * 0.92),
            ];
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(w, color)));
            for p in pts {
                painter.circle_filled(p, w * 0.9, color);
            }
        }
        IconKind::Power => {
            let p = |fx: f32, fy: f32| Pos2::new(rect.left() + rect.width() * fx, rect.top() + rect.height() * fy);
            let pts = vec![
                p(0.62, 0.06),
                p(0.24, 0.56),
                p(0.48, 0.56),
                p(0.38, 0.94),
                p(0.78, 0.42),
                p(0.54, 0.42),
                p(0.68, 0.06),
            ];
            painter.add(egui::Shape::closed_line(pts, Stroke::new(w, color)));
        }
        IconKind::Settings => {
            painter.circle_stroke(c, r * 0.5, Stroke::new(w, color));
            painter.circle_filled(c, r * 0.16, color);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::PI / 4.0;
                let d = r * 0.92;
                let inner = r * 0.55;
                painter.line_segment(
                    [
                        Pos2::new(c.x + inner * a.cos(), c.y + inner * a.sin()),
                        Pos2::new(c.x + d * a.cos(), c.y + d * a.sin()),
                    ],
                    Stroke::new(w, color),
                );
            }
        }
        IconKind::FanLogo => {
            for i in 0..4 {
                let a = i as f32 * std::f32::consts::FRAC_PI_2 + 0.4;
                painter.circle_filled(
                    Pos2::new(c.x + r * 0.42 * a.cos(), c.y + r * 0.42 * a.sin()),
                    r * 0.3,
                    color,
                );
            }
            painter.circle_filled(c, r * 0.24, Color32::from_rgba_unmultiplied(0, 0, 0, 90));
        }
    }
}

pub fn section_title(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .size(11.0)
            .strong()
            .color(p.text_muted),
    );
}

pub fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0, p.border_soft))
        .corner_radius(14)
        .inner_margin(16)
}

pub fn pill(ui: &mut egui::Ui, p: &Palette, color: Color32, text: &str) {
    Frame::new()
        .fill(p.card_bg)
        .stroke(Stroke::new(1.0, p.border_soft))
        .corner_radius(20)
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, color);
                ui.label(RichText::new(text).size(11.5).color(p.text_secondary));
            });
        });
}

pub fn primary_button(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let button = egui::Button::new(RichText::new(text).size(13.0).color(Color32::WHITE))
        .fill(if enabled { p.accent } else { p.button_bg })
        .stroke(Stroke::new(1.0, if enabled { p.accent } else { p.border_soft }))
        .corner_radius(8);
    ui.add_enabled(enabled, button)
}

pub fn danger_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(12.5).color(p.danger))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, p.danger.gamma_multiply(0.6)))
            .corner_radius(8),
    )
}
