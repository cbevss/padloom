//! How the Tracker tab looks. It has a look of its own, apart from the rest of the app: a dark
//! slate, panels with hairlines, numbers set large, bars and rings in place of bare figures.

use super::theme::{lerp_color, rt, semibold, ts};
use crate::tracker;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke};
use serde_json::Value;

pub(super) const BG: Color32 = Color32::from_rgb(0x0A, 0x0D, 0x14);
pub(super) const PANEL: Color32 = Color32::from_rgb(0x11, 0x16, 0x21);
pub(super) const RAISED: Color32 = Color32::from_rgb(0x19, 0x20, 0x2E);
pub(super) const LINE: Color32 = Color32::from_rgb(0x26, 0x2F, 0x42);
pub(super) const TEXT: Color32 = Color32::from_rgb(0xEE, 0xF2, 0xF8);
pub(super) const MUTED: Color32 = Color32::from_rgb(0x98, 0xA5, 0xBA);
pub(super) const FAINT: Color32 = Color32::from_rgb(0x66, 0x73, 0x8B);
pub(super) const WIN: Color32 = Color32::from_rgb(0x35, 0xD6, 0x9B);
pub(super) const LOSS: Color32 = Color32::from_rgb(0xFF, 0x5E, 0x6E);
pub(super) const GOLD: Color32 = Color32::from_rgb(0xFF, 0xC4, 0x4D);
pub(super) const ACCENT: Color32 = Color32::from_rgb(0x3D, 0xB4, 0xFF);

/// The page's own widget colours, set on its part of the window only.
pub(super) fn dress(ui: &mut egui::Ui) {
    let style = ui.style_mut();
    style.interaction.selectable_labels = false;
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.extreme_bg_color = Color32::from_rgb(0x0C, 0x10, 0x19);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.weak_bg_fill = RAISED;
        w.bg_fill = RAISED;
        w.bg_stroke = Stroke::new(1.0_f32, LINE);
        w.fg_stroke = Stroke::new(1.0_f32, TEXT);
        w.rounding = Rounding::same(8.0);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.7));
}

pub(super) fn num(v: f64) -> String {
    let digits = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0.0 { format!("-{out}") } else { out }
}

pub(super) fn signed(v: f64) -> String {
    if v > 0.0 { format!("+{}", num(v)) } else { num(v) }
}

pub(super) fn pct(v: f64) -> String {
    format!("{v:.1}%")
}

pub(super) fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// "#3b6183" as a colour.
pub(super) fn hex(text: &str) -> Option<Color32> {
    let h = text.trim_start_matches('#');
    (h.len() == 6 && h.is_ascii()).then(|| Color32::from_rgb(u8::from_str_radix(&h[0..2], 16).unwrap_or(128), u8::from_str_radix(&h[2..4], 16).unwrap_or(128), u8::from_str_radix(&h[4..6], 16).unwrap_or(128)))
}

/// A season's own colour, as the game's lists give it.
pub(super) fn season_tint(config: Option<&Value>, season: &str) -> Color32 {
    config.and_then(|c| c["seasons"][season]["primary_color"].as_str()).and_then(hex).unwrap_or(ACCENT)
}

/// "Y11S4" for a season, when the lists say which it is.
pub(super) fn season_code(config: Option<&Value>, season: &str) -> String {
    let s = config.map(|c| &c["seasons"][season]);
    match s.map(|s| (tracker::n(&s["year"]), tracker::n(&s["season"]))) {
        Some((y, n)) if y > 0.0 => format!("Y{y:.0}S{n:.0}"),
        _ => String::new(),
    }
}

/// Text that is a name or a number from stats.cc: shown as it is, never translated.
pub(super) fn plain(text: impl Into<String>) -> RichText {
    RichText::new(text)
}

pub(super) fn bold(text: RichText) -> RichText {
    text.family(semibold())
}

pub(super) fn kd_colour(kd: f64) -> Color32 {
    if kd >= 1.2 {
        WIN
    } else if kd >= 1.0 {
        TEXT
    } else if kd >= 0.8 {
        MUTED
    } else {
        LOSS
    }
}

