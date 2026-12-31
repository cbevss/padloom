use crate::model::{AccentColour, InputGlow, ThemeMode};
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle, Vec2};
use std::sync::RwLock;

/// The violet from the app icon. The brand name and the intro always use it, whatever the accent is.
pub const BRAND_VIOLET: Color32 = Color32::from_rgb(0x7C, 0x6C, 0xFF);

/// Every colour the app draws with. Swapped at runtime by [`sync`] when the theme settings change.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub light: bool,
    /// The Christmas theme: its own red, and a string of lights in the sidebar.
    pub festive: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_dim: Color32,
    /// Text drawn on an accent fill (primary buttons).
    pub on_accent: Color32,
    pub teal: Color32,
    pub danger: Color32,
    pub face_y: Color32,
    /// Colour pressed inputs light up in.
    pub glow: Color32,
    pub hover: Color32,
    pub hover_stroke: Color32,
    /// Sunken areas: segmented controls, stick pads, previews.
    pub inset: Color32,
    /// List rows inside cards.
    pub row: Color32,
    /// Deepest background (text fields, picture marking area).
    pub extreme: Color32,
    pub toggle_off: Color32,
    /// Key field while waiting for a key press.
    pub capture: Color32,
    /// Unselected mapping rows.
    pub chip: Color32,
    /// Raised small surfaces (update banner).
    pub raised: Color32,
    /// Macro step markers: Type text, and Repeat start/end.
    pub step_text: Color32,
    pub step_repeat: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

impl Palette {
    /// Graphite: neutral greys, the sidebar a step darker to anchor the window.
    pub const DEFAULT: Palette = Palette {
        light: false,
        festive: false,
        bg: rgb(0x12, 0x13, 0x14),
        sidebar: rgb(0x0D, 0x0E, 0x0F),
        card: rgb(0x18, 0x19, 0x1B),
        card_hi: rgb(0x20, 0x21, 0x24),
        border: rgb(0x26, 0x28, 0x2B),
        text: rgb(0xED, 0xEE, 0xF0),
        muted: rgb(0xA0, 0xA3, 0xA9),
        faint: rgb(0x6B, 0x6E, 0x75),
        accent: rgb(0x7C, 0x6C, 0xFF),
        accent_dim: rgb(0x3A, 0x33, 0x7A),
        on_accent: Color32::WHITE,
        teal: rgb(0x2E, 0xE6, 0xC5),
        danger: rgb(0xFF, 0x5C, 0x6C),
        face_y: rgb(0xFF, 0xC8, 0x45),
        glow: rgb(0x7C, 0x6C, 0xFF),
        hover: rgb(0x24, 0x26, 0x29),
        hover_stroke: rgb(0x36, 0x39, 0x3D),
        inset: rgb(0x0F, 0x10, 0x11),
        row: rgb(0x15, 0x16, 0x18),
        extreme: rgb(0x0A, 0x0B, 0x0C),
        toggle_off: rgb(0x35, 0x37, 0x3B),
        capture: rgb(0x13, 0x26, 0x23),
        chip: rgb(0x1A, 0x1B, 0x1D),
        raised: rgb(0x22, 0x23, 0x26),
        step_text: rgb(0xE3, 0x9F, 0xD6),
        step_repeat: rgb(0x8F, 0xD6, 0x6B),
    };

    /// Black: deeper still, for dark rooms and OLED screens.
    const DARK: Palette = Palette {
        light: false,
        bg: rgb(0x0B, 0x0B, 0x0C),
        sidebar: rgb(0x07, 0x07, 0x08),
        card: rgb(0x16, 0x16, 0x18),
        card_hi: rgb(0x1E, 0x1E, 0x21),
        border: rgb(0x2A, 0x2A, 0x2E),
        text: rgb(0xEC, 0xEC, 0xEE),
        muted: rgb(0x9A, 0x9A, 0xA1),
        faint: rgb(0x64, 0x64, 0x6B),
        hover: rgb(0x2A, 0x2A, 0x2F),
        hover_stroke: rgb(0x3C, 0x3C, 0x42),
        inset: rgb(0x0F, 0x0F, 0x11),
        row: rgb(0x12, 0x12, 0x14),
        extreme: rgb(0x07, 0x07, 0x08),
        toggle_off: rgb(0x38, 0x38, 0x3E),
        capture: rgb(0x13, 0x27, 0x24),
        chip: rgb(0x19, 0x19, 0x1C),
        raised: rgb(0x23, 0x23, 0x27),
        ..Palette::DEFAULT
    };

