//! How the Tracker tab looks: the app's own colours and lettering, with figures set large, and
//! the colour of a player's rank as the one light on the page.

use super::theme::{self, card, display, figures, lerp_color, pal, rt, semibold, ts};
use super::veil;
use crate::tracker;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Rounding, Sense, Stroke};
use serde_json::Value;

pub(super) fn ink() -> Color32 {
    pal().text
}

pub(super) fn muted() -> Color32 {
    pal().muted
}

pub(super) fn faint() -> Color32 {
    lerp_color(pal().faint, pal().muted, 0.45)
}

pub(super) fn line() -> Color32 {
    pal().border
}

pub(super) fn accent() -> Color32 {
    pal().accent
}

pub(super) fn win() -> Color32 {
    if pal().light { Color32::from_rgb(0x08, 0x80, 0x5A) } else { Color32::from_rgb(0x35, 0xD6, 0x9B) }
}

pub(super) fn loss() -> Color32 {
    if pal().light { Color32::from_rgb(0xCC, 0x33, 0x47) } else { Color32::from_rgb(0xFF, 0x5E, 0x6E) }
}

pub(super) fn gold() -> Color32 {
    if pal().light { Color32::from_rgb(0x8F, 0x5D, 0x00) } else { Color32::from_rgb(0xFF, 0xC4, 0x4D) }
}

/// How bright a colour is to the eye, 0 to 1, as contrast is worked out.
fn brightness(c: Color32) -> f32 {
    let part = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
}