pub(super) fn rate_colour(percent: f64) -> Color32 {
    if percent >= 55.0 {
        WIN
    } else if percent >= 45.0 {
        TEXT
    } else {
        LOSS
    }
}

pub(super) fn outcome_colour(outcome: &str) -> Color32 {
    match outcome {
        "win" => WIN,
        "loss" => LOSS,
        _ => FAINT,
    }
}

pub(super) fn note(ui: &mut egui::Ui, text: impl Into<String>, colour: Color32) {
    ui.add(egui::Label::new(rt(text).size(12.0).color(colour)).wrap());
}

/// A rounded box filled with a blend of colours: `colour` is asked for each corner of the
/// outline by where it is in the box, 0 to 1 across and down.
pub(super) fn gradient(painter: &egui::Painter, rect: Rect, radius: f32, colour: impl Fn(f32, f32) -> Color32) {
    let at = |p: egui::Pos2| colour(((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0), ((p.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0));
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), at(rect.center()));
    let corners = [(rect.right() - r, rect.top() + r, -90.0_f32), (rect.right() - r, rect.bottom() - r, 0.0), (rect.left() + r, rect.bottom() - r, 90.0), (rect.left() + r, rect.top() + r, 180.0)];
    let mut count = 0u32;
    for (cx, cy, start) in corners {
        for step in 0..=6 {
            let a = (start + 15.0 * step as f32).to_radians();
            let p = pos2(cx + r * a.cos(), cy + r * a.sin());
            mesh.colored_vertex(p, at(p));
            count += 1;
        }
    }
    for i in 0..count {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % count);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The frame every block of the page sits in.
pub(super) fn panel() -> egui::Frame {
    egui::Frame::none().fill(PANEL).stroke(Stroke::new(1.0_f32, LINE)).rounding(Rounding::same(12.0)).inner_margin(egui::Margin::same(14.0))
}

/// A block's title, with a quiet line at its right.
pub(super) fn head(ui: &mut egui::Ui, title: &str, side: Option<String>) {
    ui.horizontal(|ui| {
        let (bar, _) = ui.allocate_exact_size(vec2(3.0, 14.0), Sense::hover());
        ui.painter().rect_filled(bar, Rounding::same(1.5), ACCENT);
        ui.label(bold(rt(title)).size(13.5).color(TEXT));
        if let Some(side) = side {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(plain(side).size(11.5).color(FAINT)).truncate());
            });
        }
    });
    ui.add_space(6.0);
}

/// A titled block as wide as the room it is given.
pub(super) fn boxed(ui: &mut egui::Ui, title: &str, side: Option<String>, add: impl FnOnce(&mut egui::Ui)) {
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        head(ui, title, side);
        add(ui);
    });
    ui.add_space(10.0);
}

pub(super) fn paint_bar(painter: &egui::Painter, r: Rect, share: f64, colour: Color32) {
    let round = Rounding::same(r.height() / 2.0);
    painter.rect_filled(r, round, LINE);
    let w = r.width() * share.clamp(0.0, 1.0) as f32;
    if w > 0.5 {
        painter.rect_filled(Rect::from_min_size(r.min, vec2(w.max(r.height()), r.height())), round, colour);
    }
}

/// A bar filled to a share of its width.
pub(super) fn bar(ui: &mut egui::Ui, width: f32, share: f64, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 5.0), Sense::hover());
    paint_bar(ui.painter(), r, share, colour);
}