    /// Christmas: pine greens, with gold where the others have teal.
    const CHRISTMAS: Palette = Palette {
        light: false,
        festive: true,
        bg: rgb(0x0E, 0x17, 0x13),
        sidebar: rgb(0x09, 0x10, 0x0D),
        card: rgb(0x14, 0x20, 0x1A),
        card_hi: rgb(0x1B, 0x2A, 0x22),
        border: rgb(0x26, 0x38, 0x2E),
        text: rgb(0xF1, 0xEE, 0xE6),
        muted: rgb(0xA3, 0xB0, 0xA6),
        faint: rgb(0x6B, 0x7A, 0x70),
        hover: rgb(0x22, 0x33, 0x2A),
        hover_stroke: rgb(0x36, 0x4C, 0x40),
        inset: rgb(0x0B, 0x13, 0x0F),
        row: rgb(0x11, 0x1B, 0x16),
        extreme: rgb(0x08, 0x0E, 0x0B),
        toggle_off: rgb(0x33, 0x45, 0x3A),
        capture: rgb(0x2A, 0x22, 0x10),
        chip: rgb(0x17, 0x24, 0x1D),
        raised: rgb(0x20, 0x30, 0x27),
        teal: rgb(0xE9, 0xBC, 0x52),
        ..Palette::DEFAULT
    };

    const LIGHT: Palette = Palette {
        light: true,
        bg: rgb(0xF4, 0xF5, 0xF8),
        sidebar: rgb(0xEC, 0xEE, 0xF3),
        card: rgb(0xFF, 0xFF, 0xFF),
        card_hi: rgb(0xF0, 0xF1, 0xF6),
        border: rgb(0xDC, 0xDF, 0xE7),
        text: rgb(0x1B, 0x1E, 0x27),
        muted: rgb(0x5E, 0x64, 0x75),
        faint: rgb(0x8E, 0x94, 0xA4),
        teal: rgb(0x0E, 0x9F, 0x86),
        danger: rgb(0xD9, 0x34, 0x45),
        face_y: rgb(0xA8, 0x6B, 0x00),
        hover: rgb(0xE6, 0xE8, 0xEF),
        hover_stroke: rgb(0xC9, 0xCD, 0xD8),
        inset: rgb(0xEB, 0xED, 0xF2),
        row: rgb(0xF2, 0xF3, 0xF7),
        extreme: rgb(0xE9, 0xEB, 0xF0),
        toggle_off: rgb(0xC5, 0xC9, 0xD4),
        capture: rgb(0xDD, 0xF4, 0xEF),
        chip: rgb(0xF2, 0xF3, 0xF7),
        raised: rgb(0xE8, 0xEA, 0xF0),
        step_text: rgb(0xB0, 0x40, 0x8F),
        step_repeat: rgb(0x3E, 0x8A, 0x1F),
        ..Palette::DEFAULT
    };

    pub fn build(mode: ThemeMode, accent: AccentColour, glow: InputGlow) -> Palette {
        let mut p = match mode {
            ThemeMode::Default => Palette::DEFAULT,
            ThemeMode::Dark => Palette::DARK,
            ThemeMode::Light => Palette::LIGHT,
            ThemeMode::Christmas => Palette::CHRISTMAS,
        };
        let [r, g, b] = accent.rgb(p.light);
        // Christmas brings its own red instead of the accent colour.
        p.accent = if p.festive { rgb(0xD8, 0x3A, 0x3F) } else { rgb(r, g, b) };
        p.accent_dim = if p.light {
            lerp_color(p.card, p.accent, 0.18)
        } else {
            lerp_color(p.bg, p.accent, 0.4)
        };
        p.on_accent = if luminance(p.accent) > 0.45 { rgb(0x10, 0x12, 0x18) } else { Color32::WHITE };
        p.glow = match glow {
            InputGlow::MatchAccent => p.accent,
            InputGlow::Colour(c) => {
                let [r, g, b] = c.rgb(false);
                rgb(r, g, b)
            }
            InputGlow::White => Color32::WHITE,
        };
        p
    }
}