pub(super) fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (brightness(a), brightness(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A colour of the game's brought far enough towards the text's to be read on a card.
pub(super) fn legible(colour: Color32) -> Color32 {
    (0..=10).map(|step| lerp_color(colour, ink(), step as f32 / 10.0)).find(|c| contrast(*c, pal().card) >= 4.5).unwrap_or_else(ink)
}

/// The page's own touches, on its part of the window only: words can't be marked, and a row of
/// them is no taller than they are.
pub(super) fn dress(ui: &mut egui::Ui) {
    ui.style_mut().interaction.selectable_labels = false;
    ui.spacing_mut().interact_size.y = 18.0;
}

/// Makes room again for what is pressed, such as a list to choose from.
pub(super) fn roomy(ui: &mut egui::Ui) {
    ui.spacing_mut().interact_size.y = theme::CTL_H;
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
    if v < 0.0 && digits != "0" { format!("-{out}") } else { out }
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
    config.and_then(|c| c["seasons"][season]["primary_color"].as_str()).and_then(hex).unwrap_or_else(accent)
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

/// Names and headline figures, in the display lettering.
pub(super) fn din(text: RichText) -> RichText {
    text.family(display())
}

/// Figures in running lines and tables, each as wide as the next.
pub(super) fn fig(text: RichText) -> RichText {
    text.family(figures())
}

pub(super) fn kd_colour(kd: f64) -> Color32 {
    if kd >= 1.2 {
        win()
    } else if kd >= 0.8 {
        ink()
    } else {
        loss()
    }
}

pub(super) fn rate_colour(percent: f64) -> Color32 {
    if percent >= 55.0 {
        win()
    } else if percent >= 45.0 {
        ink()
    } else {
        loss()
    }
}

/// Up is good, down is bad, and nought is neither.
pub(super) fn way_colour(v: f64) -> Color32 {
    if v > 0.0 {
        win()
    } else if v < 0.0 {
        loss()
    } else {
        ink()
    }
}

pub(super) fn outcome_colour(outcome: &str) -> Color32 {
    match outcome {
        "win" => win(),
        "loss" => loss(),
        _ => faint(),
    }
}

pub(super) fn note(ui: &mut egui::Ui, text: impl Into<String>, colour: Color32) {
    ui.add(egui::Label::new(rt(text).size(12.5).color(colour)).wrap());
}

/// A rounded box filled with a blend of colours: `colour` is asked for points across the box
/// by where they are in it, 0 to 1 across and down.
pub(super) fn gradient(painter: &egui::Painter, rect: Rect, radius: f32, colour: impl Fn(f32, f32) -> Color32) {
    const DOWN: usize = 4;
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let (w, h) = (rect.width().max(1.0), rect.height().max(1.0));
    // Upright cuts through the box: close together round the corners, even in between.
    let mut cuts: Vec<f32> = (0..=6).map(|i| r * (1.0 - (i as f32 * 15.0).to_radians().cos())).collect();
    cuts.extend((1..16).map(|i| r + (w - 2.0 * r) * i as f32 / 16.0));
    cuts.extend((0..=6).rev().map(|i| w - r * (1.0 - (i as f32 * 15.0).to_radians().cos())));
    let mut mesh = egui::Mesh::default();
    for x in &cuts {
        let near = x.min(w - x).min(r);
        let inset = r - (r * r - (r - near) * (r - near)).max(0.0).sqrt();
        for step in 0..=DOWN {
            let y = inset + (h - 2.0 * inset) * step as f32 / DOWN as f32;
            mesh.colored_vertex(rect.min + vec2(*x, y), colour(x / w, y / h));
        }
    }
    let column = DOWN as u32 + 1;
    for i in 0..cuts.len() as u32 - 1 {
        for step in 0..DOWN as u32 {
            let a = i * column + step;
            mesh.add_triangle(a, a + 1, a + column);
            mesh.add_triangle(a + 1, a + column, a + column + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// A box with a solid edge of a colour at its left, for a row that goes by it: a match won or
/// lost, a season, a team.
pub(super) fn edged(painter: &egui::Painter, rect: Rect, round: f32, tint: Color32, lit: bool) {
    painter.rect(rect, Rounding::same(round), if lit { pal().card_hi } else { pal().card }, Stroke::new(1.0_f32, line()));
    let edge = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
    painter.with_clip_rect(edge.intersect(painter.clip_rect())).rect_filled(rect, Rounding::same(round), tint);
}

/// The frame most blocks of the page sit in: the app's card, a little closer set.
pub(super) fn panel() -> egui::Frame {
    card().inner_margin(egui::Margin { left: 18.0, right: 18.0, top: 14.0, bottom: 16.0 })
}

/// A block's title, with a quiet line at its right.
pub(super) fn head(ui: &mut egui::Ui, title: &str, side: Option<String>) {
    ui.horizontal(|ui| {
        ui.label(din(rt(title)).size(theme::SECTION).color(ink()));
        if let Some(side) = side {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(plain(side).size(12.0).color(faint())).truncate());
            });
        }
    });
    ui.add_space(10.0);
}

/// How far apart the page's blocks are.
pub(super) const GAP: f32 = 14.0;

/// A titled block as wide as the room it is given.
pub(super) fn boxed(ui: &mut egui::Ui, title: &str, side: Option<String>, add: impl FnOnce(&mut egui::Ui)) {
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        head(ui, title, side);
        add(ui);
    });
    ui.add_space(GAP);
}

/// Blocks beside one another, each in a column of its own; under one another in a narrow window.
pub(super) fn columns(ui: &mut egui::Ui, shares: &[f32], narrow: f32, mut add: impl FnMut(&mut egui::Ui, usize)) {
    let full = ui.available_width();
    if full < narrow {
        for n in 0..shares.len() {
            add(ui, n);
        }
        return;
    }
    let whole: f32 = shares.iter().sum();
    let room = full - GAP * (shares.len() as f32 - 1.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (n, share) in shares.iter().enumerate() {
            let w = room * share / whole;
            ui.allocate_ui_with_layout(vec2(w, 10.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.x = 8.0;
                add(ui, n);
            });
        }
    });
}

pub(super) fn paint_bar(painter: &egui::Painter, r: Rect, share: f64, colour: Color32) {
    let round = Rounding::same(r.height() / 2.0);
    painter.rect_filled(r, round, line());
    let w = r.width() * share.clamp(0.0, 1.0) as f32;
    if w > 0.5 {
        painter.rect_filled(Rect::from_min_size(r.min, vec2(w.max(r.height()), r.height())), round, colour);
    }
}

/// A bar filled to a share of its width.
pub(super) fn bar(ui: &mut egui::Ui, width: f32, share: f64, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    paint_bar(ui.painter(), r, share, colour);
}

/// One bar cut into coloured lengths, such as won, lost and left.
pub(super) fn split_bar(ui: &mut egui::Ui, width: f32, height: f32, parts: &[(f64, Color32)]) {
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let whole: f64 = parts.iter().map(|p| p.0).sum();
    let end = height / 2.0;
    if whole <= 0.0 {
        ui.painter().rect_filled(r, Rounding::same(end), line());
        return;
    }
    let mut x = r.left();
    for (n, (amount, colour)) in parts.iter().enumerate() {
        let w = r.width() * (*amount / whole) as f32;
        if w <= 0.0 {
            continue;
        }
        let first = x <= r.left();
        let last = parts[n + 1..].iter().all(|p| p.0 <= 0.0);
        let round = Rounding { nw: if first { end } else { 0.0 }, sw: if first { end } else { 0.0 }, ne: if last { end } else { 0.0 }, se: if last { end } else { 0.0 } };
        ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2((w - if last { 0.0 } else { 2.0 }).max(1.0), height)), round, *colour);
        x += w;
    }
}

/// A figure with a bar after it, for a table: how many, beside the most there is.
pub(super) fn metered(ui: &mut egui::Ui, text: String, share: f64, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(r.left_center() + vec2(38.0, 0.0), Align2::RIGHT_CENTER, text, FontId::new(15.0, figures()), ink());
    let b = Rect::from_min_max(pos2(r.left() + 48.0, r.center().y - 2.0), pos2(r.right() - 4.0, r.center().y + 2.0));
    if b.width() > 14.0 {
        paint_bar(ui.painter(), b, share, colour);
    }
}