/// One bar cut into coloured lengths, such as won, lost and left.
pub(super) fn split_bar(ui: &mut egui::Ui, width: f32, height: f32, parts: &[(f64, Color32)]) {
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let whole: f64 = parts.iter().map(|p| p.0).sum();
    ui.painter().rect_filled(r, Rounding::same(height / 2.0), LINE);
    if whole <= 0.0 {
        return;
    }
    let painter = ui.painter().with_clip_rect(r);
    let mut x = r.left();
    for (n, (amount, colour)) in parts.iter().enumerate() {
        let w = r.width() * (*amount / whole) as f32;
        if w <= 0.0 {
            continue;
        }
        let last = n + 1 == parts.len() || parts[n + 1..].iter().all(|p| p.0 <= 0.0);
        let round = Rounding { nw: if x <= r.left() { height / 2.0 } else { 0.0 }, sw: if x <= r.left() { height / 2.0 } else { 0.0 }, ne: if last { height / 2.0 } else { 0.0 }, se: if last { height / 2.0 } else { 0.0 } };
        painter.rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2(w - if last { 0.0 } else { 2.0 }, height)), round, *colour);
        x += w;
    }
}

/// A figure with a bar after it, for a table: "61.9%" and how full that is.
pub(super) fn metered(ui: &mut egui::Ui, text: String, share: f64, colour: Color32, text_colour: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, FontId::proportional(12.5), text_colour);
    let b = Rect::from_min_max(pos2(r.left() + 50.0, r.center().y - 2.5), pos2(r.right() - 6.0, r.center().y + 2.5));
    if b.width() > 14.0 {
        paint_bar(ui.painter(), b, share, colour);
    }
}

/// A ring filled to a share, with a figure in its middle.
pub(super) fn ring(ui: &mut egui::Ui, size: f32, share: f64, colour: Color32, big: String, small: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let (c, radius) = (r.center(), size / 2.0 - 6.0);
    let arc = |to: f32| -> Vec<egui::Pos2> {
        let steps = 72;
        (0..=steps).map(|i| {
            let a = to * i as f32 / steps as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            pos2(c.x + radius * a.cos(), c.y + radius * a.sin())
        }).collect()
    };
    let painter = ui.painter();
    painter.add(egui::Shape::line(arc(1.0), Stroke::new(7.0_f32, LINE)));
    let share = share.clamp(0.0, 1.0) as f32;
    if share > 0.003 {
        painter.add(egui::Shape::line(arc(share), Stroke::new(7.0_f32, colour)));
    }
    painter.text(c - vec2(0.0, 6.0), Align2::CENTER_CENTER, big, FontId::new(size * 0.2, semibold()), TEXT);
    painter.text(c + vec2(0.0, size * 0.15), Align2::CENTER_CENTER, ts(small), FontId::proportional(10.5), MUTED);
}

/// One figure: what it is, the figure, and a line under it.
pub(super) fn stat(ui: &mut egui::Ui, width: f32, label: &str, value: String, under: String, colour: Color32) {
    ui.allocate_ui_with_layout(vec2(width, 48.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add(egui::Label::new(rt(label).size(11.0).color(MUTED)).truncate());
        ui.add(egui::Label::new(bold(plain(value)).size(19.0).color(colour)).truncate());
        if !under.is_empty() {
            ui.add(egui::Label::new(plain(under).size(10.5).color(FAINT)).truncate());
        }
    });
}

/// One headline figure in a box of its own, with a mark for whether it is up or down on the
/// season before and what it was then.
pub(super) fn trend_card(ui: &mut egui::Ui, width: f32, label: &str, value: String, now: f64, before: Option<(f64, String)>) {
    panel().show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(width - 28.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(rt(label).size(12.0).color(MUTED));
            ui.horizontal(|ui| {
                ui.label(bold(plain(value)).size(27.0).color(TEXT));
                if let Some((was, _)) = &before {
                    if (now - *was).abs() > 1e-9 {
                        let up = now > *was;
                        let (r, _) = ui.allocate_exact_size(vec2(24.0, 16.0), Sense::hover());
                        let colour = if up { WIN } else { LOSS };
                        let y = |v: f32| if up { r.bottom() - 2.0 - v * 12.0 } else { r.top() + 2.0 + v * 12.0 };
                        let line = vec![pos2(r.left() + 1.0, y(0.0)), pos2(r.left() + 8.0, y(0.55)), pos2(r.left() + 12.0, y(0.3)), pos2(r.left() + 21.0, y(1.0))];
                        ui.painter().add(egui::Shape::line(line, Stroke::new(2.0_f32, colour)));
                        ui.painter().add(egui::Shape::line(vec![pos2(r.left() + 15.0, y(1.0)), pos2(r.left() + 21.0, y(1.0)), pos2(r.left() + 21.0, y(0.55))], Stroke::new(2.0_f32, colour)));
                    }
                }
            });
            ui.label(plain(match &before {
                Some((_, text)) => tf!("{} last season", text),
                None => "\u{2013}".to_string(),
            }).size(11.0).color(FAINT));
        });
    });
}