/// A string of Christmas lights hung across `rect`, for the festive theme. Still shapes only:
/// nothing moves and no repaint is asked for, so it costs nothing while the window is idle.
pub fn festive_lights(p: &egui::Painter, rect: egui::Rect) {
    const BULBS: usize = 9;
    const COLOURS: [Color32; 4] = [rgb(0xE5, 0x48, 0x4D), rgb(0xE9, 0xBC, 0x52), rgb(0x46, 0xC2, 0x7E), rgb(0x5B, 0x9C, 0xF0)];
    // The wire sags between its ends.
    let at = |t: f32| egui::pos2(egui::lerp(rect.left()..=rect.right(), t), rect.top() + rect.height() * 0.55 * (1.0 - (2.0 * t - 1.0).powi(2)));
    let wire: Vec<egui::Pos2> = (0..=24).map(|i| at(i as f32 / 24.0)).collect();
    p.add(egui::Shape::line(wire, Stroke::new(1.0_f32, rgb(0x3A, 0x4A, 0x40))));
    for i in 0..BULBS {
        let c = at((i as f32 + 0.5) / BULBS as f32) + egui::vec2(0.0, 4.0);
        let colour = COLOURS[i % COLOURS.len()];
        p.circle_filled(c, 5.5, colour.gamma_multiply(0.22));
        p.circle_filled(c, 3.0, colour);
    }
}

/// Relative luminance (0 = black, 1 = white).
fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

static PALETTE: RwLock<Palette> = RwLock::new(Palette::DEFAULT);

/// The current palette.
pub fn pal() -> Palette {
    *PALETTE.read().unwrap_or_else(|e| e.into_inner())
}

/// Switches to the palette for these settings and restyles egui if anything changed.
pub fn sync(ctx: &egui::Context, mode: ThemeMode, accent: AccentColour, glow: InputGlow) {
    let next = Palette::build(mode, accent, glow);
    if next == pal() {
        return;
    }
    *PALETTE.write().unwrap_or_else(|e| e.into_inner()) = next;
    apply_style(ctx);
    ctx.request_repaint();
}

/// Other colours, for as long as this is kept: for the pass of a window that has its own. The
/// app's are back when it is dropped.
pub struct Worn {
    ctx: egui::Context,
    was: Palette,
    style: std::sync::Arc<egui::Style>,
}

/// `tip` is the ground of tooltips and lists that drop down. The letters can be heavier, and
/// what drops down can go without its shadow.
pub fn wear(ctx: &egui::Context, p: Palette, tip: Color32, [bold, shadow]: [bool; 2]) -> Worn {
    type Made = (Palette, Color32, [bool; 2], std::sync::Arc<egui::Style>);
    thread_local!(static MADE: std::cell::RefCell<Option<Made>> = const { std::cell::RefCell::new(None) });
    let (was, style) = (pal(), ctx.style());
    *PALETTE.write().unwrap_or_else(|e| e.into_inner()) = p;
    MADE.with_borrow_mut(|made| match made {
        Some(m) if (m.0, m.1, m.2) == (p, tip, [bold, shadow]) => ctx.set_style(m.3.clone()),
        _ => {
            apply_style(ctx);
            let mut own = (*ctx.style()).clone();
            own.visuals.window_fill = tip;
            if !shadow {
                (own.visuals.popup_shadow, own.visuals.window_shadow) = Default::default();
            }
            if bold {
                own.text_styles.values_mut().filter(|f| f.family == FontFamily::Proportional).for_each(|f| f.family = semibold());
            }
            let own = std::sync::Arc::new(own);
            ctx.set_style(own.clone());
            *made = Some((p, tip, [bold, shadow], own));
        }
    });
    Worn { ctx: ctx.clone(), was, style }
}