/// A share won, set against half: the bar leaves the middle to the right above 50% and to the
/// left below it, so a column of them shows at a glance where a player wins.
pub(super) fn against_half(ui: &mut egui::Ui, percent: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let p = ui.painter();
    p.text(r.left_center() + vec2(38.0, 0.0), Align2::RIGHT_CENTER, format!("{percent:.0}%"), FontId::new(15.0, figures()), ink());
    let b = Rect::from_min_max(pos2(r.left() + 48.0, r.center().y - 2.0), pos2(r.right() - 4.0, r.center().y + 2.0));
    if b.width() < 24.0 {
        return;
    }
    let mid = b.center().x;
    p.rect_filled(b, Rounding::same(2.0), line());
    // Past 20 points either way is as far as the bar goes.
    let reach = ((percent - 50.0) / 20.0).clamp(-1.0, 1.0) as f32 * b.width() / 2.0;
    if reach.abs() > 0.5 {
        p.rect_filled(Rect::from_x_y_ranges(egui::Rangef::new(mid.min(mid + reach), mid.max(mid + reach)), b.y_range()), Rounding::same(2.0), if reach > 0.0 { win() } else { loss() });
    }
    p.vline(mid, r.center().y - 5.0..=r.center().y + 5.0, Stroke::new(1.0_f32, muted()));
}

/// One figure: what it is, the figure, and a line under it.
pub(super) fn stat(ui: &mut egui::Ui, width: f32, label: &str, value: String, under: String, colour: Color32) {
    ui.allocate_ui_with_layout(vec2(width, 40.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add(egui::Label::new(rt(label).size(12.0).color(muted())).truncate());
        ui.add(egui::Label::new(din(plain(value)).size(21.0).color(colour)).truncate());
        if !under.is_empty() {
            ui.add(egui::Label::new(plain(under).size(11.5).color(faint())).truncate());
        }
    });
}

/// Figures in rows of so many.
pub(super) fn stats(ui: &mut egui::Ui, columns: usize, items: &[(&str, String, String, Color32)]) {
    let gap = 12.0;
    // In little room, fewer to a row rather than each cut short.
    let fit = columns.min(((ui.available_width() + gap) / (84.0 + gap)).floor() as usize).max(1);
    // And rows of the same length where they can be, rather than a last one left over.
    let columns = if fit >= items.len() { fit } else { (fit.div_ceil(2)..=fit).rev().find(|n| items.len() % n == 0).unwrap_or(fit) };
    let width = ((ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32).max(40.0);
    for (n, row) in items.chunks(columns).enumerate() {
        if n > 0 {
            ui.add_space(8.0);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, value, under, colour) in row {
                stat(ui, width, label, value.clone(), under.clone(), *colour);
            }
        });
    }
}

/// A ring round what the keyboard is on. What is drawn by hand has to draw its own.
pub(super) fn ring_focus(ui: &egui::Ui, response: &egui::Response, r: Rect, round: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(r.expand(1.0), Rounding::same(round + 1.0), Stroke::new(1.5_f32, accent()));
    }
}

/// A name that is the way to a page of its own: plain until it is pointed at.
pub(super) fn linked(ui: &mut egui::Ui, text: RichText, colour: Color32) -> egui::Response {
    let galley = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Truncate), ui.available_width(), egui::TextStyle::Body);
    let (r, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    let hot = response.hovered() || response.has_focus();
    let colour = if hot { ink() } else { colour };
    ui.painter().galley_with_override_text_color(r.min, galley, colour);
    if hot {
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0_f32, colour));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn link(ui: &mut egui::Ui, text: &str, size: f32, colour: Color32) -> egui::Response {
    linked(ui, plain(text).size(size), colour)
}

/// Something that can't be told or chosen here, greyed out, with why when it is pointed at.
pub(super) fn shut(ui: &mut egui::Ui, why: &str, add: impl FnOnce(&mut egui::Ui)) {
    let r = ui.add_enabled_ui(false, add).response;
    ui.interact(r.rect, r.id.with("why"), Sense::hover()).on_hover_text(theme::tx(why.to_string()));
}

/// A small mark that there is more behind a row: to the right, or down when it opens below.
pub(super) fn chevron(painter: &egui::Painter, at: egui::Pos2, down: bool, colour: Color32) {
    let shape = if down { [vec2(-4.5, -2.2), vec2(0.0, 2.2), vec2(4.5, -2.2)] } else { [vec2(-2.2, -4.5), vec2(2.2, 0.0), vec2(-2.2, 4.5)] };
    painter.add(egui::Shape::line(shape.map(|v| at + v).to_vec(), Stroke::new(1.6_f32, colour)));
}

/// Words with something to press after them, for a page or a block with nothing to show: what is
/// the matter, and the way on.
pub(super) fn dead_end(ui: &mut egui::Ui, why: impl Into<String>, colour: Color32, way: &str) -> bool {
    note(ui, why, colour);
    ui.add_space(6.0);
    ui.add(theme::ghost_button(way)).clicked()
}

