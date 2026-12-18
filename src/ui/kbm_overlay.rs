//! Keyboard and mouse overlay, drawn flat and clean like the controller pictures: grey keycaps
//! that fill with the glow colour while held, and a mouse beside them that lights the same way.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Rounding, Stroke, pos2, vec2};

/// One key: label, virtual-key code, width in key units.
type K = (&'static str, u16, f32);

const FULL: &[&[K]] = &[
    &[("Esc", 0x1B, 1.0), ("1", 0x31, 1.0), ("2", 0x32, 1.0), ("3", 0x33, 1.0), ("4", 0x34, 1.0), ("5", 0x35, 1.0), ("6", 0x36, 1.0), ("7", 0x37, 1.0), ("8", 0x38, 1.0), ("9", 0x39, 1.0), ("0", 0x30, 1.0), ("Back", 0x08, 2.0)],
    &[("Tab", 0x09, 1.5), ("Q", 0x51, 1.0), ("W", 0x57, 1.0), ("E", 0x45, 1.0), ("R", 0x52, 1.0), ("T", 0x54, 1.0), ("Y", 0x59, 1.0), ("U", 0x55, 1.0), ("I", 0x49, 1.0), ("O", 0x4F, 1.0), ("P", 0x50, 1.0), ("Enter", 0x0D, 1.5)],
    &[("Caps", 0x14, 1.75), ("A", 0x41, 1.0), ("S", 0x53, 1.0), ("D", 0x44, 1.0), ("F", 0x46, 1.0), ("G", 0x47, 1.0), ("H", 0x48, 1.0), ("J", 0x4A, 1.0), ("K", 0x4B, 1.0), ("L", 0x4C, 1.0), ("Enter", 0x0D, 2.25)],
    &[("Shift", 0x10, 2.25), ("Z", 0x5A, 1.0), ("X", 0x58, 1.0), ("C", 0x43, 1.0), ("V", 0x56, 1.0), ("B", 0x42, 1.0), ("N", 0x4E, 1.0), ("M", 0x4D, 1.0), (",", 0xBC, 1.0), (".", 0xBE, 1.0), ("Shift", 0x10, 1.75)],
    &[("Ctrl", 0x11, 1.5), ("Win", 0x5B, 1.25), ("Alt", 0x12, 1.25), ("Space", 0x20, 6.0), ("Alt", 0x12, 1.25), ("Ctrl", 0x11, 1.75)],
];

/// The left side of the keyboard, where games keep their keys.
const GAMING: &[&[K]] = &[
    &[("Esc", 0x1B, 1.0), ("1", 0x31, 1.0), ("2", 0x32, 1.0), ("3", 0x33, 1.0), ("4", 0x34, 1.0), ("5", 0x35, 1.0)],
    &[("Tab", 0x09, 1.5), ("Q", 0x51, 1.0), ("W", 0x57, 1.0), ("E", 0x45, 1.0), ("R", 0x52, 1.0), ("T", 0x54, 1.0)],
    &[("Caps", 0x14, 1.75), ("A", 0x41, 1.0), ("S", 0x53, 1.0), ("D", 0x44, 1.0), ("F", 0x46, 1.0), ("G", 0x47, 1.0)],
    &[("Shift", 0x10, 2.25), ("Z", 0x5A, 1.0), ("X", 0x58, 1.0), ("C", 0x43, 1.0), ("V", 0x56, 1.0)],
    &[("Ctrl", 0x11, 1.5), ("Alt", 0x12, 1.25), ("Space", 0x20, 3.75)],
];

/// Movement only. A key with no code and no label is a gap.
const SMALL: &[&[K]] = &[
    &[("", 0, 1.0), ("Q", 0x51, 1.0), ("W", 0x57, 1.0), ("E", 0x45, 1.0)],
    &[("Shift", 0x10, 1.0), ("A", 0x41, 1.0), ("S", 0x53, 1.0), ("D", 0x44, 1.0)],
    &[("Ctrl", 0x11, 1.0), ("Space", 0x20, 3.0)],
];

fn rows(size: crate::model::KbmSize) -> &'static [&'static [K]] {
    match size {
        crate::model::KbmSize::Full => FULL,
        crate::model::KbmSize::Gaming => GAMING,
        crate::model::KbmSize::Small => SMALL,
    }
}

fn row_units(rows: &[&[K]]) -> f32 {
    rows.iter().map(|r| r.iter().map(|k| k.2).sum::<f32>()).fold(0.0, f32::max)
}
/// The mouse takes this many key units to the right of the keyboard.
const MOUSE_UNITS: f32 = 3.4;

/// Same greys as the controller pictures.
const BODY: Color32 = Color32::from_rgb(58, 60, 68);
const PART: Color32 = Color32::from_rgb(40, 41, 47);
const LABEL: Color32 = Color32::from_rgb(200, 203, 212);