impl Drop for Worn {
    fn drop(&mut self) {
        *PALETTE.write().unwrap_or_else(|e| e.into_inner()) = self.was;
        self.ctx.set_style(self.style.clone());
    }
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Titles, names and headline figures: narrow, heavy DIN (see `lettering`).
pub fn display() -> FontFamily {
    FontFamily::Name("display".into())
}

/// The same lettering, lighter, for the figures in tables: each takes the same room, so they line up.
pub fn figures() -> FontFamily {
    FontFamily::Name("figures".into())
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
    // The display lettering, with the semibold after it for letters it doesn't have.
    let din = std::fs::read(dir.join("bahnschrift.ttf")).ok();
    for (family, key, weight, width, even) in [(display(), "din-heavy", 620.0, 91.0, false), (figures(), "din", 460.0, 92.0, true)] {
        let mut own = fam.clone();
        if let Some(cut) = din.as_deref().and_then(|d| super::lettering::cut(d, weight, width, even)).filter(|d| ab_glyph::FontRef::try_from_slice(d).is_ok()) {
            // It stands high in its line; brought down to where the text beside it stands.
            fonts.font_data.insert(key.into(), FontData::from_owned(cut).tweak(egui::FontTweak { y_offset_factor: 0.20, ..Default::default() }));
            own.insert(0, key.to_string());
        }
        fonts.families.insert(family, own);
    }
    fonts.families.insert(semibold(), fam);
}

/// The fonts in use, kept so more can be added later.
static FONT_DEFS: std::sync::Mutex<Option<FontDefinitions>> = std::sync::Mutex::new(None);
/// Fonts asked for by designs: the pass they were added in, or None for one that can't be used.
static DESIGN_FONTS: std::sync::Mutex<Option<std::collections::HashMap<String, Option<u64>>>> = std::sync::Mutex::new(None);

/// The family for an installed font, by the name Windows lists it under. A font is loaded the
/// first time it is asked for and can be drawn with from the next frame on; until then, and for
/// a font that is missing or broken, this is Padloom's own.
pub fn design_font(ctx: &egui::Context, name: &str) -> FontFamily {
    let own = FontFamily::Proportional;
    if name.is_empty() {
        return own;
    }
    let now = ctx.cumulative_pass_nr();
    let mut known = DESIGN_FONTS.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_with(Default::default);
    let family = FontFamily::Name(format!("design:{name}").into());
    match known.get(name) {
        Some(Some(added)) if *added < now => return family,
        Some(Some(_)) => {
            ctx.request_repaint();
            return own;
        }
        Some(None) => return own,
        None => {}
    }
    // Only a file that reads as a font: a broken one would stop the whole app.
    let data = crate::platform::installed_fonts().iter().find(|f| f.0.eq_ignore_ascii_case(name)).and_then(|f| std::fs::read(&f.1).ok()).filter(|d| ab_glyph::FontRef::try_from_slice(d).is_ok());
    let mut defs = FONT_DEFS.lock().unwrap_or_else(|e| e.into_inner());
    let (Some(data), Some(defs)) = (data, defs.as_mut()) else {
        known.insert(name.to_string(), None);
        return own;
    };
    let key = format!("design:{name}");
    defs.font_data.insert(key.clone(), FontData::from_owned(data));
    // Padloom's own fonts after it, for letters this font doesn't have.
    let mut fam = vec![key];
    fam.extend(defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    defs.families.insert(family, fam);
    ctx.set_fonts(defs.clone());
    known.insert(name.to_string(), Some(now));
    ctx.request_repaint();
    own
}

pub use crate::lang::tr;

/// Text to show, in the app's language where it has a translation. Every piece of styled text
/// in the app is made here, so a text is translated wherever it comes from.
pub fn rt(text: impl Into<String>) -> egui::RichText {
    let text = text.into();
    let to = tr(&text);
    let to = (to != text).then(|| to.to_string());
    egui::RichText::new(to.unwrap_or(text))
}

/// The same for text handed straight to a label, a button or a tip. Text that is already
/// styled has been through [`rt`] and is passed on as it is.
pub fn tx(text: impl Into<egui::WidgetText>) -> egui::WidgetText {
    match text.into() {
        egui::WidgetText::RichText(r) => {
            let to = tr(r.text());
            if to == r.text() { egui::WidgetText::RichText(r) } else { egui::WidgetText::RichText(egui::RichText::new(to.to_string())) }
        }
        other => other,
    }
}

/// The same for text that is painted straight onto the window.
pub fn ts(text: impl ToString) -> String {
    let text = text.to_string();
    let to = tr(&text);
    if to == text { text } else { to.to_string() }
}

/// Adds the fonts a language needs where Padloom's own doesn't have its letters. They go
/// after Padloom's fonts, so everything else looks as it did.
pub fn sync_lang(ctx: &egui::Context, lang: crate::lang::Lang) {
    static HAVE: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    crate::lang::set(lang);
    let Some(&(file, index, scale, lower)) = crate::lang::now().fonts().iter().find(|f| fonts_dir().join(f.0).exists()) else { return };
    let mut have = HAVE.lock().unwrap_or_else(|e| e.into_inner());
    if have.contains(&file) {
        return;
    }
    have.push(file);
    let Ok(data) = std::fs::read(fonts_dir().join(file)) else { return };
    if ab_glyph::FontRef::try_from_slice_and_index(&data, index).is_err() {
        return;
    }
    let mut defs = FONT_DEFS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(defs) = defs.as_mut() else {
        have.pop();
        return;
    };
    let mut font = FontData::from_owned(data);
    font.index = index;
    font.tweak.scale = scale;
    font.tweak.y_offset_factor = lower;
    defs.font_data.insert(file.to_string(), font);
    for family in defs.families.values_mut() {
        family.push(file.to_string());
    }
    ctx.set_fonts(defs.clone());
}

fn fonts_dir() -> std::path::PathBuf {
    std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts")
}

/// The fonts and the style for a window of its own that is only drawn from, never shown.
pub fn apply_quietly(ctx: &egui::Context) {
    let made = FONT_DEFS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    ctx.set_fonts(made.unwrap_or_else(|| {
        let mut fonts = FontDefinitions::default();
        load_system_fonts(&mut fonts);
        fonts
    }));
    apply_style(ctx);
}

/// Fonts and style. Called once per window at start.
pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    load_system_fonts(&mut fonts);
    ctx.set_fonts(fonts.clone());
    *FONT_DEFS.lock().unwrap_or_else(|e| e.into_inner()) = Some(fonts);
    apply_style(ctx);
}

/// Spacing and colours from the current palette.
fn apply_style(ctx: &egui::Context) {
    let p = pal();
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(27.0, display())),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(36.0, CTL_H);
    style.spacing.slider_width = 200.0;
    style.spacing.combo_width = 160.0;
    // Thin floating scroll bars: a faint 3 px line at rest that widens to an 8 px pill on hover.
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: true,
        bar_width: 8.0,
        floating_width: 3.0,
        // Room of its own beside what it scrolls: a bar never lies over a box.
        floating_allocated_width: 13.0,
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
    *v = if p.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = p.extreme;
    v.faint_bg_color = p.card;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent_dim;
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(8.0);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.popup_shadow = egui::Shadow { offset: Vec2::new(0.0, 6.0), blur: 18.0, spread: 0.0, color: Color32::from_black_alpha(if p.light { 36 } else { 110 }) };
    style.animation_time = 0.14;
    v.window_shadow = egui::Shadow { offset: Vec2::new(0.0, 18.0), blur: 48.0, spread: 0.0, color: Color32::from_black_alpha(if p.light { 50 } else { 160 }) };
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;