/// A small filled arrowhead, up or down.
pub(super) fn arrow(p: &egui::Painter, at: egui::Pos2, up: bool, colour: Color32) {
    let y = if up { 1.0 } else { -1.0 };
    p.add(egui::Shape::convex_polygon(vec![at + vec2(0.0, -3.5 * y), at + vec2(4.5, 3.0 * y), at + vec2(-4.5, 3.0 * y)], colour, Stroke::NONE));
}

/// A small coloured tag.
pub(super) fn chip(ui: &mut egui::Ui, text: impl Into<String>, colour: Color32) -> egui::Response {
    // Drawn by hand, so it is as tall as its text whatever row it sits in.
    let galley = ui.painter().layout_no_wrap(text.into(), FontId::new(12.0, semibold()), colour);
    let (r, response) = ui.allocate_exact_size(galley.size() + vec2(14.0, 4.0), Sense::hover());
    ui.painter().rect_filled(r, Rounding::same(5.0), colour.gamma_multiply(0.14));
    ui.painter().galley(r.min + vec2(7.0, 2.0), galley, colour);
    response
}

/// Something to press that is only words, for what is seldom wanted.
pub(super) fn quiet(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(theme::ts(text), FontId::proportional(12.5), Color32::PLACEHOLDER);
    let (r, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    let colour = if response.hovered() { ink() } else { muted() };
    ui.painter().galley(r.min, galley, colour);
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0_f32, if response.hovered() { ink() } else { line() }));
    ring_focus(ui, &response, r.expand2(vec2(3.0, 1.0)), 4.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The small picture beside a tab's name.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Glyph {
    Home,
    Person,
    Bars,
    Versus,
    Gear,
    /// A match going on.
    Live,
}

impl Glyph {
    /// Drawn by hand inside a 16 by 16 box, so it takes any colour and stays sharp.
    pub(super) fn paint(self, p: &egui::Painter, r: Rect, colour: Color32) {
        let hole = pal().bg;
        let at = |x: f32, y: f32| pos2(r.left() + x, r.top() + y);
        let solid = |points: Vec<egui::Pos2>| egui::Shape::convex_polygon(points, colour, Stroke::NONE);
        match self {
            Glyph::Home => {
                p.add(solid(vec![at(8.0, 1.5), at(15.0, 8.0), at(1.0, 8.0)]));
                p.rect_filled(Rect::from_min_max(at(3.0, 8.0), at(13.0, 14.5)), Rounding::same(1.0), colour);
                p.rect_filled(Rect::from_min_max(at(6.7, 10.5), at(9.3, 14.5)), Rounding::ZERO, hole);
            }
            Glyph::Person => {
                p.circle_filled(at(8.0, 4.8), 3.2, colour);
                p.rect_filled(Rect::from_min_max(at(2.0, 9.5), at(14.0, 15.0)), Rounding { nw: 6.0, ne: 6.0, sw: 1.0, se: 1.0 }, colour);
            }
            Glyph::Live => {
                p.circle_filled(at(8.0, 8.0), 3.0, colour);
                p.circle_stroke(at(8.0, 8.0), 6.2, Stroke::new(1.4_f32, colour));
            }
            // Two arrowheads, each pointing at the other's side.
            Glyph::Versus => {
                p.add(solid(vec![at(1.0, 2.5), at(7.0, 8.0), at(1.0, 13.5)]));
                p.add(solid(vec![at(15.0, 2.5), at(15.0, 13.5), at(9.0, 8.0)]));
            }
            // Eight teeth around a ring.
            Glyph::Gear => {
                for n in 0..8 {
                    let (sin, cos) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    let to = |far: f32, off: f32| at(8.0 + cos * far - sin * off, 8.0 + sin * far + cos * off);
                    p.add(solid(vec![to(4.5, -1.7), to(7.3, -1.1), to(7.3, 1.1), to(4.5, 1.7)]));
                }
                p.circle_filled(at(8.0, 8.0), 5.3, colour);
                p.circle_filled(at(8.0, 8.0), 2.3, hole);
            }
            Glyph::Bars => {
                for (x, top) in [(1.5, 8.0), (6.25, 2.0), (11.0, 5.5)] {
                    p.rect_filled(Rect::from_min_max(at(x, top), at(x + 3.5, 14.5)), Rounding::same(1.0), colour);
                }
            }
        }
    }
}