fn cap(p: &egui::Painter, r: Rect, label: &str, on: bool, glow: Color32, size: f32) {
    let r = r.shrink(r.height() * 0.06);
    let round = Rounding::same(r.height() * 0.22);
    p.rect_filled(r, round, BODY);
    if on {
        p.rect_filled(r, round, glow.gamma_multiply(0.85));
    }
    let text = if on { Color32::from_rgb(20, 20, 24) } else { LABEL };
    // Words get a smaller size than single letters so "Shift" fits a one-wide key.
    let size = if label.chars().count() > 2 { (size * 0.62).min(r.width() / (label.chars().count() as f32 * 0.62)) } else { size };
    p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(size), text);
}

fn mouse(p: &egui::Painter, r: Rect, down: impl Fn(u16) -> bool, glow: Color32) {
    let body = Rect::from_center_size(r.center(), vec2(r.width() * 0.78, r.height() * 0.92));
    let round = Rounding::same(body.width() * 0.45);
    p.rect_filled(body, round, BODY);
    let split = body.top() + body.height() * 0.42;
    let mid = body.center().x;
    let fill = |on: bool| if on { glow.gamma_multiply(0.85) } else { Color32::TRANSPARENT };
    let lr = Rounding { nw: body.width() * 0.45, ne: 0.0, sw: 0.0, se: 0.0 };
    let rr = Rounding { nw: 0.0, ne: body.width() * 0.45, sw: 0.0, se: 0.0 };
    p.rect_filled(Rect::from_min_max(body.min, pos2(mid - 1.0, split)).shrink(2.0), lr, fill(down(0x01)));
    p.rect_filled(Rect::from_min_max(pos2(mid + 1.0, body.top()), pos2(body.right(), split)).shrink(2.0), rr, fill(down(0x02)));
    p.line_segment([pos2(body.left(), split), pos2(body.right(), split)], Stroke::new(1.5_f32, PART));
    p.line_segment([pos2(mid, body.top()), pos2(mid, split)], Stroke::new(1.5_f32, PART));
    // Scroll wheel / middle button.
    let wheel = Rect::from_center_size(pos2(mid, body.top() + body.height() * 0.2), vec2(body.width() * 0.14, body.height() * 0.18));
    p.rect_filled(wheel, Rounding::same(wheel.width() * 0.5), if down(0x04) { glow } else { PART });
    // Side buttons.
    for (i, vk) in [(0, 0x06), (1, 0x05)] {
        let y = body.top() + body.height() * (0.5 + i as f32 * 0.14);
        let b = Rect::from_min_size(pos2(body.left() - body.width() * 0.07, y), vec2(body.width() * 0.1, body.height() * 0.11));
        p.rect_filled(b, Rounding::same(2.0), if down(vk) { glow } else { BODY });
    }
}

/// Paints the keyboard and mouse into `rect`. `down` says whether a key or mouse button is held.
pub fn paint(ui: &egui::Ui, rect: Rect, size: crate::model::KbmSize, down: impl Fn(u16) -> bool, glow: Color32) {
    let rows = rows(size);
    let row_w = row_units(rows);
    // The mouse is never shorter than three rows, so it stays mouse-shaped on small layouts.
    let h_units = (rows.len() as f32).max(3.0);
    let mouse_w = MOUSE_UNITS * h_units / 5.0;
    let units_w = row_w + mouse_w;
    let unit = (rect.width() / units_w).min(rect.height() / h_units);
    let total = vec2(unit * units_w, unit * h_units);
    let origin = rect.center() - total / 2.0;
    let p = ui.painter_at(rect);
    let text = unit * if size == crate::model::KbmSize::Full { 0.3 } else { 0.34 };
    for (row, keys) in rows.iter().enumerate() {
        let mut x = origin.x;
        let y = origin.y + row as f32 * unit;
        for (label, vk, w) in keys.iter() {
            let r = Rect::from_min_size(pos2(x, y), vec2(unit * w, unit));
            if *vk != 0 {
                cap(&p, r, label, down(*vk), glow, text);
            }
            x += unit * w;
        }
    }
    let m = Rect::from_min_size(pos2(origin.x + unit * (row_w + 0.4), origin.y), vec2(unit * (mouse_w - 0.4), total.y));
    mouse(&p, m, &down, glow);
}

#[cfg(test)]
mod tests {
    #[test]
    fn rows_line_up() {
        // Every row of the full keyboard ends at the same edge.
        for row in super::FULL {
            let w: f32 = row.iter().map(|k| k.2).sum();
            assert!((w - 13.0).abs() < 0.01, "row is {w} units");
        }
    }
}