    let r = Rounding::same(7.0);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.rounding = r;
    w.inactive.bg_fill = p.card_hi;
    w.inactive.weak_bg_fill = p.card_hi;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.rounding = r;
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.hover_stroke);
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.hovered.rounding = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = p.accent_dim;
    w.active.weak_bg_fill = p.accent_dim;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.active.rounding = r;
    w.active.expansion = 0.0;
    w.open = w.active;
    ctx.set_style(style);
}

pub fn card() -> egui::Frame {
    let p = pal();
    egui::Frame::none()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::same(18.0))
}

/// The frame of a page: the room round everything on it.
pub fn page_frame() -> egui::Frame {
    egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))
}

/// A page's own scrolling part, as wide as the rest of the page: its bar runs down the page's
/// margin at the right, clear of the boxes.
pub fn page_scroll<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    const BAR: f32 = 18.0;
    let room = ui.available_rect_before_wrap();
    let mut whole = room;
    whole.max.x += BAR;
    let mut outer = ui.new_child(egui::UiBuilder::new().max_rect(whole).layout(egui::Layout::top_down(egui::Align::Min)));
    let own = outer.spacing().scroll.floating_allocated_width;
    outer.spacing_mut().scroll.floating_allocated_width = 0.0;
    let out = egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut outer, |ui| {
        ui.spacing_mut().scroll.floating_allocated_width = own;
        ui.set_max_width(room.width());
        add(ui)
    });
    ui.advance_cursor_after_rect(room);
    out.inner
}