/// The page's tabs: names already in the chosen language, in a row over a hairline, the open one
/// underlined. The line slides from one to the next. Says whether one was pressed, which may be
/// the one that is open.
pub(super) fn tabs<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, String, Glyph)]) -> bool {
    let mut pressed = false;
    const HIGH: f32 = 36.0;
    // Closer together where the names would not all fit.
    let size = 16.0;
    let laid: Vec<_> = options.iter().map(|(_, name, _)| ui.painter().layout_no_wrap(name.clone(), FontId::new(size, display()), Color32::PLACEHOLDER)).collect();
    let words: f32 = laid.iter().map(|g| g.size().x + 23.0).sum();
    let gap = ((ui.available_width() - words) / options.len() as f32).clamp(6.0, 28.0);
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
    ui.painter().hline(all.x_range(), all.bottom() - 0.5, Stroke::new(1.0_f32, line()));
    let mut x = all.left();
    let mut under = None;
    for ((option, _, glyph), galley) in options.iter().zip(laid) {
        let w = galley.size().x + 23.0;
        let r = Rect::from_min_size(pos2(x, all.top()), vec2(w, HIGH));
        let response = ui.interact(r.expand2(vec2(gap / 2.0, 0.0)), ui.id().with(("tracker-tab", x as i32)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = *value == *option;
        let colour = if on || response.hovered() { ink() } else { muted() };
        glyph.paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 8.0, r.center().y - 1.0), vec2(16.0, 16.0)), if on { accent() } else { colour });
        ui.painter().galley(pos2(r.left() + 23.0, r.center().y - galley.size().y / 2.0 - 1.0), galley, colour);
        ring_focus(ui, &response, r.expand2(vec2(4.0, -3.0)), 6.0);
        if on {
            under = Some(r);
        }
        if response.clicked() {
            *value = *option;
            pressed = true;
        }
        x += w + gap;
    }
    if let Some(r) = under {
        let id = ui.id().with("tracker-tab-line");
        let left = ui.ctx().animate_value_with_time(id.with("left"), r.left(), 0.14);
        let right = ui.ctx().animate_value_with_time(id.with("right"), r.right(), 0.14);
        ui.painter().rect_filled(Rect::from_min_max(pos2(left, all.bottom() - 3.0), pos2(right, all.bottom())), Rounding { nw: 1.5, ne: 1.5, sw: 0.0, se: 0.0 }, accent());
    }
    pressed
}

