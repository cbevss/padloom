//! One setting on its line: what it is called and does, its control, and the way back to what it
//! was. The page itself knows nothing of single settings; everything is read off the list in
//! `siege::table`.

use super::super::theme::*;
use super::super::tracker_look::*;
use super::super::App;
use super::Ui;
use crate::lang::meant;
use crate::siege::cfg::{Cfg, Rgb};
use crate::siege::table::{self, Kind, Setting};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke, pos2, vec2};

/// How wide the place before a control is where its setting is put back.
const BACK: f32 = 26.0;

/// The value of a setting, as it is written on the page.
pub(super) fn value(k: &Kind, c: &mut Cfg) -> String {
    match *k {
        Kind::Switch(of) => if *of(c) { meant("On", "On, a switch") } else { meant("Off", "Off, a switch") }.to_string(),
        Kind::Number(of, [_, _, step], unit) => written(*of(c), step, unit),
        Kind::Share(of, _) => format!("{:.0} %", *of(c) * 100.0),
        Kind::Pick(get, _, names) => ts(names.get(get(c)).copied().unwrap_or("")),
        Kind::Colour(of) => hex_of(*of(c)),
        Kind::Key(of) => of(c).as_ref().map_or_else(|| tr("None").to_string(), |k| k.label()),
    }
}

fn written(v: f32, step: f32, unit: &str) -> String {
    let number = if step < 1.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    if unit.is_empty() { number } else { format!("{number} {unit}") }
}

pub(super) fn hex_of([r, g, b]: Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// A colour as people write it: with or without the sign in front, six digits or three.
pub(super) fn colour_of(text: &str) -> Option<Rgb> {
    let t = text.trim().trim_start_matches('#');
    if !t.is_ascii() || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let at = |n: usize, long: usize| u8::from_str_radix(&t[n * long..(n + 1) * long], 16).ok();
    match t.len() {
        6 => Some([at(0, 2)?, at(1, 2)?, at(2, 2)?]),
        3 => Some([at(0, 1)? * 17, at(1, 1)? * 17, at(2, 1)? * 17]),
        _ => None,
    }
}

/// Whether a setting is as it was to begin with. Like `Setting::untouched`, without a copy of all
/// the settings for each.
pub(super) fn as_it_was(s: &Setting, c: &mut Cfg, first: &mut Cfg) -> bool {
    match s.kind {
        Kind::Switch(of) => of(c) == of(first),
        Kind::Number(of, ..) | Kind::Share(of, _) => (*of(c) - *of(first)).abs() < 1e-4,
        Kind::Pick(get, ..) => get(c) == get(first),
        Kind::Colour(of) => of(c) == of(first),
        Kind::Key(of) => of(c) == of(first),
    }
}

/// A ring around whatever has the keyboard, where a control doesn't show that itself.
pub(super) fn ring(ui: &egui::Ui, r: &egui::Response, round: f32) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.5), Rounding::same(round), Stroke::new(1.5_f32, pal().accent));
    }
}

/// A word that does something, reachable with the keyboard as well.
pub(super) fn link(ui: &mut egui::Ui, text: &str) -> bool {
    let r = quiet(ui, text);
    ring(ui, &r, 4.0);
    r.clicked()
}

/// The arrow back to what a setting was.
fn back(ui: &mut egui::Ui, tip: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(BACK - 4.0, 22.0), Sense::click());
    let colour = if r.hovered() || r.has_focus() { ink() } else { muted() };
    let (at, far) = (rect.center(), 5.2);
    // Most of a circle, and an arrowhead where it starts at the left.
    let points = (0..=18).map(|n| (-150.0 + 285.0 * n as f32 / 18.0_f32).to_radians()).map(|a| at + vec2(a.cos(), a.sin()) * far).collect::<Vec<_>>();
    let head = points[0];
    ui.painter().add(egui::Shape::line(points, Stroke::new(1.5_f32, colour)));
    ui.painter().add(egui::Shape::convex_polygon(vec![head + vec2(-2.6, -3.6), head + vec2(-1.9, 2.6), head + vec2(3.6, 0.6)], colour, Stroke::NONE));
    ring(ui, &r, 6.0);
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// How high a control is.
fn high(k: &Kind) -> f32 {
    if matches!(k, Kind::Switch(_)) { 20.0 } else { CTL_H }
}

