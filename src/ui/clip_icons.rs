//! The small pictures on the Clips page's buttons, drawn by hand in a 16 by 16 box so they take
//! any colour and stay sharp at any size.

use super::theme::*;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Response, Rounding, Sense, Shape, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Icon {
    Back,
    Play,
    Pause,
    StepBack,
    StepOn,
    ToStart,
    ToEnd,
    Undo,
    Redo,
    Split,
    Bin,
    PutBack,
    Speed,
    Sound,
    Quiet,
    Camera,
    Gear,
    Folder,
    Star,
    StarFull,
    Search,
    Dots,
    Plus,
    Minus,
    Cross,
    Copy,
    Send,
    Frame,
    Look,
    Words,
    Music,
    Record,
    Stop,
    Clip,
    Pen,
    Goal,
    Centre,
    Pad,
    Keys,
    Captions,
    From,
    Until,
}

impl Icon {
    pub(super) fn paint(self, p: &egui::Painter, centre: Pos2, size: f32, col: Color32) {
        let k = size / 16.0;
        let at = |x: f32, y: f32| centre + vec2((x - 8.0) * k, (y - 8.0) * k);
        let st = Stroke::new(1.6 * k.max(0.7), col);
        let line = |pts: &[(f32, f32)]| {
            p.add(Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), st));
        };
        let solid = |pts: &[(f32, f32)]| {
            p.add(Shape::convex_polygon(pts.iter().map(|(x, y)| at(*x, *y)).collect(), col, Stroke::NONE));
        };
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), vec2(w, h) * k);
        let fill = |x: f32, y: f32, w: f32, h: f32, r: f32| {
            p.rect_filled(rect(x, y, w, h), Rounding::same(r * k), col);
        };
        let edge = |x: f32, y: f32, w: f32, h: f32, r: f32| {
            p.rect_stroke(rect(x, y, w, h), Rounding::same(r * k), st);
        };
        // Part of a circle, in degrees from the right, going down.
        let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
            let n = 18;
            let pts = (0..=n).map(|i| (from + (to - from) * i as f32 / n as f32).to_radians()).map(|a| at(x + r * a.cos(), y + r * a.sin())).collect();
            p.add(Shape::line(pts, st));
        };
        let star = |r: f32| -> Vec<Pos2> {
            (0..10).map(|i| (i as f32 * 36.0 - 90.0).to_radians() ).zip([r, r * 0.45].into_iter().cycle()).map(|(a, r)| at(8.0 + r * a.cos(), 8.5 + r * a.sin())).collect()
        };
        match self {
            Icon::Back => line(&[(10.0, 3.0), (5.0, 8.0), (10.0, 13.0)]),
            Icon::Play => solid(&[(4.5, 2.5), (13.5, 8.0), (4.5, 13.5)]),
            Icon::Pause => {
                fill(3.8, 2.8, 3.0, 10.4, 0.8);
                fill(9.2, 2.8, 3.0, 10.4, 0.8);
            }
            Icon::StepBack => {
                solid(&[(10.5, 3.5), (10.5, 12.5), (3.5, 8.0)]);
                fill(11.8, 3.5, 1.7, 9.0, 0.5);
            }
            Icon::StepOn => {
                solid(&[(5.5, 3.5), (12.5, 8.0), (5.5, 12.5)]);
                fill(2.5, 3.5, 1.7, 9.0, 0.5);
            }
            Icon::ToStart => {
                fill(2.5, 3.0, 1.7, 10.0, 0.5);
                solid(&[(9.0, 3.5), (9.0, 12.5), (4.5, 8.0)]);
                solid(&[(13.5, 3.5), (13.5, 12.5), (9.0, 8.0)]);
            }
            Icon::ToEnd => {
                fill(11.8, 3.0, 1.7, 10.0, 0.5);
                solid(&[(7.0, 3.5), (11.5, 8.0), (7.0, 12.5)]);
                solid(&[(2.5, 3.5), (7.0, 8.0), (2.5, 12.5)]);
            }
            Icon::Undo => {
                arc(8.0, 9.0, 4.6, -150.0, 90.0);
                solid(&[(1.6, 6.9), (6.4, 7.7), (3.4, 2.9)]);
            }
            Icon::Redo => {
                arc(8.0, 9.0, 4.6, 90.0, 330.0);
                solid(&[(14.4, 6.9), (12.6, 2.9), (9.6, 7.7)]);
            }
            Icon::Split => {
                p.circle_stroke(at(4.0, 12.0), 2.0 * k, st);
                p.circle_stroke(at(12.0, 12.0), 2.0 * k, st);
                line(&[(5.2, 10.4), (11.4, 2.0)]);
                line(&[(10.8, 10.4), (4.6, 2.0)]);
            }
            Icon::Bin => {
                line(&[(2.5, 4.2), (13.5, 4.2)]);
                line(&[(6.0, 4.0), (6.4, 2.2), (9.6, 2.2), (10.0, 4.0)]);
                line(&[(3.8, 4.4), (4.6, 13.6), (11.4, 13.6), (12.2, 4.4)]);
                line(&[(6.7, 7.0), (6.9, 11.0)]);
                line(&[(9.3, 7.0), (9.1, 11.0)]);
            }
            Icon::PutBack => {
                line(&[(8.0, 13.5), (8.0, 4.0)]);
                line(&[(4.0, 7.5), (8.0, 3.2), (12.0, 7.5)]);
            }
            Icon::Speed => {
                arc(8.0, 9.5, 5.6, -205.0, 25.0);
                line(&[(8.0, 9.5), (11.0, 5.8)]);
                p.circle_filled(at(8.0, 9.5), 1.5 * k, col);
            }
            Icon::Sound | Icon::Quiet => {
                fill(1.8, 6.0, 3.2, 4.0, 0.5);
                solid(&[(4.2, 6.2), (8.2, 2.8), (8.2, 13.2), (4.2, 9.8)]);
                if self == Icon::Sound {
                    arc(8.2, 8.0, 3.0, -50.0, 50.0);
                    arc(8.2, 8.0, 5.8, -48.0, 48.0);
                } else {
                    line(&[(10.6, 6.0), (14.4, 10.0)]);
                    line(&[(14.4, 6.0), (10.6, 10.0)]);
                }
            }
            Icon::Camera => {
                edge(1.8, 4.6, 12.4, 8.6, 1.8);
                fill(5.6, 2.6, 4.8, 2.6, 0.8);
                p.circle_stroke(at(8.0, 8.9), 2.3 * k, st);
            }
            Icon::Gear => {
                p.circle_stroke(at(8.0, 8.0), 4.2 * k, st);
                p.circle_filled(at(8.0, 8.0), 1.4 * k, col);
                for i in 0..8 {
                    let a = (i as f32 * 45.0).to_radians();
                    p.line_segment([at(8.0 + 4.6 * a.cos(), 8.0 + 4.6 * a.sin()), at(8.0 + 6.8 * a.cos(), 8.0 + 6.8 * a.sin())], Stroke::new(2.2 * k, col));
                }
            }
            Icon::Folder => line(&[(1.8, 12.8), (1.8, 3.4), (6.2, 3.4), (7.8, 5.4), (14.2, 5.4), (14.2, 12.8), (1.8, 12.8)]),
            Icon::Star => {
                p.add(Shape::closed_line(star(6.8), Stroke::new(1.4 * k, col)));
            }
            Icon::StarFull => {
                // A star isn't convex: five kites from its middle.
                let s = star(7.2);
                for i in 0..5 {
                    p.add(Shape::convex_polygon(vec![s[i * 2], s[i * 2 + 1], at(8.0, 8.5), s[(i * 2 + 9) % 10]], col, Stroke::new(0.4 * k, col)));
                }
            }
            Icon::Search => {
                p.circle_stroke(at(7.0, 7.0), 4.3 * k, st);
                line(&[(10.2, 10.2), (13.8, 13.8)]);
            }
            Icon::Dots => {
                for x in [3.4, 8.0, 12.6] {
                    p.circle_filled(at(x, 8.0), 1.45 * k, col);
                }
            }
            Icon::Plus => {
                line(&[(8.0, 3.0), (8.0, 13.0)]);
                line(&[(3.0, 8.0), (13.0, 8.0)]);
            }
            Icon::Minus => line(&[(3.0, 8.0), (13.0, 8.0)]),
            Icon::Cross => {
                line(&[(3.8, 3.8), (12.2, 12.2)]);
                line(&[(12.2, 3.8), (3.8, 12.2)]);
            }
            Icon::Copy => {
                edge(5.4, 5.4, 8.4, 8.4, 1.6);
                line(&[(3.6, 10.6), (2.2, 10.6), (2.2, 2.2), (10.6, 2.2), (10.6, 3.6)]);
            }
            Icon::Send => {
                line(&[(8.0, 10.2), (8.0, 2.6)]);
                line(&[(4.6, 5.8), (8.0, 2.4), (11.4, 5.8)]);
                line(&[(2.4, 9.4), (2.4, 13.6), (13.6, 13.6), (13.6, 9.4)]);
            }
            Icon::Frame => {
                line(&[(4.2, 1.6), (4.2, 11.8), (14.4, 11.8)]);
                line(&[(1.6, 4.2), (11.8, 4.2), (11.8, 14.4)]);
            }
            Icon::Look => {
                for (y, x) in [(3.8, 10.4), (8.0, 5.2), (12.2, 9.2)] {
                    line(&[(2.0, y), (14.0, y)]);
                    p.circle_filled(at(x, y), 2.1 * k, col);
                }
            }
            Icon::Words => {
                line(&[(2.8, 5.0), (2.8, 3.0), (13.2, 3.0), (13.2, 5.0)]);
                line(&[(8.0, 3.0), (8.0, 13.2)]);
                line(&[(5.8, 13.2), (10.2, 13.2)]);
            }
            Icon::Music => {
                p.circle_filled(at(4.6, 12.0), 2.2 * k, col);
                p.circle_filled(at(11.6, 10.6), 2.2 * k, col);
                line(&[(6.2, 12.0), (6.2, 3.8), (13.2, 2.4), (13.2, 10.6)]);
            }
            Icon::Record => {
                p.circle_filled(at(8.0, 8.0), 4.6 * k, col);
            }
            Icon::Stop => fill(3.8, 3.8, 8.4, 8.4, 1.4),
            Icon::Clip => {
                edge(1.6, 3.0, 12.8, 10.0, 2.0);
                solid(&[(6.4, 5.4), (10.8, 8.0), (6.4, 10.6)]);
            }
            Icon::Pen => {
                line(&[(3.0, 13.0), (3.6, 10.2), (11.0, 2.8), (13.2, 5.0), (5.8, 12.4), (3.0, 13.0)]);
            }
            Icon::Goal => {
                fill(3.0, 2.0, 1.7, 12.4, 0.6);
                solid(&[(4.6, 2.4), (13.6, 5.4), (4.6, 8.8)]);
            }
            Icon::From => {
                line(&[(6.4, 2.6), (3.2, 2.6), (3.2, 13.4), (6.4, 13.4)]);
                line(&[(13.4, 8.0), (7.0, 8.0)]);
                line(&[(9.6, 5.2), (6.8, 8.0), (9.6, 10.8)]);
            }
            Icon::Until => {
                line(&[(9.6, 2.6), (12.8, 2.6), (12.8, 13.4), (9.6, 13.4)]);
                line(&[(2.6, 8.0), (9.0, 8.0)]);
                line(&[(6.4, 5.2), (9.2, 8.0), (6.4, 10.8)]);
            }
            Icon::Pad => {
                line(&[(4.6, 3.8), (11.4, 3.8), (13.4, 5.4), (14.6, 10.8), (13.2, 12.6), (11.6, 12.0), (10.0, 9.8), (6.0, 9.8), (4.4, 12.0), (2.8, 12.6), (1.4, 10.8), (2.6, 5.4), (4.6, 3.8)]);
                p.circle_filled(at(5.3, 6.8), 1.2 * k, col);
                p.circle_filled(at(10.7, 6.8), 1.2 * k, col);
            }
            Icon::Captions => {
                edge(1.4, 3.0, 13.2, 10.0, 2.0);
                line(&[(4.2, 7.4), (6.6, 7.4)]);
                line(&[(9.0, 7.4), (11.8, 7.4)]);
                line(&[(4.2, 10.2), (9.0, 10.2)]);
            }
            Icon::Keys => {
                edge(1.4, 4.0, 13.2, 8.4, 1.8);
                for x in [4.4, 8.0, 11.6] {
                    p.circle_filled(at(x, 6.9), 0.95 * k, col);
                }
                line(&[(5.2, 9.7), (10.8, 9.7)]);
            }
            Icon::Centre => {
                p.circle_stroke(at(8.0, 8.0), 3.4 * k, st);
                for (a, b) in [((8.0, 1.6), (8.0, 4.6)), ((8.0, 11.4), (8.0, 14.4)), ((1.6, 8.0), (4.6, 8.0)), ((11.4, 8.0), (14.4, 8.0))] {
                    line(&[a, b]);
                }
            }
        }
    }
}