/// A column of a page, so wide, that scrolls by itself where the window is too low for it. Its bar
/// stands in the gap beside it, `COLUMN_BAR` wide.
pub fn column_scroll<R>(ui: &mut egui::Ui, id: &str, wide: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.set_width(wide + COLUMN_BAR);
        let out = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(wide);
            add(ui)
        });
        edge_fades(ui, &out, pal().bg);
        out.inner
    })
    .inner
}

pub const COLUMN_BAR: f32 = 12.0;

/// Where a list runs on past its upper or lower edge, it fades out there to say so. `behind` is
/// the colour it stands on.
pub fn edge_fades<R>(ui: &egui::Ui, list: &egui::scroll_area::ScrollAreaOutput<R>, behind: Color32) {
    let r = list.inner_rect;
    let fade = |near: f32, far: f32| {
        let mut mesh = egui::Mesh::default();
        for (x, y, c) in [(r.left(), near, behind), (r.right(), near, behind), (r.right(), far, behind.gamma_multiply(0.0)), (r.left(), far, behind.gamma_multiply(0.0))] {
            mesh.colored_vertex(egui::pos2(x, y), c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
    };
    if list.state.offset.y > 1.0 {
        fade(r.top(), r.top() + 18.0);
    }
    if list.content_size.y - list.state.offset.y - r.height() > 1.0 {
        fade(r.bottom(), r.bottom() - 18.0);
    }
}

/// The arrow of everything that is done again: clockwise, ending at the upper right. Turned by
/// `angle`.
pub fn refresh_icon(p: &egui::Painter, c: egui::Pos2, col: Color32, angle: f32) {
    round_arrow(p, c, 5.2, col, angle - 0.55, 4.75);
}

/// The arrow of everything that is put back: the other way round, ending at the upper left.
pub fn undo_icon(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32) {
    round_arrow(p, c, r, col, std::f32::consts::PI + 0.55, -4.75);
}

/// Part of a circle that ends in a solid arrowhead pointing the way it goes round: `end` is where,
/// and `sweep` how far it has come by then, clockwise when it is above nothing.
pub fn round_arrow(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32, end: f32, sweep: f32) {
    let pts: Vec<egui::Pos2> = (0..=28).map(|i| end - sweep + sweep * i as f32 / 28.0).map(|a| c + egui::vec2(a.cos(), a.sin()) * r).collect();
    p.add(egui::Shape::line(pts, Stroke::new(r * 0.31, col)));
    // The head sits on the end of the line: its base across the line, its point further round.
    let (out, along) = (egui::vec2(end.cos(), end.sin()), egui::vec2(-end.sin(), end.cos()) * sweep.signum());
    let base = c + out * r;
    p.add(egui::Shape::convex_polygon(vec![base + out * r * 0.6, base + along * r * 0.75, base - out * r * 0.6], col, Stroke::NONE));
}

/// Section heading: sentence case, in the display lettering.
pub fn section_title(ui: &mut egui::Ui, text: &str) {
    // A title with a translation is shown as the translation has it.
    let to = tr(text);
    if to != text {
        ui.add_space(2.0);
        ui.label(egui::RichText::new(to).size(SECTION).color(pal().text).family(display()));
        return;
    }
    let mut chars = text.chars();
    let sentence = match chars.next() {
        Some(f) => (f.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()).replace("ps5", "PS5").replace("ps4", "PS4").replace("Playstation", "PlayStation"),
        None => String::new(),
    };
    ui.add_space(2.0);
    ui.label(egui::RichText::new(sentence).size(SECTION).color(pal().text).family(display()));
}

/// How large a section's name is set.
pub const SECTION: f32 = 16.5;

/// iOS-style switch.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(36.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let pl = pal();
    let bg = lerp_color(pl.toggle_off, pl.accent, t);
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(10.0), bg);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    let knob = if resp.hovered() { 8.0 } else { 7.5 };
    p.circle_filled(egui::pos2(x, rect.center().y + 0.5), knob, Color32::from_black_alpha(50));
    p.circle_filled(egui::pos2(x, rect.center().y), knob, Color32::WHITE);
    resp
}