/// How much room a control wants beside the words.
fn room(ui: &egui::Ui, k: &Kind) -> f32 {
    let wide = ui.available_width();
    match *k {
        Kind::Switch(_) => 44.0,
        Kind::Number(..) | Kind::Share(..) => 214.0_f32.min(wide * 0.5).max(150.0),
        Kind::Pick(_, _, names) => choice(ui, names).1.min((wide * 0.5).max(200.0)),
        Kind::Colour(_) => 136.0,
        Kind::Key(_) => 140.0,
    }
}

/// The words of a line, laid out for the room they have: the name, what it does, and why it does
/// nothing where that is so.
struct Words(Vec<(std::sync::Arc<egui::Galley>, Color32)>);

impl Words {
    fn of(ui: &egui::Ui, wide: f32, lines: &[(&str, f32, Color32)]) -> Self {
        let lay = |&(text, size, colour): &(&str, f32, Color32)| (ui.painter().layout(text.to_string(), FontId::proportional(size), colour, wide.max(40.0)), colour);
        Words(lines.iter().filter(|l| !l.0.is_empty()).map(lay).collect())
    }

    fn high(&self) -> f32 {
        self.0.iter().map(|g| g.0.size().y + 2.0).sum::<f32>() - 2.0
    }

    fn paint(&self, ui: &egui::Ui, at: egui::Pos2) {
        let mut y = at.y;
        for (g, colour) in &self.0 {
            ui.painter().galley(pos2(at.x, y), g.clone(), *colour);
            y += g.size().y + 2.0;
        }
    }
}

/// Lays a line out: the words at the left and what is put at the right, level with each other,
/// or under each other where there is no room beside them.
fn laid(ui: &mut egui::Ui, id: egui::Id, lines: &[(&str, f32, Color32)], [wide, high]: [f32; 2], add: impl FnOnce(&mut egui::Ui)) {
    const AIR: f32 = 8.0;
    let all = ui.available_width();
    let beside = all - wide - 14.0 >= 130.0;
    let words = Words::of(ui, if beside { all - wide - 14.0 } else { all }, lines);
    let tall = if beside { words.high().max(high) } else { words.high() + 6.0 + high } + 2.0 * AIR;
    let (r, _) = ui.allocate_exact_size(vec2(all, tall), Sense::hover());
    let from = if beside { r.center().y - words.high() / 2.0 } else { r.top() + AIR };
    words.paint(ui, pos2(r.left(), from));
    let end = if beside { Rect::from_min_max(pos2(r.right() - wide, r.top()), r.max) } else { Rect::from_min_max(pos2(r.left(), r.bottom() - AIR - high), pos2(r.right(), r.bottom() - AIR)) };
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(end).layout(Layout::right_to_left(Align::Center)).id_salt(id));
    add(&mut ui);
}

/// A line of settings: the words on the left, the control on the right, and before it the way
/// back, only where it leads somewhere.
pub(super) fn row(ui: &mut egui::Ui, s: &'static Setting, c: &mut Cfg, first: &mut Cfg, st: &mut Ui, reasons: bool) {
    let id = egui::Id::new(("siege-setting", s.part.place(), s.under, s.name));
    let idle = s.idle(c);
    let same = as_it_was(s, c, first);
    let (name, more) = if idle.is_some() { (muted(), faint()) } else { (ink(), muted()) };
    let lines = [(tr(s.name), 13.5, name), (tr(s.about), 12.0, more), (idle.filter(|_| reasons).map_or("", tr), 12.0, faint())];
    let wide = room(ui, &s.kind) + BACK;
    laid(ui, id, &lines, [wide, high(&s.kind)], |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_enabled_ui(idle.is_none(), |ui| control(ui, id, s, c, st));
        if !same && back(ui, &crate::tf!("Back to {}", value(&s.kind, first))) {
            s.reset(c, first);
        }
    });
    if let Kind::Key(of) = s.kind {
        clash(ui, s, of(c).is_some(), c, st);
    }
}

/// That a key is used twice, and the way out of it.
fn clash(ui: &mut egui::Ui, s: &Setting, set: bool, c: &mut Cfg, st: &mut Ui) {
    if !set {
        return;
    }
    let others: Vec<(&'static str, String)> = st.clashes.iter().filter_map(|(a, b, k)| if *a == s.name { Some((*b, k.clone())) } else if *b == s.name { Some((*a, k.clone())) } else { None }).collect();
    let any = !others.is_empty();
    for (other, key) in others {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(plain(crate::tf!("{} is also the key for {}.", key, tr(other))).size(12.0).color(gold())).wrap());
            if link(ui, "Use it only here") {
                only_here(c, other);
                st.clashes = table::clashes(c);
            }
        });
    }
    if any {
        ui.add_space(8.0);
    }
}