/// How a button with a picture on it is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Coat {
    /// Nothing behind it until the pointer is over it.
    Bare,
    /// In a box like the app's other quiet buttons.
    Edged,
    /// Filled with the accent colour: the one thing to press.
    Main,
}

/// A button that is a picture, with words beside it where `label` has any. `tip` says what it
/// does, and is what a screen reader reads.
pub(super) fn button(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str, coat: Coat, enabled: bool) -> Response {
    let p = pal();
    let font = egui::FontId::new(13.5, if coat == Coat::Main { semibold() } else { egui::FontFamily::Proportional });
    let words = (!label.is_empty()).then(|| ui.painter().layout_no_wrap(ts(label), font, Color32::PLACEHOLDER));
    let wide = words.as_ref().map_or(CTL_H, |w| w.size().x + 40.0);
    let (r, resp) = ui.allocate_exact_size(vec2(wide, CTL_H), if enabled { Sense::click() } else { Sense::hover() });
    let warm = ui.ctx().animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.1);
    let (back, line, ink) = match coat {
        Coat::Main => (lerp_color(p.accent, p.text, warm * 0.12), Color32::TRANSPARENT, p.on_accent),
        Coat::Edged => (p.hover.gamma_multiply(warm), lerp_color(p.border, p.hover_stroke, warm), lerp_color(p.muted, p.text, warm)),
        Coat::Bare => (p.hover.gamma_multiply(warm), Color32::TRANSPARENT, lerp_color(p.muted, p.text, warm)),
    };
    let fade = |c: Color32| if enabled { c } else { c.gamma_multiply(0.4) };
    ui.painter().rect(r, Rounding::same(8.0), fade(back), Stroke::new(1.0_f32, fade(line)));
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(1.0), Rounding::same(9.0), Stroke::new(1.5_f32, p.accent));
    }
    let x = if words.is_some() { r.left() + 17.0 } else { r.center().x };
    icon.paint(ui.painter(), pos2(x, r.center().y), 15.0, fade(ink));
    if let Some(w) = words {
        ui.painter().galley(pos2(r.left() + 29.0, r.center().y - w.size().y / 2.0), w, fade(ink));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, ts(if label.is_empty() { tip } else { label })));
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    if tip.is_empty() { resp } else { resp.on_hover_text(tx(tip)) }
}