/// Values over days as a filled line from nought up, with the day under the pointer.
pub(super) fn area_chart(ui: &mut egui::Ui, height: f32, points: &[(String, f64)], colour: Color32, show: impl Fn(f64) -> String) {
    if points.len() < 2 {
        return note(ui, "Not enough days played yet to draw a line.", MUTED);
    }
    let hi = points.iter().map(|p| p.1).fold(0.0, f64::max).max(1e-6) * 1.15;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plot = Rect::from_min_max(pos2(rect.left() + 34.0, rect.top() + 6.0), pos2(rect.right() - 8.0, rect.bottom() - 20.0));
    let at = |i: usize| pos2(plot.left() + plot.width() * i as f32 / (points.len() - 1) as f32, plot.bottom() - plot.height() * (points[i].1 / hi) as f32);
    let painter = ui.painter();
    let small = FontId::proportional(10.5);
    for step in 0..=2 {
        let y = plot.bottom() - plot.height() * step as f32 / 2.0;
        painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0_f32, LINE.gamma_multiply(0.7)));
        painter.text(pos2(rect.left(), y), Align2::LEFT_CENTER, show(hi * step as f64 / 2.0), small.clone(), FAINT);
    }
    let line: Vec<egui::Pos2> = (0..points.len()).map(at).collect();
    let mut mesh = egui::Mesh::default();
    for (i, p) in line.iter().enumerate() {
        mesh.colored_vertex(*p, colour.gamma_multiply(0.28));
        mesh.colored_vertex(pos2(p.x, plot.bottom()), colour.gamma_multiply(0.0));
        if i > 0 {
            let b = (i * 2) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(line.clone(), Stroke::new(2.0_f32, colour)));
    for dot in &line {
        painter.circle_filled(*dot, 3.0, PANEL);
        painter.circle_filled(*dot, 2.0, colour);
    }
    painter.text(pos2(plot.left(), rect.bottom()), Align2::LEFT_BOTTOM, &points[0].0, small.clone(), FAINT);
    painter.text(pos2(plot.right(), rect.bottom()), Align2::RIGHT_BOTTOM, &points[points.len() - 1].0, small, FAINT);
    if let Some(pointer) = response.hover_pos() {
        let nearest = (((pointer.x - plot.left()) / plot.width()).clamp(0.0, 1.0) * (points.len() - 1) as f32).round() as usize;
        painter.line_segment([pos2(line[nearest].x, plot.top()), pos2(line[nearest].x, plot.bottom())], Stroke::new(1.0_f32, MUTED.gamma_multiply(0.5)));
        painter.circle_filled(line[nearest], 4.0, TEXT);
        response.on_hover_text_at_pointer(format!("{}   {}", points[nearest].0, show(points[nearest].1)));
    }
}

/// Figures in rows of so many.
pub(super) fn stats(ui: &mut egui::Ui, columns: usize, items: &[(&str, String, String, Color32)]) {
    let gap = 10.0;
    let width = ((ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32).max(40.0);
    for line in items.chunks(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, value, under, colour) in line {
                stat(ui, width, label, value.clone(), under.clone(), *colour);
            }
        });
        ui.add_space(4.0);
    }
}

/// A small coloured tag.
pub(super) fn chip(ui: &mut egui::Ui, text: impl Into<String>, colour: Color32) {
    // Drawn by hand, so it is as tall as its text whatever row it sits in.
    let galley = ui.painter().layout_no_wrap(text.into(), FontId::proportional(11.0), colour);
    let (r, _) = ui.allocate_exact_size(galley.size() + vec2(12.0, 4.0), Sense::hover());
    ui.painter().rect_filled(r, Rounding::same(5.0), colour.gamma_multiply(0.16));
    ui.painter().galley(r.min + vec2(6.0, 2.0), galley, colour);
}