/// Tabs as one bar, each an equal part of it, the open one filled in.
pub(super) fn wide_tabs<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) {
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    ui.painter().rect(all, Rounding::same(9.0), pal().inset, Stroke::new(1.0_f32, line()));
    let each = (all.width() - 6.0) / options.len().max(1) as f32;
    for (i, (option, name)) in options.iter().enumerate() {
        let r = Rect::from_min_size(all.min + vec2(3.0 + each * i as f32, 3.0), vec2(each, all.height() - 6.0));
        let response = ui.interact(r, ui.id().with(("wide-tab", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = *value == *option;
        if on || response.hovered() {
            ui.painter().rect_filled(r, Rounding::same(7.0), if on { pal().accent_dim } else { pal().card_hi });
        }
        ring_focus(ui, &response, r.shrink(1.0), 7.0);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, ts(name), FontId::new(15.0, display()), if on || response.hovered() { ink() } else { muted() });
        if response.clicked() {
            *value = *option;
        }
    }
}

/// The tabs of a player's page, along the foot of the banner: words, the open one in the
/// accent's colour with a line under it.
pub(super) fn subtabs<T: PartialEq + Copy>(ui: &mut egui::Ui, area: Rect, value: &mut T, options: &[(T, &str)]) {
    // Set smaller where the names would not all fit beside one another.
    let set = |size: f32| -> Vec<_> { options.iter().map(|(_, name)| ui.painter().layout_no_wrap(theme::ts(name), FontId::new(size, display()), Color32::PLACEHOLDER)).collect() };
    let across = |laid: &[std::sync::Arc<egui::Galley>]| laid.iter().map(|g| g.size().x).sum::<f32>();
    let mut laid = set(15.5);
    if across(&laid) + 12.0 * options.len() as f32 > area.width() {
        laid = set(13.5);
    }
    let words = across(&laid);
    let gap = ((area.width() - words) / options.len() as f32).clamp(6.0, 44.0);
    let mut x = area.left();
    let mut under = None;
    for ((option, _), galley) in options.iter().zip(laid) {
        let r = Rect::from_min_size(pos2(x, area.top()), vec2(galley.size().x + gap, area.height()));
        let response = ui.interact(r, ui.id().with(("tracker-part", x as i32)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = *value == *option;
        let colour = if on { legible(accent()) } else if response.hovered() { ink() } else { lerp_color(muted(), ink(), 0.55) };
        ui.painter().galley(r.center() - galley.size() / 2.0, galley, colour);
        ring_focus(ui, &response, r.shrink2(vec2(2.0, 8.0)), 6.0);
        if on {
            under = Some(r);
        }
        if response.clicked() {
            *value = *option;
        }
        x = r.right();
    }
    if let Some(r) = under {
        let id = ui.id().with("tracker-part-line");
        let left = ui.ctx().animate_value_with_time(id.with("left"), r.left(), 0.14);
        let right = ui.ctx().animate_value_with_time(id.with("right"), r.right(), 0.14);
        ui.painter().rect_filled(Rect::from_min_max(pos2(left, area.bottom() - 2.5), pos2(right, area.bottom())), Rounding { nw: 1.5, ne: 1.5, sw: 0.0, se: 0.0 }, accent());
    }
}

/// A choice under what it is, for a row of them over a table.
pub(super) fn labelled(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        roomy(ui);
        ui.label(rt(label).size(12.5).color(muted()));
        add(ui);
    });
}

/// Figures in a line of joined boxes, the first of which is for choosing what they are about.
/// A figure that is good or bad has the foot of its box in that colour. The last text of a cell
/// is what the pointer brings up, if there is something to say.
pub(super) fn strip(ui: &mut egui::Ui, first: f32, choose: impl FnOnce(&mut egui::Ui), cells: &[(&str, String, Color32, &str)]) {
    const HIGH: f32 = 64.0;
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
    let card = pal().card;
    let picked = Rect::from_min_size(all.min, vec2(first, HIGH));
    ui.painter().rect(picked, Rounding { nw: 10.0, sw: 10.0, ne: 0.0, se: 0.0 }, card, Stroke::new(1.0_f32, line()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(picked.shrink2(vec2(10.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
    choose(&mut c);
    // The room is shared out evenly, but for a cell whose words need more than their share.
    // Where even that is too much, the figures are set smaller and stand closer together.
    let room = |figure: f32| {
        let wide = |text: String, font: FontId| ui.painter().layout_no_wrap(text, font, muted()).size().x;
        let wants: Vec<f32> = cells.iter().map(|(label, value, ..)| wide(ts(label), FontId::proportional(12.0)).max(wide(value.clone(), FontId::new(figure, display()))) + 28.0).collect();
        let spare = (all.width() - first - wants.iter().sum::<f32>()) / cells.len().max(1) as f32;
        (wants, spare)
    };
    let mut figure = 20.0;
    let (mut wants, mut spare) = room(figure);
    if spare < 0.0 {
        figure = 16.0;
        (wants, spare) = room(figure);
    }
    let edge = (12.0 + spare.min(0.0) / 2.0).max(4.0);
    let mut x = picked.right();
    for ((label, value, colour, about), want) in cells.iter().zip(wants) {
        let each = if spare > 40.0 { (all.width() - first) / cells.len() as f32 } else { want + spare };
        let r = Rect::from_min_size(pos2(x + 2.0, all.top()), vec2(each - 2.0, HIGH));
        x += each;
        ui.painter().rect_filled(r, Rounding::ZERO, card);
        ui.painter().hline(r.x_range(), r.bottom() - 0.75, Stroke::new(1.5_f32, if *colour == ink() { line() } else { lerp_color(line(), *colour, 0.7) }));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(edge, 0.0))).layout(Layout::top_down(Align::Min)));
        c.spacing_mut().item_spacing.y = 1.0;
        c.add_space(11.0 + (20.0 - figure) / 2.0);
        c.add(egui::Label::new(rt(*label).size(12.0).color(muted())).truncate());
        c.add(egui::Label::new(din(plain(value.as_str())).size(figure).color(*colour)).truncate());
        if !about.is_empty() {
            ui.interact(r, ui.id().with(("cell", *label)), Sense::hover()).on_hover_text(ts(about));
        }
    }
}

/// Which side of its column a table's text keeps to: words to the left, figures to the right.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side {
    Left,
    Right,
}

/// One column of a table: its heading, its place, its width and its side.
pub(super) struct Col {
    name: &'static str,
    width: f32,
    side: Side,
    /// Room left empty at its start, where words follow a column of figures.
    lead: f32,
}

/// Shares a table's room out between its columns. One given no share is left out of the table,
/// its cells too: a narrow window shows fewer figures whole rather than all of them cut short.
pub(super) fn cols(total: f32, of: &[(&'static str, f32, Side)]) -> Vec<Col> {
    let sum: f32 = of.iter().map(|c| c.1).sum();
    let mut before = Side::Left;
    of.iter()
        .map(|(name, weight, side)| {
            let lead = if *side == Side::Left && before == Side::Right { 14.0 } else { 0.0 };
            if *weight > 0.0 {
                before = *side;
            }
            Col { name, width: (total - 2.0 * PAD) * weight / sum.max(0.01), side: *side, lead }
        })
        .collect()
}

/// The room at each end of a table's row, and between two columns.
const PAD: f32 = 10.0;
const BETWEEN: f32 = 14.0;

/// A table's row being filled, a cell at a time.
pub(super) struct Row<'a> {
    pub ui: &'a mut egui::Ui,
    rect: Rect,
    cols: &'a [Col],
    at: usize,
    x: f32,
}

impl Row<'_> {
    pub fn cell(&mut self, add: impl FnOnce(&mut egui::Ui)) {
        let Some(col) = self.cols.get(self.at) else { return };
        self.at += 1;
        if col.width <= 0.0 {
            return;
        }
        let r = Rect::from_min_size(pos2(self.x + col.lead, self.rect.top()), vec2((col.width - BETWEEN - col.lead).max(0.0), self.rect.height()));
        let layout = if col.side == Side::Right { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout));
        child.set_clip_rect(r.expand2(vec2(2.0, 0.0)).intersect(self.ui.clip_rect()));
        add(&mut child);
        self.x += col.width;
    }

    /// A figure.
    pub fn text(&mut self, text: impl Into<String>, colour: Color32) {
        let text = text.into();
        self.cell(|ui| {
            ui.add(egui::Label::new(fig(plain(text)).size(15.0).color(colour)).truncate());
        });
    }

    /// A figure that matters more than the others.
    pub fn strong(&mut self, text: impl Into<String>, colour: Color32) {
        let text = text.into();
        self.cell(|ui| {
            ui.add(egui::Label::new(din(plain(text)).size(15.5).color(colour)).truncate());
        });
    }

    /// The figure a table is about, on a lit column of its own.
    pub fn lit(&mut self, text: String, size: f32) {
        if let Some(col) = self.cols.get(self.at) {
            let r = Rect::from_min_max(pos2(self.x - BETWEEN / 2.0, self.rect.top()), pos2(self.x + col.width - BETWEEN / 2.0, self.rect.bottom()));
            self.ui.painter().rect_filled(r, Rounding::ZERO, accent().gamma_multiply(0.09));
        }
        self.cell(|ui| {
            ui.add(egui::Label::new(din(plain(text)).size(size).color(ink())).truncate());
        });
    }

    /// A figure, or a dash where there is none.
    pub fn maybe(&mut self, value: Option<f64>, show: impl Fn(f64) -> String, colour: impl Fn(f64) -> Color32) {
        match value {
            Some(v) => self.text(show(v), colour(v)),
            None => self.text("\u{2013}", faint()),
        }
    }
}

/// A table's row: parted from the one above by a hairline, lit under the pointer, and it says
/// when it is clicked.
pub(super) fn row(ui: &mut egui::Ui, cols: &[Col], height: f32, fill: Option<Color32>, add: impl FnOnce(&mut Row)) -> egui::Response {
    let total: f32 = cols.iter().map(|c| c.width).sum::<f32>() + 2.0 * PAD;
    ui.spacing_mut().item_spacing.y = 0.0;
    let (rect, response) = ui.allocate_exact_size(vec2(total, height), Sense::click());
    ui.painter().hline(rect.shrink2(vec2(PAD, 0.0)).x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, line().gamma_multiply(0.6)));
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, Rounding::same(8.0), fill);
    }
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, Rounding::same(8.0), ink().gamma_multiply(0.05));
    }
    ring_focus(ui, &response, rect.shrink(1.5), 7.0);
    let mut filling = Row { ui, rect, cols, at: 0, x: rect.left() + PAD };
    add(&mut filling);
    response
}