/// A line to slide along: `value` within `range`, `rest` marked as where it is left alone.
/// A double click puts it back there.
pub(super) fn slide(ui: &mut egui::Ui, width: f32, value: &mut f32, range: std::ops::RangeInclusive<f32>, rest: f32) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click_and_drag());
    let p = pal();
    let (a, b) = (*range.start(), *range.end());
    let (left, span) = (r.left() + 7.0, r.width() - 14.0);
    let x_of = |v: f32| left + span * ((v - a) / (b - a)).clamp(0.0, 1.0);
    if let Some(at) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        let mut v = a + (b - a) * ((at.x - left) / span).clamp(0.0, 1.0);
        // Close to where it rests, it falls into place.
        if (x_of(v) - x_of(rest)).abs() < 4.0 {
            v = rest;
        }
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
    }
    if resp.double_clicked() && *value != rest {
        *value = rest;
        resp.mark_changed();
    }
    if resp.has_focus() {
        let step = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32) * (b - a) / 20.0;
        if step != 0.0 {
            *value = (*value + step).clamp(a, b);
            resp.mark_changed();
        }
    }
    let mid = r.center().y;
    let bar = |x0: f32, x1: f32| Rect::from_min_max(pos2(x0.min(x1), mid - 2.0), pos2(x0.max(x1), mid + 2.0));
    let paint = ui.painter();
    paint.rect_filled(bar(left, left + span), Rounding::same(2.0), p.toggle_off);
    paint.rect_filled(bar(x_of(rest.clamp(a, b)), x_of(*value)), Rounding::same(2.0), p.accent);
    if rest > a && rest < b {
        paint.rect_filled(Rect::from_center_size(pos2(x_of(rest), mid), vec2(2.0, 9.0)), Rounding::same(1.0), p.faint);
    }
    let warm = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.dragged(), 0.1);
    paint.circle_filled(pos2(x_of(*value), mid), 5.5 + 1.5 * warm, if p.light { p.accent } else { Color32::WHITE });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A name, a line to slide and what it is set to, for the panels beside a clip.