/// Takes the key away from whatever else has it.
pub(super) fn only_here(c: &mut Cfg, other: &str) {
    if let Some(Kind::Key(of)) = table::all().iter().find(|s| s.name == other && matches!(s.kind, Kind::Key(_))).map(|s| s.kind) {
        *of(c) = None;
    }
}

fn control(ui: &mut egui::Ui, id: egui::Id, s: &Setting, c: &mut Cfg, st: &mut Ui) {
    ui.spacing_mut().interact_size.y = CTL_H - 4.0;
    match s.kind {
        Kind::Switch(of) => {
            let r = toggle(ui, of(c));
            ring(ui, &r, 12.0);
        }
        Kind::Number(of, [from, to, step], unit) => slide(ui, of(c), [from, to, step], unit),
        Kind::Share(of, [from, to]) => {
            let mut v = (*of(c) * 100.0).round();
            let was = v;
            slide(ui, &mut v, [(from * 100.0).round(), (to * 100.0).round(), 1.0], "%");
            if v != was {
                *of(c) = (v / 100.0).clamp(from, to);
            }
        }
        Kind::Pick(get, set, names) => {
            let mut at = get(c);
            pick(ui, id, &mut at, names);
            if at != get(c) {
                set(c, at);
            }
        }
        Kind::Colour(of) => colour(ui, id, of(c)),
        Kind::Key(of) => {
            App::hotkey_chip(ui, id, of(c));
            // While a key is chosen no key may do what it is for.
            st.picking |= ui.data(|d| d.get_temp::<(crate::scripts::Picker, std::time::Instant)>(id)).is_some();
        }
    }
}

/// A slider with its number beside it, which can be written into as well.
fn slide(ui: &mut egui::Ui, v: &mut f32, [from, to, step]: [f32; 3], unit: &str) {
    let suffix = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    let places = if step < 1.0 { 1 } else { 0 };
    ui.spacing_mut().interact_size.x = 74.0;
    ui.add(egui::DragValue::new(v).range(from..=to).speed(step).max_decimals(places).suffix(suffix));
    ui.spacing_mut().slider_width = (ui.available_width() - 12.0).clamp(70.0, 132.0);
    let r = ui.add(egui::Slider::new(v, from..=to).step_by(step as f64).show_value(false));
    ring(ui, &r, 6.0);
}

/// Whether a choice stands side by side, since there is little of it, or in a list; and how wide
/// that is with all its words in full.
fn choice(ui: &egui::Ui, names: &[&'static str]) -> (bool, f32) {
    let wide = |t: &str| ui.painter().layout_no_wrap(t.to_string(), FontId::proportional(13.0), Color32::WHITE).size().x;
    let words: Vec<f32> = names.iter().map(|n| wide(tr(n))).collect();
    let all: f32 = words.iter().map(|w| w + 26.0).sum();
    if names.len() <= 3 && all <= 220.0 { (true, all + 6.0) } else { (false, words.iter().copied().fold(66.0, f32::max) + 50.0) }
}

/// One of a few side by side, one of many in a list.
fn pick(ui: &mut egui::Ui, id: egui::Id, at: &mut usize, names: &[&'static str]) {
    let (few, most) = choice(ui, names);
    let limit = (ui.available_width() - BACK).max(110.0);
    if few && most <= limit + 1.0 {
        // Everything at the end of a line is put down from the right, so the last one goes first.
        let options: Vec<(usize, &str)> = names.iter().copied().enumerate().rev().collect();
        segmented(ui, at, &options);
        return;
    }
    let shown = ts(names.get(*at).copied().unwrap_or(""));
    let r = egui::ComboBox::from_id_salt(id).width(most.min(limit)).height(320.0).truncate().selected_text(shown.clone()).show_ui(ui, |ui| {
        ui.set_min_width(most);
        for (n, name) in names.iter().enumerate() {
            ui.selectable_value(at, n, ts(*name));
        }
    });
    // What doesn't fit is told in full.
    if most > limit {
        r.response.on_hover_text(shown);
    }
}

fn colour(ui: &mut egui::Ui, id: egui::Id, v: &mut Rgb) {
    let id = id.with("hex");
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| hex_of(*v));
    let bad = colour_of(&text).is_none();
    let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(64.0).char_limit(9).margin(egui::Margin::symmetric(8.0, 5.0)).font(FontId::monospace(12.0)).text_color(if bad { loss() } else { ink() }));
    if r.changed()
        && let Some(c) = colour_of(&text)
    {
        *v = c;
    }
    let writing = r.has_focus();
    ui.data_mut(|d| if writing { d.insert_temp(id, text) } else { d.remove::<String>(id) });
    ui.spacing_mut().interact_size = vec2(30.0, 26.0);
    let r = ui.color_edit_button_srgb(v);
    ring(ui, &r, 8.0);
    r.on_hover_text(tx("Choose a colour"));
}