pub(super) fn btn(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(rt(text).size(12.5).color(TEXT)).fill(RAISED).stroke(Stroke::new(1.0_f32, LINE)).rounding(Rounding::same(8.0)).min_size(vec2(0.0, 28.0)))
}

pub(super) fn btn_main(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(bold(rt(text)).size(13.0).color(BG)).fill(ACCENT).rounding(Rounding::same(8.0)).min_size(vec2(0.0, 30.0)))
}

/// The small picture beside a tab's name.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Glyph {
    Home,
    Person,
    Pad,
    Shield,
    Pin,
    Bars,
}

impl Glyph {
    /// Drawn by hand inside a 16 by 16 box, so it takes any colour and stays sharp.
    pub(super) fn paint(self, p: &egui::Painter, r: Rect, colour: Color32) {
        let at = |x: f32, y: f32| pos2(r.left() + x, r.top() + y);
        let solid = |points: Vec<egui::Pos2>| egui::Shape::convex_polygon(points, colour, Stroke::NONE);
        match self {
            Glyph::Home => {
                p.add(solid(vec![at(8.0, 1.5), at(15.0, 8.0), at(1.0, 8.0)]));
                p.rect_filled(Rect::from_min_max(at(3.0, 8.0), at(13.0, 14.5)), Rounding::same(1.0), colour);
                p.rect_filled(Rect::from_min_max(at(6.7, 10.5), at(9.3, 14.5)), Rounding::ZERO, PANEL);
            }
            Glyph::Person => {
                p.circle_filled(at(8.0, 4.8), 3.2, colour);
                p.rect_filled(Rect::from_min_max(at(2.0, 9.5), at(14.0, 15.0)), Rounding { nw: 6.0, ne: 6.0, sw: 1.0, se: 1.0 }, colour);
            }
            Glyph::Pad => {
                p.rect_filled(Rect::from_min_max(at(0.5, 4.0), at(15.5, 13.0)), Rounding::same(4.5), colour);
                p.rect_filled(Rect::from_min_max(at(3.0, 7.9), at(7.0, 9.1)), Rounding::ZERO, PANEL);
                p.rect_filled(Rect::from_min_max(at(4.4, 6.5), at(5.6, 10.5)), Rounding::ZERO, PANEL);
                p.circle_filled(at(10.3, 9.6), 1.1, PANEL);
                p.circle_filled(at(12.6, 7.4), 1.1, PANEL);
            }
            Glyph::Shield => {
                p.add(solid(vec![at(8.0, 1.0), at(14.0, 3.2), at(14.0, 8.5), at(11.5, 12.8), at(8.0, 15.0), at(4.5, 12.8), at(2.0, 8.5), at(2.0, 3.2)]));
            }
            Glyph::Pin => {
                p.circle_filled(at(8.0, 6.0), 5.0, colour);
                p.add(solid(vec![at(3.9, 8.8), at(12.1, 8.8), at(8.0, 15.5)]));
                p.circle_filled(at(8.0, 6.0), 1.9, PANEL);
            }
            Glyph::Bars => {
                for (x, top) in [(1.5, 8.0), (6.25, 2.0), (11.0, 5.5)] {
                    p.rect_filled(Rect::from_min_max(at(x, top), at(x + 3.5, 14.5)), Rounding::same(1.0), colour);
                }
            }
        }
    }
}

/// A few choices side by side, one lit.
pub(super) fn pick<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    egui::Frame::none().fill(RAISED).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::same(3.0)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (option, name) in options {
                let on = *value == *option;
                let text = if on { bold(rt(*name)).color(BG) } else { rt(*name).color(MUTED) };
                if ui.add(egui::Button::new(text.size(12.5)).fill(if on { ACCENT } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).rounding(Rounding::same(7.0)).min_size(vec2(0.0, 24.0))).clicked() {
                    *value = *option;
                }
            }
        });
    });
}

