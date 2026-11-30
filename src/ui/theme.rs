use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle, Vec2};

pub const BG: Color32 = Color32::from_rgb(0x0F, 0x11, 0x17);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x13, 0x15, 0x1D);
pub const CARD: Color32 = Color32::from_rgb(0x18, 0x1B, 0x25);
pub const CARD_HI: Color32 = Color32::from_rgb(0x1F, 0x23, 0x30);
pub const BORDER: Color32 = Color32::from_rgb(0x27, 0x2B, 0x39);
pub const TEXT: Color32 = Color32::from_rgb(0xE7, 0xE9, 0xF0);
pub const MUTED: Color32 = Color32::from_rgb(0x8B, 0x91, 0xA5);
pub const FAINT: Color32 = Color32::from_rgb(0x5A, 0x60, 0x74);
pub const ACCENT: Color32 = Color32::from_rgb(0x7C, 0x6C, 0xFF);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x3A, 0x33, 0x7A);
pub const TEAL: Color32 = Color32::from_rgb(0x2E, 0xE6, 0xC5);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x5C, 0x6C);

pub const FACE_Y: Color32 = Color32::from_rgb(0xFF, 0xC8, 0x45);

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

fn load_system_fonts(fonts: &mut FontDefinitions) {
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    let regular = std::fs::read(dir.join("segoeui.ttf")).ok();
    let semi = std::fs::read(dir.join("seguisb.ttf")).ok();
    if let Some(data) = regular {
        fonts.font_data.insert("segoe".into(), FontData::from_owned(data));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let semi_key = if let Some(data) = semi {
        fonts.font_data.insert("segoe-sb".into(), FontData::from_owned(data));
        "segoe-sb"
    } else if fonts.font_data.contains_key("segoe") {
        "segoe"
    } else {
        "Ubuntu-Light"
    };
    let mut fam = vec![semi_key.to_string()];
    fam.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(semibold(), fam);
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    load_system_fonts(&mut fonts);
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(22.0, semibold())),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(36.0, 30.0);
    style.spacing.slider_width = 200.0;
    style.spacing.combo_width = 160.0;
    // Thin floating scroll bars: a faint 3 px line at rest that widens to an 8 px pill on hover.
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: true,
        bar_width: 8.0,
        floating_width: 3.0,
        floating_allocated_width: 0.0,
        handle_min_length: 28.0,
        bar_inner_margin: 4.0,
        bar_outer_margin: 3.0,
        foreground_color: true,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.55,
        dormant_handle_opacity: 0.16,
        active_handle_opacity: 0.32,
        interact_handle_opacity: 0.6,
    };

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(0x0C, 0x0E, 0x13);
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT_DIM;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.popup_shadow = egui::Shadow { offset: Vec2::new(0.0, 8.0), blur: 24.0, spread: 0.0, color: Color32::from_black_alpha(120) };
    v.window_shadow = v.popup_shadow;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;

    let r = Rounding::same(8.0);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = CARD;
    w.noninteractive.weak_bg_fill = CARD;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.noninteractive.rounding = r;
    w.inactive.bg_fill = CARD_HI;
    w.inactive.weak_bg_fill = CARD_HI;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.inactive.rounding = r;
    w.hovered.bg_fill = Color32::from_rgb(0x2A, 0x2F, 0x40);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x2A, 0x2F, 0x40);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x3A, 0x40, 0x55));
    w.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT);
    w.hovered.rounding = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = ACCENT_DIM;
    w.active.weak_bg_fill = ACCENT_DIM;
    w.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    w.active.fg_stroke = Stroke::new(1.5_f32, TEXT);
    w.active.rounding = r;
    w.active.expansion = 0.0;
    w.open = w.active;
    ctx.set_style(style);
}

pub fn card() -> egui::Frame {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(12.0))
        .inner_margin(egui::Margin::same(16.0))
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text.to_uppercase()).size(11.0).color(FAINT).family(semibold()));
}

/// iOS-style switch.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(38.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let bg = lerp_color(Color32::from_rgb(0x33, 0x38, 0x4A), ACCENT, t);
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(11.0), bg);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(egui::pos2(x, rect.center().y), 8.0, Color32::WHITE);
    resp
}

pub fn toggle_row(ui: &mut egui::Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(label);
            if !hint.is_empty() {
                ui.label(egui::RichText::new(hint).size(12.0).color(MUTED));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = toggle(ui, on).changed();
        });
    });
    changed
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Pill-style segmented control. Returns true when the selection changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::none().fill(Color32::from_rgb(0x12, 0x14, 0x1B)).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::same(3.0)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, label) in options {
                let sel = *value == *v;
                let text = egui::RichText::new(*label).size(13.0).color(if sel { TEXT } else { MUTED });
                let btn = egui::Button::new(text)
                    .fill(if sel { ACCENT_DIM } else { Color32::TRANSPARENT })
                    .stroke(if sel { Stroke::new(1.0_f32, ACCENT) } else { Stroke::NONE })
                    .rounding(Rounding::same(7.0))
                    .min_size(Vec2::new(0.0, 26.0));
                if ui.add(btn).clicked() && !sel {
                    *value = *v;
                    changed = true;
                }
            }
        });
    });
    changed
}

pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).color(Color32::WHITE).family(semibold()))
        .fill(ACCENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(8.0))
}

pub fn ghost_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_string()).color(MUTED)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, BORDER))
}
