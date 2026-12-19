//! Keyboard and mouse picture, drawn flat and clean like the controller pictures: grey keycaps
//! that fill with the glow colour while held, and a mouse beside them that lights the same way
//! (its wheel lights the top half when scrolled up and the bottom half when scrolled down).
//! The overlay shows it; the Keyboard & mouse page shows it too and lets you click a key to pick it.

use crate::kbm::{WHEEL_DOWN, WHEEL_UP};
use crate::model::KbmSize;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Rounding, Stroke, pos2, vec2};

/// One key in a row: label, virtual-key code, width in key units. Code 0 is a gap.
type K = (&'static str, u16, f32);

/// A key placed on the board, in key units from the top left.
pub struct Key {
    pub label: &'static str,
    pub vk: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

const F_ROW: &[K] = &[
    ("Esc", 0x1B, 1.0), ("", 0, 1.0), ("F1", 0x70, 1.0), ("F2", 0x71, 1.0), ("F3", 0x72, 1.0), ("F4", 0x73, 1.0), ("", 0, 0.5),
    ("F5", 0x74, 1.0), ("F6", 0x75, 1.0), ("F7", 0x76, 1.0), ("F8", 0x77, 1.0), ("", 0, 0.5), ("F9", 0x78, 1.0), ("F10", 0x79, 1.0), ("F11", 0x7A, 1.0), ("F12", 0x7B, 1.0),
];
/// The main block, every key on it, with left and right Shift, Ctrl, Alt and Win told apart.
const MAIN: &[&[K]] = &[
    &[("`", 0xC0, 1.0), ("1", 0x31, 1.0), ("2", 0x32, 1.0), ("3", 0x33, 1.0), ("4", 0x34, 1.0), ("5", 0x35, 1.0), ("6", 0x36, 1.0), ("7", 0x37, 1.0), ("8", 0x38, 1.0), ("9", 0x39, 1.0), ("0", 0x30, 1.0), ("-", 0xBD, 1.0), ("=", 0xBB, 1.0), ("Back", 0x08, 2.0)],
    &[("Tab", 0x09, 1.5), ("Q", 0x51, 1.0), ("W", 0x57, 1.0), ("E", 0x45, 1.0), ("R", 0x52, 1.0), ("T", 0x54, 1.0), ("Y", 0x59, 1.0), ("U", 0x55, 1.0), ("I", 0x49, 1.0), ("O", 0x4F, 1.0), ("P", 0x50, 1.0), ("[", 0xDB, 1.0), ("]", 0xDD, 1.0), ("\\", 0xDC, 1.5)],
    &[("Caps", 0x14, 1.75), ("A", 0x41, 1.0), ("S", 0x53, 1.0), ("D", 0x44, 1.0), ("F", 0x46, 1.0), ("G", 0x47, 1.0), ("H", 0x48, 1.0), ("J", 0x4A, 1.0), ("K", 0x4B, 1.0), ("L", 0x4C, 1.0), (";", 0xBA, 1.0), ("'", 0xDE, 1.0), ("Enter", 0x0D, 2.25)],
    &[("Shift", 0xA0, 2.25), ("Z", 0x5A, 1.0), ("X", 0x58, 1.0), ("C", 0x43, 1.0), ("V", 0x56, 1.0), ("B", 0x42, 1.0), ("N", 0x4E, 1.0), ("M", 0x4D, 1.0), (",", 0xBC, 1.0), (".", 0xBE, 1.0), ("/", 0xBF, 1.0), ("Shift", 0xA1, 2.75)],
    &[("Ctrl", 0xA2, 1.25), ("Win", 0x5B, 1.25), ("Alt", 0xA4, 1.25), ("Space", 0x20, 6.25), ("Alt", 0xA5, 1.25), ("Win", 0x5C, 1.25), ("Menu", 0x5D, 1.25), ("Ctrl", 0xA3, 1.25)],
];
/// Width of the main block.
const MAIN_W: f32 = 15.0;
/// Gap between the F row and the rows under it.
const F_GAP: f32 = 0.25;

/// The left side of the keyboard, where games keep their keys.
const GAMING: &[&[K]] = &[
    &[("Esc", 0x1B, 1.0), ("1", 0x31, 1.0), ("2", 0x32, 1.0), ("3", 0x33, 1.0), ("4", 0x34, 1.0), ("5", 0x35, 1.0), ("6", 0x36, 1.0)],
    &[("Tab", 0x09, 1.5), ("Q", 0x51, 1.0), ("W", 0x57, 1.0), ("E", 0x45, 1.0), ("R", 0x52, 1.0), ("T", 0x54, 1.0)],
    &[("Caps", 0x14, 1.75), ("A", 0x41, 1.0), ("S", 0x53, 1.0), ("D", 0x44, 1.0), ("F", 0x46, 1.0), ("G", 0x47, 1.0)],
    &[("Shift", 0xA0, 2.25), ("Z", 0x5A, 1.0), ("X", 0x58, 1.0), ("C", 0x43, 1.0), ("V", 0x56, 1.0), ("B", 0x42, 1.0)],
    &[("Ctrl", 0xA2, 1.25), ("Win", 0x5B, 1.25), ("Alt", 0xA4, 1.25), ("Space", 0x20, 3.5)],
];

/// Movement only.
const SMALL: &[&[K]] = &[
    &[("", 0, 1.0), ("Q", 0x51, 1.0), ("W", 0x57, 1.0), ("E", 0x45, 1.0)],
    &[("Shift", 0xA0, 1.0), ("A", 0x41, 1.0), ("S", 0x53, 1.0), ("D", 0x44, 1.0)],
    &[("Ctrl", 0xA2, 1.0), ("Space", 0x20, 3.0)],
];

fn row(out: &mut Vec<Key>, x0: f32, y: f32, keys: &[K]) {
    let mut x = x0;
    for (label, vk, w) in keys {
        if *vk != 0 {
            out.push(Key { label, vk: *vk, x, y, w: *w, h: 1.0 });
        }
        x += w;
    }
}

/// Every key of a layout.
pub fn keys(size: KbmSize) -> Vec<Key> {
    let mut out = Vec::new();
    let rows: &[&[K]] = match size {
        KbmSize::Small => SMALL,
        KbmSize::Gaming => GAMING,
        KbmSize::Full | KbmSize::Complete => {
            row(&mut out, 0.0, 0.0, F_ROW);
            MAIN
        }
    };
    let top = if out.is_empty() { 0.0 } else { 1.0 + F_GAP };
    for (i, r) in rows.iter().enumerate() {
        row(&mut out, 0.0, top + i as f32, r);
    }
    if size == KbmSize::Complete {
        // Navigation keys and arrows.
        let nav = MAIN_W + 0.25;
        row(&mut out, nav, 0.0, &[("PrtSc", 0x2C, 1.0), ("ScrLk", 0x91, 1.0), ("Pause", 0x13, 1.0)]);
        row(&mut out, nav, top, &[("Ins", 0x2D, 1.0), ("Home", 0x24, 1.0), ("PgUp", 0x21, 1.0)]);
        row(&mut out, nav, top + 1.0, &[("Del", 0x2E, 1.0), ("End", 0x23, 1.0), ("PgDn", 0x22, 1.0)]);
        row(&mut out, nav, top + 3.0, &[("", 0, 1.0), ("Up", 0x26, 1.0)]);
        row(&mut out, nav, top + 4.0, &[("Left", 0x25, 1.0), ("Down", 0x28, 1.0), ("Right", 0x27, 1.0)]);
        // Number pad.
        let pad = nav + 3.25;
        row(&mut out, pad, top, &[("Num", 0x90, 1.0), ("/", 0x6F, 1.0), ("*", 0x6A, 1.0), ("-", 0x6D, 1.0)]);
        row(&mut out, pad, top + 1.0, &[("7", 0x67, 1.0), ("8", 0x68, 1.0), ("9", 0x69, 1.0)]);
        row(&mut out, pad, top + 2.0, &[("4", 0x64, 1.0), ("5", 0x65, 1.0), ("6", 0x66, 1.0)]);
        row(&mut out, pad, top + 3.0, &[("1", 0x61, 1.0), ("2", 0x62, 1.0), ("3", 0x63, 1.0)]);
        row(&mut out, pad, top + 4.0, &[("0", 0x60, 2.0), (".", 0x6E, 1.0)]);
        out.push(Key { label: "+", vk: 0x6B, x: pad + 3.0, y: top + 1.0, w: 1.0, h: 2.0 });
        // The number pad's Enter sends the same key as the main one.
        out.push(Key { label: "Enter", vk: 0x0D, x: pad + 3.0, y: top + 3.0, w: 1.0, h: 2.0 });
    }
    out
}

/// Width and height of a layout in key units.
fn extent(keys: &[Key]) -> (f32, f32) {
    keys.iter().fold((0.0, 0.0), |(w, h), k| (f32::max(w, k.x + k.w), f32::max(h, k.y + k.h)))
}

/// The mouse takes this many key units beside a five-row keyboard.
const MOUSE_UNITS: f32 = 3.4;

/// Width over height of a layout with its mouse, for giving it the right amount of room.
pub fn aspect(size: KbmSize) -> f32 {
    let (w, h) = extent(&keys(size));
    let h = h.max(3.0);
    (w + MOUSE_UNITS * h / 5.0) / h
}

/// Same greys as the controller pictures.
const BODY: Color32 = Color32::from_rgb(58, 60, 68);
const PART: Color32 = Color32::from_rgb(40, 41, 47);
const LABEL: Color32 = Color32::from_rgb(200, 203, 212);

fn cap(p: &egui::Painter, r: Rect, label: &str, on: bool, glow: Color32, size: f32) {
    let inset = r.width().min(r.height()) * 0.06;
    let r = r.shrink(inset);
    let round = Rounding::same(r.width().min(r.height()) * 0.22);
    p.rect_filled(r, round, BODY);
    if on {
        p.rect_filled(r, round, glow.gamma_multiply(0.85));
    }
    let text = if on { Color32::from_rgb(20, 20, 24) } else { LABEL };
    // Words get a smaller size than single letters so "Shift" fits a one-wide key.
    let n = label.chars().count() as f32;
    let size = if n > 2.0 { (size * 0.62).min(r.width() / (n * 0.62)) } else { size };
    p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(size), text);
}

/// Draws the mouse and returns where each of its buttons is, for picking.
fn mouse(p: &egui::Painter, r: Rect, down: &dyn Fn(u16) -> bool, glow: Color32) -> [(u16, Rect); 5] {
    let body = Rect::from_center_size(r.center(), vec2(r.width() * 0.78, r.height() * 0.92));
    let round = Rounding::same(body.width() * 0.45);
    p.rect_filled(body, round, BODY);
    let split = body.top() + body.height() * 0.42;
    let mid = body.center().x;
    let lit = glow.gamma_multiply(0.85);
    let fill = |on: bool| if on { lit } else { Color32::TRANSPARENT };
    let lr = Rounding { nw: body.width() * 0.45, ne: 0.0, sw: 0.0, se: 0.0 };
    let rr = Rounding { nw: 0.0, ne: body.width() * 0.45, sw: 0.0, se: 0.0 };
    let left = Rect::from_min_max(body.min, pos2(mid - 1.0, split)).shrink(2.0);
    let right = Rect::from_min_max(pos2(mid + 1.0, body.top()), pos2(body.right(), split)).shrink(2.0);
    p.rect_filled(left, lr, fill(down(0x01)));
    p.rect_filled(right, rr, fill(down(0x02)));
    p.line_segment([pos2(body.left(), split), pos2(body.right(), split)], Stroke::new(1.5_f32, PART));
    p.line_segment([pos2(mid, body.top()), pos2(mid, split)], Stroke::new(1.5_f32, PART));
    // Scroll wheel: all of it lights for a middle click, the top half while scrolling up and the
    // bottom half while scrolling down.
    let wheel = Rect::from_center_size(pos2(mid, body.top() + body.height() * 0.2), vec2(body.width() * 0.17, body.height() * 0.24));
    let half = wheel.width() * 0.5;
    p.rect_filled(wheel, Rounding::same(half), PART);
    if down(0x04) {
        p.rect_filled(wheel, Rounding::same(half), glow);
    }
    if down(WHEEL_UP) {
        p.rect_filled(Rect::from_min_max(wheel.min, pos2(wheel.right(), wheel.center().y)), Rounding { nw: half, ne: half, sw: 0.0, se: 0.0 }, glow);
    }
    if down(WHEEL_DOWN) {
        p.rect_filled(Rect::from_min_max(pos2(wheel.left(), wheel.center().y), wheel.max), Rounding { nw: 0.0, ne: 0.0, sw: half, se: half }, glow);
    }
    // Side buttons: forward above back.
    let mut side = [Rect::NOTHING; 2];
    for (i, vk) in [(0, 0x06), (1, 0x05)] {
        let y = body.top() + body.height() * (0.5 + i as f32 * 0.14);
        let b = Rect::from_min_size(pos2(body.left() - body.width() * 0.07, y), vec2(body.width() * 0.1, body.height() * 0.11));
        p.rect_filled(b, Rounding::same(2.0), if down(vk) { glow } else { BODY });
        side[i] = b.expand(3.0);
    }
    [(0x04, wheel.expand(2.0)), (0x06, side[0]), (0x05, side[1]), (0x01, left), (0x02, right)]
}

/// Picking on the Keyboard & mouse page: which key is selected, and which have something bound.
pub struct Pick<'a> {
    pub selected: Option<u16>,
    pub bound: &'a dyn Fn(u16) -> bool,
    pub accent: Color32,
}