pub(super) fn slide_row(ui: &mut egui::Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, rest: f32, shown: String) -> bool {
    ui.horizontal(|ui| {
        ui.label(rt(name).size(12.5).color(pal().muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(shown).size(12.5).color(pal().text).family(figures())));
    });
    let wide = ui.available_width();
    let r = slide(ui, wide, value, range, rest);
    r.widget_info(|| egui::WidgetInfo::slider(true, *value as f64, ts(name)));
    let changed = r.changed();
    ui.add_space(4.0);
    changed
}

/// Choices side by side, each a picture over a word, as wide as the room there is.
pub(super) fn picks<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, high: f32, options: &[(T, &str)], draw: impl Fn(&egui::Painter, Pos2, T, Color32)) -> bool {
    let mut changed = false;
    let gap = 6.0;
    let wide = (ui.available_width() - gap * (options.len() as f32 - 1.0)) / options.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (v, name) in options {
            let on = value == v;
            let (r, resp) = ui.allocate_exact_size(vec2(wide, high), Sense::click());
            let p = pal();
            let warm = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
            let ink = if on { p.text } else { lerp_color(p.muted, p.text, warm) };
            ui.painter().rect(r, Rounding::same(8.0), if on { p.accent_dim } else { lerp_color(p.inset, p.hover, warm) }, Stroke::new(1.0_f32, if on { p.accent } else { p.border }));
            let words = fitted(ui, name, ink, wide - 6.0);
            draw(ui.painter(), pos2(r.center().x, r.top() + (high - words.size().y) / 2.0 - 1.0), *v, ink);
            ui.painter().galley(pos2(r.center().x - words.size().x / 2.0, r.bottom() - words.size().y - 7.0), words, ink);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, ts(name)));
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

/// A small name on as few lines as it has words, made smaller where a word is too wide.
fn fitted(ui: &egui::Ui, name: &str, ink: Color32, wide: f32) -> std::sync::Arc<egui::Galley> {
    let name = ts(name);
    let widest = |size: f32| name.split_whitespace().map(|w| ui.painter().layout_no_wrap(w.to_string(), egui::FontId::proportional(size), ink).size().x).fold(0.0, f32::max);
    let size = [11.5, 10.5, 9.5].into_iter().find(|s| widest(*s) <= wide).unwrap_or(8.5);
    ui.painter().layout(name, egui::FontId::proportional(size), ink, wide)
}

/// A picture cut to fill a box rather than squeezed into it.
pub(super) fn cover(size: Vec2, into: Vec2) -> Rect {
    let (have, want) = (size.x / size.y.max(1.0), into.x / into.y.max(1.0));
    let (w, h) = if have > want { (want / have, 1.0) } else { (1.0, have / want) };
    Rect::from_center_size(pos2(0.5, 0.5), vec2(w, h))
}
