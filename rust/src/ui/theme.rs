use eframe::egui::{self, Color32, Rounding, Stroke};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub ground: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub select: Color32,
}

fn hex(s: &str) -> Color32 {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn palette(ground: &str, accent: &str) -> Palette {
    let dark = ground != "light";
    let g: [&str; 7] = if dark {
        ["#14171b", "#1a1e23", "#232830", "#2d333c", "#343b45", "#e6e9ed", "#9ba3ad"]
    } else {
        ["#f3f5f7", "#ffffff", "#eceff3", "#e1e6ec", "#d3d9e0", "#1c2024", "#5a636d"]
    };
    let a: [&str; 5] = match (dark, accent == "blue") {
        (true, false) => ["#34d27b", "#62e5a0", "#03130a", "#11301f", "#17432b"],
        (true, true) => ["#4b9cff", "#7db8ff", "#020c1a", "#0f2440", "#173a68"],
        (false, false) => ["#14804a", "#0f6a3d", "#ffffff", "#dcf2e5", "#c3e9d2"],
        (false, true) => ["#1f6fd6", "#185bb0", "#ffffff", "#dde9fb", "#c8dbf7"],
    };
    Palette {
        dark,
        ground: hex(g[0]),
        panel: hex(g[1]),
        raised: hex(g[2]),
        hover: hex(g[3]),
        line: hex(g[4]),
        text: hex(g[5]),
        dim: hex(g[6]),
        accent: hex(a[0]),
        accent_hover: hex(a[1]),
        accent_text: hex(a[2]),
        accent_soft: hex(a[3]),
        select: hex(a[4]),
    }
}

pub fn icon_accent(accent: &str) -> [u8; 3] {
    if accent == "blue" {
        [0x4b, 0x9c, 0xff]
    } else {
        [0x34, 0xd2, 0x7b]
    }
}

pub fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        list.push("Hack".to_owned());
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.ground;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0_f32, p.line);
    v.extreme_bg_color = p.ground;
    v.faint_bg_color = p.raised;
    v.code_bg_color = p.raised;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.select;
    v.selection.stroke = Stroke::new(1.0_f32, p.text);
    v.window_rounding = Rounding::same(8.0);
    v.menu_rounding = Rounding::same(6.0);
    v.slider_trailing_fill = true;
    let r = Rounding::same(6.0);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.rounding = r;
    w.inactive.bg_fill = p.raised;
    w.inactive.weak_bg_fill = p.raised;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.line);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.rounding = r;
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.accent_hover);
    w.hovered.rounding = r;
    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.accent_hover);
    w.active.rounding = r;
    w.open.bg_fill = p.hover;
    w.open.weak_bg_fill = p.hover;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.open.rounding = r;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.scroll = egui::style::ScrollStyle::solid();
    });
}

pub fn accent_button(p: &Palette, text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).color(p.accent_text).strong()).fill(p.accent).stroke(Stroke::new(1.0_f32, p.accent))
}

pub fn chip(p: &Palette, text: &str, on: bool) -> egui::Button<'static> {
    let rt = egui::RichText::new(text.to_string());
    let b = if on {
        egui::Button::new(rt.color(p.accent_text).strong()).fill(p.accent).stroke(Stroke::new(1.0_f32, p.accent))
    } else {
        egui::Button::new(rt).fill(p.panel).stroke(Stroke::new(1.0_f32, p.line))
    };
    b.rounding(Rounding::same(12.0))
}

pub fn section(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(egui::RichText::new(text).color(p.dim).strong().size(11.5));
}

pub fn hint(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).color(p.dim)).wrap());
}

pub fn badge(ui: &mut egui::Ui, p: &Palette, text: &str) {
    if text.is_empty() {
        return;
    }
    egui::Frame::none()
        .fill(p.accent_soft)
        .stroke(Stroke::new(1.0_f32, p.accent))
        .rounding(Rounding::same(9.0))
        .inner_margin(egui::Margin::symmetric(8.0, 1.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(p.accent).size(11.0));
        });
}

pub fn card(p: &Palette) -> egui::Frame {
    egui::Frame::none().fill(p.panel).stroke(Stroke::new(1.0_f32, p.line)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::same(14.0))
}