/// A table's headings. Says which one was clicked; the one the table is sorted by is lit, with an
/// arrowhead up when the smallest comes first.
pub(super) fn header(ui: &mut egui::Ui, cols: &[Col], sorted: Option<(usize, bool)>, sortable: impl Fn(usize) -> bool) -> Option<usize> {
    let total: f32 = cols.iter().map(|c| c.width).sum::<f32>() + 2.0 * PAD;
    ui.spacing_mut().item_spacing.y = 0.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 28.0), Sense::hover());
    let mut clicked = None;
    let mut x = rect.left() + PAD;
    for (i, col) in cols.iter().enumerate() {
        if col.width <= 0.0 {
            continue;
        }
        let r = Rect::from_min_size(pos2(x + col.lead, rect.top()), vec2((col.width - BETWEEN - col.lead).max(0.0), rect.height()));
        let layout = if col.side == Side::Right { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout));
        child.set_clip_rect(r.expand2(vec2(2.0, 0.0)).intersect(ui.clip_rect()));
        let on = sorted.is_some_and(|s| s.0 == i);
        let text = rt(col.name).size(12.0).color(if on { ink() } else { muted() });
        let label = egui::Label::new(if on { bold(text) } else { text }).truncate();
        if sortable(i) {
            let put = child.add(label.sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            ring_focus(ui, &put, put.rect.expand2(vec2(3.0, 1.0)), 4.0);
            if let Some((_, up)) = sorted.filter(|_| on) {
                let at = if col.side == Side::Right { put.rect.left_center() - vec2(8.0, 0.0) } else { put.rect.right_center() + vec2(8.0, 0.0) };
                arrow(ui.painter(), at, up, muted());
            }
            if put.clicked() {
                clicked = Some(i);
            }
        } else {
            child.add(label);
        }
        if on {
            ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), rect.bottom() - 2.0), pos2(r.right(), rect.bottom())), Rounding::same(1.0), accent());
        }
        x += col.width;
    }
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, line()));
    clicked
}

/// Two lines in a table's cell, set in the middle of its height.
pub(super) fn two_lines(ui: &mut egui::Ui, top: RichText, bottom: RichText) {
    let room = ui.available_height();
    let of = |ui: &egui::Ui, text: RichText| egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Truncate), ui.available_width(), egui::TextStyle::Body);
    let (top, bottom) = (of(ui, top), of(ui, bottom));
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add_space(((room - top.size().y - bottom.size().y - 1.0) / 2.0).max(0.0));
        ui.add(egui::Label::new(top));
        ui.add(egui::Label::new(bottom));
    });
}