/// The heading a few settings stand under.
pub(super) fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(bold(plain(tr(text))).size(13.5).color(ink()));
    ui.add_space(5.0);
}

/// A heading with something at the right end of its line.
pub(super) fn headed(ui: &mut egui::Ui, text: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), CTL_H), Layout::left_to_right(Align::Center), |ui| {
        ui.label(bold(plain(tr(text))).size(13.5).color(ink()));
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
    ui.add_space(6.0);
}

/// The box the lines stand in.
pub(super) fn sheet<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let out = card().inner_margin(egui::Margin { left: 16.0, right: 16.0, top: 3.0, bottom: 3.0 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    });
    ui.add_space(GAP + 2.0);
    out.inner
}

/// The hairline between two lines.
pub(super) fn hair(ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, line().gamma_multiply(0.7)));
}

/// A line of the page's own, with something at its right that is so wide: like a setting's, for
/// what isn't one.
pub(super) fn plain_row(ui: &mut egui::Ui, name: &str, about: &str, wide: f32, add: impl FnOnce(&mut egui::Ui)) {
    said_row(ui, tr(name), about, wide, add);
}

/// The same with a name that somebody gave, which is shown as it is.
pub(super) fn said_row(ui: &mut egui::Ui, name: &str, about: &str, wide: f32, add: impl FnOnce(&mut egui::Ui)) {
    let lines = [(name, 13.5, ink()), (tr(about), 12.0, muted())];
    laid(ui, ui.id().with(name), &lines, [wide, if wide > 0.0 { CTL_H } else { 0.0 }], add);
}

/// The settings that stand under one heading: the everyday ones, and the others when they are
/// asked for.
pub(super) fn group(ui: &mut egui::Ui, list: &[&'static Setting], c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
    let Some(s) = list.first() else { return };
    let key = (s.part, s.under);
    let (more, everyday): (Vec<&Setting>, Vec<&Setting>) = list.iter().copied().partition(|s| s.more);
    let open = st.every || st.seeking() || st.more.contains(&key) || everyday.is_empty();
    if !s.under.is_empty() {
        heading(ui, s.under);
    }
    if list.iter().any(|s| matches!(s.kind, Kind::Key(_))) {
        st.clashes = table::clashes(c);
    }
    // One reason that goes for all of them is said once.
    let reasons: Vec<Option<&'static str>> = list.iter().map(|s| s.idle(c)).collect();
    let same = (list.len() > 2).then(|| reasons.iter().find_map(|r| *r)).flatten().filter(|why| reasons.iter().filter(|r| **r == Some(why)).count() + 1 >= list.len());
    if let Some(why) = same {
        ui.add(egui::Label::new(plain(tr(why)).size(12.0).color(muted())).wrap());
        ui.add_space(5.0);
    }
    let shown: Vec<&'static Setting> = list.iter().copied().filter(|s| open || !s.more).collect();
    sheet(ui, |ui| {
        for (n, s) in shown.iter().enumerate() {
            if n > 0 {
                hair(ui);
            }
            let told = s.idle(c).is_some_and(|why| Some(why) != same);
            row(ui, s, c, first, st, told);
        }
        if !more.is_empty() && !st.every && !st.seeking() && !everyday.is_empty() {
            hair(ui);
            ui.add_space(8.0);
            let changed = more.iter().filter(|s| !as_it_was(s, c, first)).count();
            let says = if open { tr("Show less").to_string() } else if changed > 0 { crate::tf!("Show {} more, {} changed", more.len(), changed) } else { crate::tf!("Show {} more", more.len()) };
            if link(ui, &says) {
                if open { st.more.retain(|m| *m != key) } else { st.more.push(key) }
            }
            ui.add_space(8.0);
        }
    });
}

/// A small round mark beside a name.
pub(super) fn dot(p: &egui::Painter, at: egui::Pos2, colour: Color32) {
    p.circle_filled(at, 2.5, colour);
}

/// Words painted where they are told to be, cut off with dots where they don't fit.
pub(super) fn cut(ui: &egui::Ui, at: egui::Pos2, align: Align2, text: String, font: FontId, colour: Color32, wide: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide.max(8.0));
    let g = ui.fonts(|f| f.layout_job(job));
    let r = align.anchor_size(at, g.size());
    ui.painter().galley(pos2(r.left(), r.top()), g, colour);
}