/// The page's sub-tabs: names in a row, the open one underlined.
pub(super) fn tabs<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str, Glyph)]) {
    let mut under = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(4.0);
        for (option, name, glyph) in options {
            let on = *value == *option;
            let colour = if on { TEXT } else { MUTED };
            let (icon, drawn) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
            glyph.paint(ui.painter(), icon, if on { ACCENT } else { MUTED });
            let shown = ui.add(egui::Label::new(bold(rt(*name)).size(14.0).color(colour)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            if on {
                under = Some(icon.union(shown.rect));
            }
            if shown.clicked() || drawn.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *value = *option;
            }
            ui.add_space(16.0);
        }
    });
    ui.add_space(2.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_min_size(pos2(line.left(), line.bottom() - 1.0), vec2(line.width(), 1.0)), Rounding::ZERO, LINE);
    if let Some(r) = under {
        ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), line.top()), pos2(r.right(), line.bottom())), Rounding::same(1.5), ACCENT);
    }
}

/// How a row's room is shared between its columns.
pub(super) fn widths(total: f32, weights: &[f32]) -> Vec<f32> {
    let sum: f32 = weights.iter().sum();
    weights.iter().map(|w| (total - 16.0) * w / sum.max(0.01)).collect()
}

/// A table's row being filled, a cell at a time.
pub(super) struct Row<'a> {
    pub ui: &'a mut egui::Ui,
    rect: Rect,
    widths: &'a [f32],
    at: usize,
    x: f32,
}

impl Row<'_> {
    pub fn cell(&mut self, add: impl FnOnce(&mut egui::Ui)) {
        let w = self.widths.get(self.at).copied().unwrap_or(0.0);
        let r = Rect::from_min_size(pos2(self.x, self.rect.top()), vec2((w - 8.0).max(0.0), self.rect.height()));
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
        child.set_clip_rect(r.intersect(self.ui.clip_rect()));
        add(&mut child);
        self.x += w;
        self.at += 1;
    }

    pub fn text(&mut self, text: impl Into<String>, colour: Color32) {
        let text = text.into();
        self.cell(|ui| {
            ui.add(egui::Label::new(plain(text).size(12.5).color(colour)).truncate());
        });
    }

    pub fn strong(&mut self, text: impl Into<String>, colour: Color32) {
        let text = text.into();
        self.cell(|ui| {
            ui.add(egui::Label::new(bold(plain(text)).size(12.5).color(colour)).truncate());
        });
    }
}

/// A table's row: lit under the pointer, and it says when it is clicked.
pub(super) fn row(ui: &mut egui::Ui, widths: &[f32], height: f32, fill: Option<Color32>, add: impl FnOnce(&mut Row)) -> egui::Response {
    let total: f32 = widths.iter().sum::<f32>() + 16.0;
    let (rect, response) = ui.allocate_exact_size(vec2(total, height), Sense::click());
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, Rounding::same(7.0), fill);
    }
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, Rounding::same(7.0), Color32::from_white_alpha(7));
    }
    let mut filling = Row { ui, rect, widths, at: 0, x: rect.left() + 8.0 };
    add(&mut filling);
    response
}

/// A table's headings. Says which one was clicked; the one the table is sorted by is lit.
pub(super) fn header(ui: &mut egui::Ui, widths: &[f32], names: &[&str], sorted: Option<usize>) -> Option<usize> {
    let total: f32 = widths.iter().sum::<f32>() + 16.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 22.0), Sense::hover());
    let mut clicked = None;
    let mut x = rect.left() + 8.0;
    for (i, name) in names.iter().enumerate() {
        let w = widths.get(i).copied().unwrap_or(0.0);
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2((w - 8.0).max(0.0), rect.height()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
        child.set_clip_rect(r.intersect(ui.clip_rect()));
        if child.add(egui::Label::new(rt(*name).size(11.0).color(if sorted == Some(i) { ACCENT } else { FAINT })).truncate().sense(Sense::click())).clicked() {
            clicked = Some(i);
        }
        x += w;
    }
    ui.painter().rect_filled(Rect::from_min_size(pos2(rect.left(), rect.bottom() - 1.0), vec2(rect.width(), 1.0)), Rounding::ZERO, LINE);
    clicked
}