/// A rank's picture at a size, made once and kept: the built-in PNG brought down to the dots
/// it will fill, so it stays sharp when small and on a scaled-up screen.
pub(super) fn rank_texture(ctx: &egui::Context, name: &'static str, size: f32) -> Option<egui::TextureHandle> {
    art_texture(ctx, "rank", name, crate::ranks::art(name)?, size)
}

pub(super) const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// An operator's own icon in a square of its own; a bar of the operator's colour where there
/// is no icon for it yet.
pub(super) fn operator_icon(ui: &mut egui::Ui, slug: &str, size: f32, tint: Color32) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_operator(ui, r, slug, tint);
    response
}

pub(super) fn paint_operator(ui: &egui::Ui, r: Rect, slug: &str, tint: Color32) {
    match crate::operator_art::art(slug).and_then(|(name, png)| art_texture(ui.ctx(), "operator", name, png, r.width())) {
        Some(texture) => {
            ui.painter().image(texture.id(), r, WHOLE, Color32::WHITE);
        }
        None => {
            ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(3.0, r.height() * 0.75)), Rounding::same(1.5), tint);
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

/// Draws a rank's badge in a square. Nothing is drawn for a rank with no picture.
pub(super) fn paint_rank(ui: &egui::Ui, r: Rect, rank: &str, tint: Color32) {
    if !no_ranks() {
        paint_tier(ui, r, rank, tint);
    }
}

/// Whether anybody's rank is kept to oneself.
pub(super) fn no_ranks() -> bool {
    veil::hides(|h| h.ranks)
}

/// The badge of a rank that is nobody's in particular.
pub(super) fn paint_tier(ui: &egui::Ui, r: Rect, rank: &str, tint: Color32) {
    if let Some(texture) = crate::ranks::icon_for_slug(rank).and_then(|name| rank_texture(ui.ctx(), name, r.width())) {
        ui.painter().image(texture.id(), r, WHOLE, tint);
    }
}

/// A rank's badge: the game's own picture for it, with its name when pointed at. A rank with
/// no picture leaves its space empty rather than show a stand-in.
pub(super) fn rank_badge(ui: &mut egui::Ui, config: Option<&Value>, rank: &str, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if no_ranks() {
        return response;
    }
    paint_rank(ui, rect, rank, Color32::WHITE);
    if rank.is_empty() { response } else { response.on_hover_text(tracker::name(config, "ranks", rank)) }
}

/// A rank as a badge and its name, for a table: the badge carries the colour.
pub(super) fn rank_cell(ui: &mut egui::Ui, config: Option<&Value>, rank: &str, size: f32) {
    rank_badge(ui, config, rank, size);
    if !rank.is_empty() {
        ui.add(egui::Label::new(plain(rank_name(config, rank)).size(13.0).color(ink())).truncate());
    }
}

/// What a rank is called, unless ranks are kept to oneself.
pub(super) fn rank_name(config: Option<&Value>, rank: &str) -> String {
    if no_ranks() { theme::ts("Rank hidden") } else { tracker::name(config, "ranks", rank) }
}

/// Rank points, which say as much as the rank does.
pub(super) fn points_text(points: f64) -> String {
    if no_ranks() { "\u{2013}".to_string() } else { tf!("{} RP", num(points)) }
}

/// A rank and its points in one.
pub(super) fn rank_line(config: Option<&Value>, rank: &str, points: f64) -> String {
    if no_ranks() { rank_name(config, rank) } else { format!("{}   {}", rank_name(config, rank), points_text(points)) }
}

/// The colour of a rank's tier, or the accent when the lists aren't in. A rank that is kept to
/// oneself has none.
pub(super) fn rank_tint(config: Option<&Value>, rank: &str) -> Color32 {
    if no_ranks() {
        return line();
    }
    tier_tint(config, rank)
}

/// The same of a rank that is nobody's in particular.
pub(super) fn tier_tint(config: Option<&Value>, rank: &str) -> Color32 {
    tracker::rank_colour(config, rank).map_or_else(accent, rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_are_grouped_and_signed() {
        assert_eq!(num(1_030_795.0), "1,030,795");
        assert_eq!(num(-1234.4), "-1,234");
        assert_eq!(num(-0.2), "0");
        assert_eq!((signed(23.0), signed(0.0), signed(-21.0)), ("+23".into(), "0".into(), "-21".into()));
    }

    #[test]
    fn a_dark_red_is_lifted_until_it_can_be_read() {
        let copper = Color32::from_rgb(0xB3, 0x13, 0x23);
        assert!(contrast(copper, pal().card) < 4.5);
        assert!(contrast(legible(copper), pal().card) >= 4.5);
        // A colour that reads already is left as it is.
        assert_eq!(legible(Color32::from_rgb(0xFF, 0xE1, 0x4C)), Color32::from_rgb(0xFF, 0xE1, 0x4C));
    }
}