fn draw(ui: &egui::Ui, rect: Rect, size: KbmSize, down: &dyn Fn(u16) -> bool, glow: Color32, pick: Option<&Pick>) -> Option<u16> {
    let keys = keys(size);
    let (row_w, rows_h) = extent(&keys);
    // The mouse is never shorter than three rows, so it stays mouse-shaped on small layouts.
    let h_units = rows_h.max(3.0);
    let mouse_w = MOUSE_UNITS * h_units / 5.0;
    let units_w = row_w + mouse_w;
    let unit = (rect.width() / units_w).min(rect.height() / h_units);
    let total = vec2(unit * units_w, unit * h_units);
    let origin = rect.center() - total / 2.0;
    let p = ui.painter_at(rect);
    let text = unit * if matches!(size, KbmSize::Full | KbmSize::Complete) { 0.3 } else { 0.34 };
    let mut clicked = None;
    // Marks a pickable spot: hover, bound and selected outlines, and the click itself.
    let mut spot = |r: Rect, vk: u16, salt: usize, round: f32| {
        let Some(pick) = pick else { return };
        let resp = ui.interact(r, ui.id().with(("kbm-key", salt)), egui::Sense::click());
        if resp.clicked() {
            clicked = Some(vk);
        }
        let stroke = if pick.selected == Some(vk) {
            Some(Stroke::new(2.0_f32, pick.accent))
        } else if resp.hovered() {
            Some(Stroke::new(1.5_f32, Color32::from_white_alpha(120)))
        } else if (pick.bound)(vk) {
            Some(Stroke::new(1.5_f32, pick.accent.gamma_multiply(0.6)))
        } else {
            None
        };
        if let Some(s) = stroke {
            p.rect_stroke(r, Rounding::same(round), s);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    };
    for (i, k) in keys.iter().enumerate() {
        let r = Rect::from_min_size(pos2(origin.x + k.x * unit, origin.y + k.y * unit), vec2(unit * k.w, unit * k.h));
        cap(&p, r, k.label, down(k.vk), glow, text);
        let inner = r.shrink(unit * 0.06);
        spot(inner, k.vk, i, inner.width().min(inner.height()) * 0.22);
    }
    let m = Rect::from_min_size(pos2(origin.x + unit * (row_w + 0.4), origin.y), vec2(unit * (mouse_w - 0.4), total.y));
    for (i, (vk, r)) in mouse(&p, m, down, glow).into_iter().enumerate() {
        spot(r, vk, 1000 + i, 4.0);
    }
    clicked
}

/// Paints the keyboard and mouse into `rect`. `down` says whether a key or mouse button is held.
pub fn paint(ui: &egui::Ui, rect: Rect, size: KbmSize, down: impl Fn(u16) -> bool, glow: Color32) {
    draw(ui, rect, size, &down, glow, None);
}

/// Paints it with keys you can click. Returns the key or mouse button that was clicked.
pub fn paint_pick(ui: &egui::Ui, rect: Rect, size: KbmSize, down: impl Fn(u16) -> bool, glow: Color32, pick: &Pick) -> Option<u16> {
    draw(ui, rect, size, &down, glow, Some(pick))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_line_up() {
        // Every row of the main block ends at the same edge.
        for row in MAIN.iter().chain([F_ROW].iter()) {
            let w: f32 = row.iter().map(|k| k.2).sum();
            assert!((w - MAIN_W).abs() < 0.01, "row is {w} units");
        }
    }

    #[test]
    fn full_size_has_every_key() {
        let all = keys(KbmSize::Complete);
        // 104 keys: the number pad's Enter shares a code with the main one.
        assert_eq!(all.len(), 104);
        let mut codes: Vec<u16> = all.iter().map(|k| k.vk).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 103);
        // Nothing overlaps.
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let apart = a.x + a.w <= b.x + 0.001 || b.x + b.w <= a.x + 0.001 || a.y + a.h <= b.y + 0.001 || b.y + b.h <= a.y + 0.001;
                assert!(apart, "{} and {} overlap", a.label, b.label);
            }
        }
        // The smaller layouts only show keys the full one has.
        for size in [KbmSize::Small, KbmSize::Gaming, KbmSize::Full] {
            for k in keys(size) {
                assert!(codes.contains(&k.vk), "{} is missing from the full-size layout", k.label);
            }
        }
    }
}