/// How tall every control that sits in a row is: buttons, pickers, key chips and segmented
/// controls alike, so things side by side line up.
pub const CTL_H: f32 = 32.0;

/// One setting: its name and a line about it on the left, its control on the right. The text
/// wraps in whatever room the control leaves; in a narrow window the control drops under it.
/// Controls are given right to left, so list a row of them last first.
pub fn setting_row<R>(ui: &mut egui::Ui, label: &str, hint: &str, control: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let (label, hint) = (tr(label), tr(hint));
    let text = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(egui::RichText::new(label).color(pal().text)).wrap());
        if !hint.is_empty() {
            ui.add(egui::Label::new(egui::RichText::new(hint).size(12.0).color(pal().muted)).wrap());
        }
    };
    let out = if ui.available_width() < 420.0 {
        ui.vertical(|ui| {
            text(ui);
            ui.horizontal_wrapped(control).inner
        })
        .inner
    } else {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let out = control(ui);
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), text);
                out
            })
            .inner
        })
        .inner
    };
    ui.add_space(2.0);
    out
}

pub fn toggle_row(ui: &mut egui::Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    setting_row(ui, label, hint, |ui| toggle(ui, on).changed())
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Pill-style segmented control. Returns true when the selection changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    let p = pal();
    egui::Frame::none().fill(p.inset).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::same(3.0)).show(ui, |ui| {
        // As tall as its choices, so with the box around them it stands level with other controls.
        ui.spacing_mut().interact_size.y = CTL_H - 6.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding.y = 3.0;
            for (v, label) in options {
                let sel = *value == *v;
                let text = egui::RichText::new(tr(label)).size(13.0).color(if sel { p.text } else { p.muted });
                let btn = egui::Button::new(text)
                    .fill(if sel { p.accent_dim } else { Color32::TRANSPARENT })
                    .stroke(if sel { Stroke::new(1.0_f32, p.accent) } else { Stroke::NONE })
                    .rounding(Rounding::same(7.0))
                    .min_size(Vec2::new(0.0, CTL_H - 6.0));
                if ui.add(btn).clicked() && !sel {
                    *value = *v;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// One choice in [`swatches`].
pub struct Swatch<'a, T> {
    pub value: T,
    pub colour: Color32,
    pub name: &'a str,
    /// Marked with an "A": follows another setting instead of being a fixed colour.
    pub follows: bool,
}

/// Row of round colour swatches with a ring around the selected one. Returns true when it changed.
pub fn swatches<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[Swatch<'_, T>]) -> bool {
    let mut changed = false;
    let p = pal();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for Swatch { value: v, colour, name, follows } in options {
            let sel = *value == *v;
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
            let painter = ui.painter();
            let c = rect.center();
            if sel {
                painter.circle_stroke(c, 13.0, Stroke::new(2.0_f32, p.text));
            } else if resp.hovered() {
                painter.circle_stroke(c, 13.0, Stroke::new(1.0_f32, p.hover_stroke));
            }
            painter.circle_filled(c, 9.5, *colour);
            if colour.r() > 0xF0 && colour.g() > 0xF0 && colour.b() > 0xF0 {
                painter.circle_stroke(c, 9.5, Stroke::new(1.0_f32, p.border));
            }
            if *follows {
                let ink = if luminance(*colour) > 0.45 { rgb(0x10, 0x12, 0x18) } else { Color32::WHITE };
                painter.text(c, egui::Align2::CENTER_CENTER, "A", egui::FontId::new(11.0, semibold()), ink);
            }
            if resp.on_hover_text(tr(name)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !sel {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

pub fn primary_button(text: &str) -> egui::Button<'static> {
    let p = pal();
    egui::Button::new(egui::RichText::new(tr(text).to_string()).color(p.on_accent).family(semibold()))
        .fill(p.accent)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(8.0))
        .min_size(Vec2::new(0.0, CTL_H))
}

pub fn ghost_button(text: &str) -> egui::Button<'static> {
    let p = pal();
    egui::Button::new(egui::RichText::new(tr(text).to_string()).color(p.muted)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, p.border)).rounding(Rounding::same(8.0)).min_size(Vec2::new(0.0, CTL_H))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_is_in_a_font() {
        // A sign that is in none of the fonts is drawn as an empty box.
        let mut defs = FontDefinitions::default();
        load_system_fonts(&mut defs);
        let fonts = egui::epaint::text::Fonts::new(1.0, 1024, defs);
        let font = FontId::proportional(14.0);
        let mut missing = Vec::new();
        let mut folders = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui"))];
        while let Some(dir) = folders.pop() {
            for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() {
                    folders.push(f);
                    continue;
                }
                let text = std::fs::read_to_string(&f).unwrap();
                for (n, line) in text.lines().enumerate().take_while(|(_, l)| !l.starts_with("mod tests")) {
                    let code = line.split("// ").next().unwrap_or_default();
                    for c in code.chars().filter(|c| ('\u{2010}'..'\u{2e80}').contains(c) && !fonts.has_glyph(&font, *c)) {
                        missing.push(format!("{c} (U+{:04X}) in {}:{}", c as u32, f.display(), n + 1));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn default_theme_keeps_the_original_colours() {
        let p = Palette::build(ThemeMode::Default, AccentColour::Violet, InputGlow::MatchAccent);
        assert_eq!(p.accent, rgb(0x7C, 0x6C, 0xFF));
        assert_eq!(p.bg, rgb(0x12, 0x13, 0x14));
        assert_eq!(p.on_accent, Color32::WHITE);
    }

    #[test]
    fn accent_and_glow_follow_settings() {
        let p = Palette::build(ThemeMode::Light, AccentColour::Green, InputGlow::Colour(AccentColour::Red));
        assert!(p.light);
        assert_eq!(p.accent, rgb(0x1E, 0x9E, 0x5E));
        assert_eq!(p.glow, rgb(0xFF, 0x4D, 0x6A));
        let p = Palette::build(ThemeMode::Dark, AccentColour::Amber, InputGlow::MatchAccent);
        assert_eq!(p.glow, p.accent);
        assert_ne!(p.on_accent, Color32::WHITE, "dark text on a bright accent");
        assert_eq!(Palette::build(ThemeMode::Dark, AccentColour::Blue, InputGlow::White).glow, Color32::WHITE);
        // Christmas keeps its red whatever the accent, and only it is festive.
        let (a, b) = (Palette::build(ThemeMode::Christmas, AccentColour::Blue, InputGlow::MatchAccent), Palette::build(ThemeMode::Christmas, AccentColour::Green, InputGlow::MatchAccent));
        assert!(a.festive && a.accent == b.accent && a.glow == a.accent);
        assert!(ThemeMode::ALL.iter().all(|m| Palette::build(*m, AccentColour::Violet, InputGlow::White).festive == (*m == ThemeMode::Christmas)));
    }
}