/// Every other row of a table is a shade lighter.
pub(super) fn stripe(n: usize) -> Option<Color32> {
    (n % 2 == 1).then(|| Color32::from_white_alpha(4))
}

/// A box that stands out from its panel, with a coloured edge at its left.
pub(super) fn feature(ui: &mut egui::Ui, width: f32, edge: Color32, add: impl FnOnce(&mut egui::Ui)) {
    let shown = egui::Frame::none().fill(lerp_color(PANEL, edge, 0.07)).stroke(Stroke::new(1.0_f32, LINE)).rounding(Rounding::same(12.0)).inner_margin(egui::Margin { left: 16.0, right: 12.0, top: 12.0, bottom: 12.0 }).show(ui, |ui| {
        // Top to bottom whatever row the box itself stands in.
        ui.vertical(|ui| {
            ui.set_width(width - 28.0);
            add(ui);
        });
    });
    let r = shown.response.rect;
    ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 1.0, r.top() + 10.0), pos2(r.left() + 4.0, r.bottom() - 10.0)), Rounding::same(1.5), edge);
}

/// A rank's picture at a size, made once and kept: the built-in PNG brought down to the dots
/// it will fill, so it stays sharp when small and on a scaled-up screen.
pub(super) fn rank_texture(ctx: &egui::Context, name: &'static str, size: f32) -> Option<egui::TextureHandle> {
    art_texture(ctx, "rank", name, crate::ranks::art(name)?, size)
}

/// An operator's own icon in a square of its own; a bar of the operator's colour where there
/// is no icon for it yet.
pub(super) fn operator_icon(ui: &mut egui::Ui, slug: &str, size: f32, tint: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    match crate::operator_art::art(slug).and_then(|(name, png)| art_texture(ui.ctx(), "operator", name, png, size)) {
        Some(texture) => {
            ui.painter().image(texture.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(3.0, size * 0.75)), Rounding::same(1.5), tint);
        }
    }
}

fn art_texture(ctx: &egui::Context, kind: &'static str, name: &'static str, png: &'static [u8], size: f32) -> Option<egui::TextureHandle> {
    let px = ((size * ctx.pixels_per_point()).ceil() as u32).clamp(8, 512);
    let id = egui::Id::new((kind, "art", name, px));
    if let Some(kept) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(kept);
    }
    let art = crate::toast::Art::of(png)?.sized(px);
    let texture = ctx.load_texture(format!("{kind}-{name}-{px}"), egui::ColorImage::from_rgba_premultiplied([art.side as usize, art.side as usize], &art.dots), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// A rank's badge: the game's own picture for it, with its name when pointed at. A rank with
/// no picture leaves its space empty rather than show a stand-in.
pub(super) fn rank_badge(ui: &mut egui::Ui, config: Option<&Value>, rank: &str, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if let Some(texture) = crate::ranks::icon_for_slug(rank).and_then(|name| rank_texture(ui.ctx(), name, size)) {
        ui.painter().image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    if rank.is_empty() { response } else { response.on_hover_text(tracker::name(config, "ranks", rank)) }
}

/// A rank as a badge and its name in its tier's colour, for a table.
pub(super) fn rank_cell(ui: &mut egui::Ui, config: Option<&Value>, rank: &str, size: f32) {
    rank_badge(ui, config, rank, size);
    if !rank.is_empty() {
        ui.add(egui::Label::new(plain(tracker::name(config, "ranks", rank)).size(12.0).color(tracker::rank_colour(config, rank).map_or(MUTED, rgb))).truncate());
    }
}

/// The colour of a rank's tier, or plain text when the lists aren't in.
pub(super) fn rank_tint(config: Option<&Value>, rank: &str) -> Color32 {
    tracker::rank_colour(config, rank).map_or(TEXT, rgb)
}
