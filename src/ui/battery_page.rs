// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Ui/PanelWindow and Ui/RingArc.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! Battery page: the level of every wireless device, the ones that can't be read (with a link
//! to report them), and the settings of the dock at the screen edge.

use super::App;
use super::theme::*;
use crate::battery::{self, Entry, Shown, Status};
use crate::model::Config;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, vec2};
use std::time::Duration;

/// A maker's name for its USB vendor ID, for the brands Padloom can ask.
pub fn brand(vid: u16) -> String {
    let name = match vid {
        0x046D => "Logitech",
        0x1532 => "Razer",
        0x1038 => "SteelSeries",
        0x1B1C => "Corsair",
        0x03F0 | 0x0951 => "HyperX",
        0x0B05 => "ASUS",
        0x1D57 => "Attack Shark",
        0x24AE => "Rapoo",
        0x373B => "ATK",
        0x3434 => "Keychron",
        0x3554 => "Compx",
        0x093A => "Incott",
        0x3537 => "GameSir",
        _ => return format!("brand {vid:04X}"),
    };
    name.to_string()
}

/// "3 min ago", "2 h ago", "4 days ago".
pub fn age(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=172_799 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

/// The text inside a ring: the percentage, or a short word for a rough level.
fn ring_text(d: &Shown) -> String {
    match (d.percent, d.level.as_deref()) {
        (Some(p), _) => p.to_string(),
        (None, Some("EMPTY")) => "Emp".into(),
        (None, Some("LOW")) => "Low".into(),
        (None, Some("MEDIUM")) => "Med".into(),
        (None, Some("FULL")) => "Full".into(),
        _ => String::new(),
    }
}

/// How full the ring is drawn, 0 to 1. A device on charge with no level shows a full, dim ring.
fn ring_fraction(d: &Shown) -> f32 {
    d.percent.or_else(|| d.level.as_deref().map(battery::known::approx_percent)).map_or(1.0, |p| p as f32 / 100.0)
}

fn bolt(p: &egui::Painter, c: egui::Pos2, s: f32, col: Color32) {
    let pts = [(0.15, -1.0), (-0.55, 0.15), (-0.05, 0.15), (-0.2, 1.0), (0.55, -0.2), (0.05, -0.2)];
    // Two triangles and a middle: a concave shape drawn whole comes out wrong.
    let v: Vec<egui::Pos2> = pts.iter().map(|(x, y)| c + vec2(*x * s, *y * s)).collect();
    p.add(egui::Shape::convex_polygon(vec![v[0], v[1], v[2], v[5]], col, Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![v[2], v[3], v[4], v[5]], col, Stroke::NONE));
}

/// The battery colours, after Joule's design tokens (Ui/Theme.cs) laid over Padloom's theme:
/// faint layers of the text colour for cards and tiles, the accent for a level, lime for
/// full, a soft red for low and grey for a remembered value.
pub struct Look {
    pub dark: bool,
    pub window: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub tile: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub divider: Color32,
    pub track: Color32,
    pub stale: Color32,
    pub accent: Color32,
    pub alert: Color32,
    pub full: Color32,
}

pub fn look() -> Look {
    let pl = pal();
    let dark = (0.299 * pl.bg.r() as f32 + 0.587 * pl.bg.g() as f32 + 0.114 * pl.bg.b() as f32) < 128.0;
    let over = |a: f32| pl.text.gamma_multiply(a);
    Look {
        dark,
        window: pl.bg,
        card: over(0.06),
        card_hover: over(0.11),
        tile: over(0.08),
        text: pl.text,
        text2: over(0.78),
        text3: over(0.62),
        divider: over(0.08),
        track: over(0.15),
        stale: over(0.40),
        accent: pl.accent,
        alert: if dark { Color32::from_rgb(0xFF, 0x99, 0xA4) } else { Color32::from_rgb(0xC4, 0x2B, 0x1C) },
        full: if dark { Color32::from_rgb(0xC8, 0xE0, 0x5A) } else { Color32::from_rgb(0x5F, 0x7A, 0x10) },
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

fn is_full(d: &Shown) -> bool {
    d.percent.is_some_and(|p| p >= 100) || d.level.as_deref() == Some("FULL")
}

/// The colour of a device's level, by Joule's rule: low, then remembered, then full, else accent.
pub fn level_ink(d: &Shown, l: &Look) -> Color32 {
    if d.low {
        l.alert
    } else if d.cached {
        l.stale
    } else if is_full(d) {
        l.full
    } else {
        l.accent
    }
}

/// Joule's arriving curve (QuinticEase out): fast away, a long soft landing.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(5)
}

/// What is moving on a ring right now.
#[derive(Clone, Copy)]
pub struct RingFx {
    /// The level drawn, while it runs to a new value. None draws the device's own.
    pub fraction: Option<f32>,
    /// The bright spark on the tip while the level climbs.
    pub spark: bool,
    /// The ring's size, for the two beats of a low-battery warning.
    pub scale: f32,
    /// Where the turning "reading" piece is, in turns. None when nothing is being read.
    pub spin: Option<f32>,
}

impl Default for RingFx {
    fn default() -> Self {
        RingFx { fraction: None, spark: false, scale: 1.0, spin: None }
    }
}

/// A battery ring with the number inside, as the Battery page lists devices.
pub fn ring(p: &egui::Painter, c: egui::Pos2, radius: f32, d: &Shown, _low_at: u8, ink: Color32) {
    let col = ring_arc(p, c, radius, d, RingFx::default());
    let text = ring_text(d);
    if d.wired {
        usb_icon(p, c, radius * 0.95, ink.gamma_multiply(0.85), pal().card);
    } else if text.is_empty() {
        bolt(p, c, radius * 0.42, col);
    } else {
        let size = if text.len() > 2 { radius * 0.52 } else { radius * 0.68 };
        p.text(c, egui::Align2::CENTER_CENTER, text, egui::FontId::new(size, semibold()), if d.cached { ink.gamma_multiply(0.6) } else { ink });
        if d.charging {
            charging_badge(p, c, radius, pal().card);
        }
    }
}

/// The charging mark: a yellow bolt on its own small disc at the ring's top right. The disc is
/// the colour behind the ring, so the bolt never runs into the arc, whatever the accent is.
fn charging_badge(p: &egui::Painter, c: egui::Pos2, radius: f32, behind: Color32) {
    let at = c + vec2(radius * 0.74, -radius * 0.74);
    p.circle_filled(at, radius * 0.40, behind);
    bolt(p, at, radius * 0.29, Color32::from_rgb(0xFF, 0xC2, 0x1F));
}

/// The dock's ring, as Joule draws it: the level around a picture of the kind of device.
pub fn ring_with_icon(p: &egui::Painter, c: egui::Pos2, radius: f32, d: &Shown, hole: Color32, fx: RingFx) {
    let l = look();
    ring_arc(p, c, radius, d, fx);
    if d.wired {
        usb_icon(p, c, radius * 0.875 * fx.scale, l.text2, hole);
    } else {
        kind_icon(p, c, radius * 0.875 * fx.scale, &d.kind, if d.cached { l.text2.gamma_multiply(0.55) } else { l.text2 }, hole);
    }
    if d.charging {
        charging_badge(p, c, radius * fx.scale, hole);
    }
}

/// A USB plug, `s` points across, on the same 20 by 20 grid as the device pictures: what a
/// device with a cable and no battery has in its ring.
pub fn usb_icon(p: &egui::Painter, c: egui::Pos2, s: f32, col: Color32, hole: Color32) {
    let u = s / 20.0;
    let at = |x: f32, y: f32| c + vec2((x - 10.0) * u, (y - 10.0) * u);
    let block = |x: f32, y: f32, w: f32, h: f32, r: f32, col: Color32| p.rect_filled(egui::Rect::from_min_max(at(x, y), at(x + w, y + h)), Rounding::same(r * u), col);
    // The metal end with its two holes, the grip under it, and the start of the cable.
    block(6.6, 1.5, 6.8, 6.5, 0.8, col);
    block(8.0, 3.4, 1.5, 1.9, 0.0, hole);
    block(10.5, 3.4, 1.5, 1.9, 0.0, hole);
    block(4.8, 7.4, 10.4, 8.6, 2.2, col);
    block(9.0, 15.5, 2.0, 3.5, 0.9, col);
}

/// A filled picture of a kind of device, `s` points across, after Joule's Ui/Icons.cs (drawn
/// on a 20 by 20 grid). `hole` is the colour behind it, for the cut-out details.
pub fn kind_icon(p: &egui::Painter, c: egui::Pos2, s: f32, kind: &str, col: Color32, hole: Color32) {
    let u = s / 20.0;
    let at = |x: f32, y: f32| c + vec2((x - 10.0) * u, (y - 10.0) * u);
    let block = |x: f32, y: f32, w: f32, h: f32, r: f32, col: Color32| p.rect_filled(egui::Rect::from_min_max(at(x, y), at(x + w, y + h)), Rounding::same(r * u), col);
    let dot = |x: f32, y: f32, r: f32| p.circle_filled(at(x, y), (r * u).max(0.6), hole);
    match kind {
        "Mouse" => {
            block(5.0, 2.0, 10.0, 16.0, 5.0, col);
            block(9.1, 4.6, 1.8, 4.8, 0.9, hole);
        }
        "Keyboard" => {
            block(1.5, 4.5, 17.0, 11.0, 3.0, col);
            for x in [6.5, 10.0, 13.5] {
                dot(x, 7.6, 0.9);
            }
            block(6.8, 10.9, 6.4, 1.8, 0.9, hole);
        }
        "Headset" => {
            block(2.25, 10.5, 4.5, 7.0, 2.25, col);
            block(13.25, 10.5, 4.5, 7.0, 2.25, col);
            let band: Vec<egui::Pos2> = (0..=16).map(|i| std::f32::consts::PI * (1.0 + i as f32 / 16.0)).map(|a| at(10.0 + 6.25 * a.cos(), 10.3 + 6.25 * a.sin())).collect();
            p.add(egui::Shape::line(band, Stroke::new((2.0 * u).max(1.2), col)));
        }
        "Microphone" => {
            // The capsule, the cradle round its lower half, and the stand.
            block(7.0, 1.5, 6.0, 10.0, 3.0, col);
            let cradle: Vec<egui::Pos2> = (0..=16).map(|i| std::f32::consts::PI * i as f32 / 16.0).map(|a| at(10.0 + 5.4 * a.cos(), 8.6 + 5.4 * a.sin())).collect();
            p.add(egui::Shape::line(cradle, Stroke::new((1.7 * u).max(1.1), col)));
            block(9.2, 14.0, 1.6, 3.2, 0.0, col);
            block(6.5, 16.9, 7.0, 1.7, 0.85, col);
        }
        "Controller" => {
            block(1.5, 5.0, 17.0, 10.0, 5.0, col);
            block(4.3, 9.3, 3.4, 1.4, 0.0, hole);
            block(5.3, 8.3, 1.4, 3.4, 0.0, hole);
            dot(13.3, 8.9, 0.85);
            dot(14.95, 11.1, 0.85);
        }
        _ => {
            block(5.0, 2.5, 10.0, 15.0, 3.0, col);
            block(8.3, 13.5, 3.4, 1.6, 0.8, hole);
        }
    }
}

/// The ring itself, after Joule's Ui/RingArc.cs: from the top, clockwise. The arc is solid for
/// its first third and then thins out towards its tip, and the circle under it dies away
/// before it closes, so the end of the charge is never drawn as a hard stop. Returns the
/// arc's colour.
fn ring_arc(p: &egui::Painter, c: egui::Pos2, radius: f32, d: &Shown, fx: RingFx) -> Color32 {
    let l = look();
    let radius = radius * fx.scale;
    let width = (radius * 0.19).max(2.5);
    let r = radius - width / 2.0;
    let dim = if d.cached { 0.55 } else { 1.0 };
    let at = |f: f32| {
        let a = f * std::f32::consts::TAU;
        c + vec2(a.sin(), -a.cos()) * r
    };
    // A colour that changes along an arc: short pieces, each its own shade.
    let arc = |from: f32, upto: f32, shade: &dyn Fn(f32) -> Color32| {
        let n = (((upto - from) * 60.0).ceil() as usize).max(2);
        for i in 0..n {
            let col = shade((i as f32 + 0.5) / n as f32);
            if col.a() > 2 {
                let f = |k: usize| from + (upto - from) * k as f32 / n as f32;
                p.line_segment([at(f(i)), at(f(i + 1))], Stroke::new(width, col));
            }
        }
    };
    let has_level = d.percent.is_some() || d.level.is_some();
    arc(0.0, 1.0, &|t| l.track.gamma_multiply(dim * if !has_level || t < 0.35 { 1.0 } else { (1.0 - (t - 0.35) / 0.6).max(0.0) }));
    let col = level_ink(d, &l);
    let fraction = fx.fraction.unwrap_or_else(|| ring_fraction(d)).clamp(0.0, 1.0);
    if d.wired {
        // No battery to run down: the whole circle, one even colour.
        arc(0.0, fraction, &|_| col);
    } else if fraction > 0.001 {
        if fraction < 0.999 {
            p.circle_filled(at(0.0), width / 2.0, col.gamma_multiply(dim));
        }
        arc(0.0, fraction, &|t| col.gamma_multiply(dim * if t < 0.3 { 1.0 } else { 1.0 - 0.85 * (t - 0.3) / 0.7 }));
        if fx.spark {
            p.circle_filled(at(fraction), width * 1.5, l.accent.gamma_multiply(0.35));
            p.circle_filled(at(fraction), width * 0.87, l.accent);
        }
    }
    if let Some(turn) = fx.spin {
        arc(turn, turn + 0.15, &|_| l.accent);
        p.circle_filled(at(turn), width / 2.0, l.accent);
        p.circle_filled(at(turn + 0.15), width / 2.0, l.accent);
    }
    col
}

/// "72%", "Low", "Charging".
pub fn value_text(d: &Shown) -> String {
    match (d.percent, d.level.as_deref()) {
        (Some(p), _) => format!("{p}%"),
        (None, Some(l)) => battery::known::level_label(l).to_string(),
        _ if d.wired => "Wired".to_string(),
        _ => "Charging".to_string(),
    }
}

/// The quiet line under a device's name: what it is and how it connects.
pub fn sub_text(d: &Shown) -> String {
    if d.wired {
        return if d.kind.is_empty() { "No battery".to_string() } else { format!("{} · no battery", d.kind) };
    }
    let mut parts: Vec<&str> = [d.kind.as_str(), d.origin.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    if d.charging && (d.percent.is_some() || d.level.is_some()) {
        parts.push("charging");
    }
    parts.join(" · ")
}

fn settings_of(cfg: &Config) -> battery::Settings {
    let b = &cfg.battery;
    battery::Settings { enabled: b.enabled, listen_only: b.listen_only, allowed: b.allowed.clone(), low_at: b.low_at, own_ds4: cfg.virtual_pad && cfg.virtual_ps4 }
}

impl App {
    /// Runs every frame: keeps the battery service in step with the settings, keeps the dock
    /// running, and warns once when a battery gets low.
    pub(super) fn battery_tick(&mut self, cfg: &mut Config) {
        if self.snapshot.is_some() && std::env::var_os("PADLOOM_SNAPSHOT_BATTERY").is_none() {
            return;
        }
        battery::set_settings(settings_of(cfg));
        battery::start();
        if !self.battery_dock.supervise(cfg.battery.enabled && cfg.battery.dock && self.snapshot.is_none()) {
            cfg.battery.dock = false;
        }
        // The dock was clicked: come to the Battery page.
        let hwnd = self.hwnd.load(std::sync::atomic::Ordering::Relaxed);
        if super::battery_dock::take_goto(hwnd) {
            self.page = super::Page::Battery;
        }
        if super::battery_dock::take_refresh(hwnd) {
            battery::refresh();
        }
        if !cfg.battery.low_alert || self.snapshot.is_some() {
            return;
        }
        let shown = battery::shown(&battery::snapshot().devices, cfg.battery.low_at);
        self.battery_warned.retain(|k| shown.iter().any(|d| d.low && &d.key == k));
        let fresh: Vec<&Shown> = shown.iter().filter(|d| d.low && !d.cached && !self.battery_warned.contains(&d.key)).collect();
        let lines: Vec<String> = fresh.iter().map(|d| format!("{} battery is low ({})", d.name, value_text(d))).collect();
        self.battery_warned.extend(fresh.iter().map(|d| d.key.clone()));
        for line in lines {
            self.notify(line, false);
        }
    }

    pub(super) fn battery_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let snap = battery::snapshot();
        let low_at = cfg.battery.low_at;
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Battery", cfg);
            ui.label(RichText::new("The battery of your wireless mouse, keyboard, headset and controllers. Read when Padloom starts, when a device connects and when you press Refresh.").size(12.0).color(pal().muted));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, "Show battery levels", "Finds your devices by themselves. Off stops all reading.", &mut cfg.battery.enabled);
                });
                if !cfg.battery.enabled {
                    return;
                }
                ui.add_space(12.0);
                let shown = battery::shown(&snap.devices, low_at);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        section_title(ui, "Devices");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_enabled(!snap.reading, ghost_button("Refresh")).clicked() {
                                battery::refresh();
                            }
                            let when = if snap.reading {
                                "Reading…".to_string()
                            } else {
                                snap.when.and_then(|t| t.elapsed().ok()).map_or(String::new(), |d| format!("Read {}", age(d)))
                            };
                            ui.label(RichText::new(when).size(12.0).color(pal().muted));
                        });
                    });
                    ui.add_space(6.0);
                    if shown.is_empty() {
                        let text = if snap.when.is_none() { "Looking for your devices…" } else { "No battery found yet. Turn a wireless device on, or press Refresh." };
                        ui.label(RichText::new(text).color(pal().muted));
                    }
                    for d in &shown {
                        let entry = snap.devices.iter().find(|e| e.key == d.key);
                        device_row(ui, d, entry, low_at);
                    }
                });

                // Brands that have a way to be asked, waiting for a yes.
                if !snap.waiting.is_empty() && !cfg.battery.listen_only {
                    ui.add_space(12.0);
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        section_title(ui, "Waiting for your permission");
                        ui.label(RichText::new("These only tell their battery when asked. Asking sends the device one short question for its battery level and nothing else. Allowing a brand covers all its devices.").size(12.0).color(pal().muted));
                        ui.add_space(6.0);
                        for (vid, name) in &snap.waiting {
                            ui.horizontal(|ui| {
                                let name = if name.trim().is_empty() { "A device".to_string() } else { name.clone() };
                                ui.label(format!("{name}  ·  {}", brand(*vid)));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.add(primary_button(&format!("Allow {}", brand(*vid)))).clicked() && !cfg.battery.allowed.contains(vid) {
                                        cfg.battery.allowed.push(*vid);
                                        cfg.battery.allowed.sort_unstable();
                                    }
                                });
                            });
                        }
                    });
                }

                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Dock");
                    toggle_row(ui, "Show the dock", "A small strip of battery rings at the side of the screen", &mut cfg.battery.dock);
                    toggle_row(ui, "Tuck it away", "Only a thin bar shows at the edge; point at the bar and the dock slides out", &mut cfg.battery.dock_autohide);
                    ui.label(RichText::new("Rest the pointer on it and it opens out with names. Click it for the full panel, where a device Padloom can't read can be reported. Drag it up, down or to the other side. It hides while a full-screen app is in front, and never takes the keyboard from what you are doing.").size(12.0).color(pal().muted));
                    if !shown.is_empty() {
                        // What it looks like, closed and opened out.
                        ui.add_space(8.0);
                        let size = super::battery_dock::open_size(shown.len());
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y + 16.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, Rounding::same(8.0), pal().bg);
                        let closed = egui::Rect::from_min_size(rect.left_top() + vec2(0.0, 8.0), size);
                        super::battery_dock::paint(ui.painter(), closed, &shown, &super::battery_dock::View::still(false, 0.0));
                        let open = egui::Rect::from_min_size(egui::pos2(rect.right() - size.x, rect.top() + 8.0), size);
                        super::battery_dock::paint(ui.painter(), open, &shown, &super::battery_dock::View::still(true, 1.0));
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "at rest   ·   pointer resting on it", egui::FontId::proportional(11.5), pal().faint);
                    }
                    ui.add_space(8.0);
                    toggle_row(ui, "Warn when a battery is low", "A note in Padloom, and a red ring on the dock", &mut cfg.battery.low_alert);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Low at");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::Slider::new(&mut cfg.battery.low_at, 5..=50).suffix("%"));
                        });
                    });
                });

                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Asking devices");
                    toggle_row(ui, "Listen only", "Never ask a device anything. Only what devices and Windows report by themselves is shown.", &mut cfg.battery.listen_only);
                    if !cfg.battery.allowed.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new("Brands Padloom may ask").size(12.0).color(pal().muted));
                        let mut drop = None;
                        for vid in &cfg.battery.allowed {
                            ui.horizontal(|ui| {
                                ui.label(brand(*vid));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.add(ghost_button("Stop asking")).clicked() {
                                        drop = Some(*vid);
                                    }
                                });
                            });
                        }
                        if let Some(vid) = drop {
                            cfg.battery.allowed.retain(|v| *v != vid);
                        }
                    }
                });

                let others: Vec<&Entry> = snap.devices.iter().filter(|e| e.shows_as_other()).collect();
                if !others.is_empty() {
                    ui.add_space(12.0);
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        section_title(ui, "Connected, no battery shown");
                        ui.label(RichText::new("Wired devices have none. If one of these is wireless and should show a battery, report it: the report opens on Padloom's GitHub page already filled in, and you only say what the device is.").size(12.0).color(pal().muted));
                        ui.add_space(6.0);
                        for e in others {
                            other_row(ui, e);
                        }
                    });
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(RichText::new("Battery reading is a port of ").size(11.5).color(pal().faint));
                    ui.hyperlink_to(RichText::new("Joule").size(11.5), "https://github.com/DillanCidral/Joule");
                    ui.label(RichText::new(" by Dillan Cidral, under the AGPL-3.0 licence.").size(11.5).color(pal().faint));
                });
            });
        });
        // The age text and a reading in progress move on by themselves.
        ctx.request_repaint_after(Duration::from_secs(if snap.reading { 0 } else { 5 }));
    }
}

fn device_row(ui: &mut egui::Ui, d: &Shown, entry: Option<&Entry>, low_at: u8) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), pal().card_hi.gamma_multiply(0.5));
    ring(p, rect.left_center() + vec2(30.0, 0.0), 19.0, d, low_at, pal().text);
    let mut sub = sub_text(d);
    if let Some(c) = entry.filter(|_| d.cached).and_then(|e| e.cache.as_ref()) {
        sub += &format!("{}last seen {}", if sub.is_empty() { "" } else { " · " }, age(c.age()));
    } else if entry.is_some_and(|e| e.live) {
        sub += if sub.is_empty() { "live" } else { " · live" };
    }
    let x = rect.left() + 62.0;
    p.text(egui::pos2(x, rect.center().y - 9.0), egui::Align2::LEFT_CENTER, &d.name, egui::FontId::new(14.0, semibold()), pal().text);
    p.text(egui::pos2(x, rect.center().y + 10.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(12.0), pal().muted);
    let col = if d.low { pal().danger } else { pal().text };
    p.text(rect.right_center() - vec2(14.0, 0.0), egui::Align2::RIGHT_CENTER, value_text(d), egui::FontId::new(16.0, semibold()), col);
    ui.add_space(4.0);
}

fn other_row(ui: &mut egui::Ui, e: &Entry) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(&e.name);
            let why = match e.reading.status {
                Status::Unsupported => e.reading.detail.clone().unwrap_or_default(),
                Status::Error => format!("Couldn't be read: {}", e.reading.detail.clone().unwrap_or_default()),
                _ => e.reading.detail.clone().unwrap_or_else(|| "Nothing came back this time".to_string()),
            };
            let line = [e.kind.label(), e.hardware_id.as_str(), why.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            ui.label(RichText::new(line).size(11.5).color(pal().muted));
        });
        if e.reading.status == Status::Unsupported {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = RichText::new("Not recognised? Report it").size(12.0).color(pal().accent);
                let tip = "Opens a report on Padloom's GitHub page in your browser, already filled in with what this device says it is (never a serial number). You only type what the device is, then press Submit. You need a GitHub account.";
                if ui.add(egui::Label::new(text).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                    crate::report::open_battery(e.name.clone(), e.hardware_id.clone(), e.kind.label().to_string());
                }
            });
        }
    });
    ui.add_space(4.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_battery_reads_as_plain_words() {
        let d = |percent, level: Option<&str>, charging| Shown { percent, level: level.map(str::to_string), charging, kind: "Mouse".into(), origin: "Dongle".into(), ..Default::default() };
        assert_eq!((value_text(&d(Some(72), None, false)), ring_text(&d(Some(72), None, false))), ("72%".to_string(), "72".to_string()));
        assert_eq!((value_text(&d(None, Some("MEDIUM"), false)), ring_text(&d(None, Some("MEDIUM"), false))), ("Medium".to_string(), "Med".to_string()));
        // On charge with no level: said so, never a made-up number.
        assert_eq!((value_text(&d(None, None, true)), ring_text(&d(None, None, true))), ("Charging".to_string(), String::new()));
        assert_eq!(sub_text(&d(Some(40), None, true)), "Mouse · Dongle · charging");
        assert_eq!(sub_text(&d(None, None, true)), "Mouse · Dongle");
        assert_eq!((ring_fraction(&d(Some(25), None, false)), ring_fraction(&d(None, Some("FULL"), false))), (0.25, 0.95));
        assert_eq!([age(Duration::from_secs(20)), age(Duration::from_secs(190)), age(Duration::from_secs(7300)), age(Duration::from_secs(400_000))], ["just now", "3 min ago", "2 h ago", "4 days ago"]);
        assert_eq!((brand(0x046D), brand(0x1234)), ("Logitech".to_string(), "brand 1234".to_string()));
    }
}
