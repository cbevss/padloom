//! Controller illustrations per model (DualSense, DualShock 4, Xbox, Switch Pro), laid out from
//! measurements of real controllers and the user's reference art. Display only: hovering and clicking do
//! nothing; pressing a real button lights it up. `paint` draws into any rectangle (main window or overlay).

use super::body::{self, Frame};
use super::theme::*;
use crate::mapping::{self, PadSnapshot};
use crate::model::{Btn, ControllerKind, Element, Set, Side};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2, pos2, vec2};

pub const DESIGN: Vec2 = Vec2::new(body::DESIGN_W, body::DESIGN_H);

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[derive(Clone, Copy, PartialEq)]
enum Face {
    /// White buttons, dark outline, grey outlined symbols (DualSense).
    PsLight,
    /// Dark buttons with coloured symbols (DualShock 4).
    PsColour,
    /// Black buttons with coloured letters (Xbox).
    Xbox,
    /// Black buttons with light letters (Switch Pro).
    Nintendo,
}

#[derive(Clone, Copy, PartialEq)]
enum Dpad {
    /// Four separate pads pointing to the centre (PlayStation).
    Split { outer: f32, mid: f32, tip: f32, half_w: f32 },
    /// One cross (Xbox, Switch).
    Cross { len: f32, half_w: f32 },
}

#[derive(Clone, Copy)]
enum Small {
    /// Capsule: centre, length, width (vertical when `vertical`).
    Pill(f32, f32, f32, f32, bool),
    Circle(f32, f32, f32),
    Square(f32, f32, f32),
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    None,
    View,
    Menu,
    Minus,
    Plus,
    Ring,
    Home,
}

struct Layout {
    dpad: (f32, f32),
    dpad_style: Dpad,
    dpad_well: f32,
    face: (f32, f32),
    face_gap: f32,
    face_r: f32,
    face_well: f32,
    face_style: Face,
    ls: (f32, f32),
    rs: (f32, f32),
    stick_ring: f32,
    stick_well: f32,
    stick_cap: f32,
    trigger: (f32, f32, f32, f32),
    bumper: (f32, f32, f32, f32),
    smalls: Vec<(Btn, Small, Glyph)>,
    guide: (f32, f32, f32),
}

struct Pal {
    btn: Color32,
    btn_edge: Color32,
    symbol: Color32,
    dpad: Color32,
    dpad_arrow: Color32,
    well: Color32,
    stick_ring: Color32,
    stick_well: Color32,
    cap: Color32,
    cap_inner: Color32,
    trigger: Color32,
    bumper: Color32,
    small: Color32,
    small_edge: Color32,
    guide: Color32,
    guide_mark: Color32,
    label: Color32,
}

fn layout(kind: ControllerKind) -> Layout {
    match kind {
        ControllerKind::PlayStation => Layout {
            dpad: (26.0, 28.6),
            dpad_style: Dpad::Split { outer: 14.6, mid: 6.8, tip: 3.4, half_w: 4.2 },
            dpad_well: 0.0,
            face: (132.7, 29.2),
            face_gap: 12.4,
            face_r: 5.4,
            face_well: 0.0,
            face_style: Face::PsLight,
            ls: (52.7, 52.1),
            rs: (107.3, 52.1),
            stick_ring: 0.0,
            stick_well: 11.4,
            stick_cap: 8.6,
            trigger: (20.0, -10.0, 44.0, 4.0),
            bumper: (14.0, -2.4, 47.0, 5.0),
            smalls: vec![
                (Btn::Back, Small::Pill(40.0, 8.9, 7.2, 3.4, true), Glyph::None),
                (Btn::Start, Small::Pill(120.0, 8.9, 7.2, 3.4, true), Glyph::None),
                (Btn::Misc1, Small::Pill(80.0, 61.6, 6.6, 2.0, false), Glyph::None),
            ],
            guide: (80.0, 51.4, 3.2),
        },
        ControllerKind::PlayStation4 => Layout {
            dpad: (28.9, 24.4),
            dpad_style: Dpad::Split { outer: 11.4, mid: 5.4, tip: 3.0, half_w: 3.7 },
            dpad_well: 15.0,
            face: (131.8, 24.7),
            face_gap: 12.2,
            face_r: 4.7,
            face_well: 15.0,
            face_style: Face::PsColour,
            ls: (54.0, 46.9),
            rs: (106.7, 46.9),
            stick_ring: 14.0,
            stick_well: 10.3,
            stick_cap: 9.4,
            trigger: (21.0, -9.0, 46.0, 2.6),
            bumper: (15.0, -2.4, 48.0, 4.0),
            smalls: vec![
                (Btn::Back, Small::Pill(47.0, 7.7, 5.6, 2.6, true), Glyph::None),
                (Btn::Start, Small::Pill(114.5, 7.7, 5.6, 2.6, true), Glyph::None),
            ],
            guide: (80.4, 49.8, 2.8),
        },
        ControllerKind::Xbox => Layout {
            dpad: (56.1, 48.7),
            dpad_style: Dpad::Cross { len: 11.0, half_w: 3.6 },
            dpad_well: 12.3,
            face: (115.8, 24.3),
            face_gap: 10.5,
            face_r: 5.4,
            face_well: 0.0,
            face_style: Face::Xbox,
            ls: (37.6, 25.3),
            rs: (96.7, 48.0),
            stick_ring: 0.0,
            stick_well: 12.0,
            stick_cap: 8.4,
            trigger: (28.0, -12.0, 58.0, 2.0),
            bumper: (18.0, -4.0, 60.0, 4.0),
            smalls: vec![
                (Btn::Back, Small::Circle(65.3, 25.3, 3.4), Glyph::View),
                (Btn::Start, Small::Circle(87.5, 25.3, 3.4), Glyph::Menu),
            ],
            guide: (77.0, 7.6, 5.6),
        },
        ControllerKind::Nintendo => Layout {
            dpad: (50.5, 50.0),
            dpad_style: Dpad::Cross { len: 12.5, half_w: 3.8 },
            dpad_well: 13.6,
            face: (121.0, 27.3),
            face_gap: 13.0,
            face_r: 5.4,
            face_well: 0.0,
            face_style: Face::Nintendo,
            ls: (30.8, 28.6),
            rs: (100.3, 50.0),
            stick_ring: 0.0,
            stick_well: 12.8,
            stick_cap: 9.4,
            trigger: (16.0, -9.0, 42.0, 2.6),
            bumper: (12.0, -2.4, 46.0, 4.0),
            smalls: vec![
                (Btn::Back, Small::Circle(56.2, 15.0, 3.2), Glyph::Minus),
                (Btn::Start, Small::Circle(96.6, 15.0, 3.2), Glyph::Plus),
                (Btn::Misc1, Small::Square(64.8, 27.8, 5.0), Glyph::Ring),
            ],
            guide: (88.0, 27.8, 3.6),
        },
    }
}

fn palette(kind: ControllerKind) -> Pal {
    match kind {
        ControllerKind::PlayStation => Pal {
            btn: rgb(0xEDEFF4),
            btn_edge: rgb(0x7C808A),
            symbol: rgb(0x6E7380),
            dpad: rgb(0xEDEFF4),
            dpad_arrow: rgb(0x6E7380),
            well: rgb(0xE4E6EC),
            stick_ring: rgb(0x1D1E23),
            stick_well: rgb(0x1B1C21),
            cap: rgb(0x2E3036),
            cap_inner: rgb(0x26272C),
            trigger: rgb(0x1E1F24),
            bumper: rgb(0x28292F),
            small: rgb(0xEDEFF4),
            small_edge: rgb(0x8A8E98),
            guide: rgb(0x1E1F24),
            guide_mark: rgb(0x8C9099),
            label: rgb(0x8B91A5),
        },
        ControllerKind::PlayStation4 => Pal {
            btn: rgb(0x1A1C2A),
            btn_edge: rgb(0x11121C),
            symbol: rgb(0xB9BCC6),
            dpad: rgb(0x3A3D51),
            dpad_arrow: rgb(0x8C90A3),
            well: rgb(0x1C1E2C),
            stick_ring: rgb(0x2E3144),
            stick_well: rgb(0x0F1018),
            cap: rgb(0x2F3245),
            cap_inner: rgb(0x3A3D52),
            trigger: rgb(0x22253A),
            bumper: rgb(0x2E3146),
            small: rgb(0x3E4156),
            small_edge: rgb(0x22243A),
            guide: rgb(0x0F1018),
            guide_mark: rgb(0x9A9EB0),
            label: rgb(0x8B91A5),
        },
        ControllerKind::Xbox => Pal {
            btn: rgb(0x141416),
            btn_edge: rgb(0x0C0C0E),
            symbol: rgb(0xD5D7DD),
            dpad: rgb(0x141416),
            dpad_arrow: rgb(0x141416),
            well: rgb(0xDCDCE0),
            stick_ring: rgb(0x141416),
            stick_well: rgb(0x141416),
            cap: rgb(0x2B2B2F),
            cap_inner: rgb(0x232326),
            trigger: rgb(0x141416),
            bumper: rgb(0x1E1E21),
            small: rgb(0x141416),
            small_edge: rgb(0x0C0C0E),
            guide: rgb(0xF4F4F6),
            guide_mark: rgb(0x2A2A2E),
            label: rgb(0x8B91A5),
        },
        ControllerKind::Nintendo => Pal {
            btn: rgb(0x17181B),
            btn_edge: rgb(0x0E0F11),
            symbol: rgb(0xD8DADF),
            dpad: rgb(0x17181B),
            dpad_arrow: rgb(0x8D9098),
            well: rgb(0x232428),
            stick_ring: rgb(0x1D1E22),
            stick_well: rgb(0x1D1E22),
            cap: rgb(0x2D2F34),
            cap_inner: rgb(0x25262A),
            trigger: rgb(0x17181B),
            bumper: rgb(0x222327),
            small: rgb(0x17181B),
            small_edge: rgb(0x0E0F11),
            guide: rgb(0x17181B),
            guide_mark: rgb(0xBFC2C8),
            label: rgb(0x8B91A5),
        },
    }
}

fn symbol_colour(kind: ControllerKind, b: Btn, pal: &Pal) -> Color32 {
    match kind {
        ControllerKind::PlayStation4 => match b {
            Btn::Y => rgb(0x3CC9A0),
            Btn::B => rgb(0xE8615F),
            Btn::X => rgb(0xE079C9),
            Btn::A => rgb(0x6FA8E8),
            _ => pal.symbol,
        },
        ControllerKind::Xbox => match b {
            Btn::Y => rgb(0xF2C230),
            Btn::B => rgb(0xE0362F),
            Btn::A => rgb(0x46B04A),
            Btn::X => rgb(0x2F7BE0),
            _ => pal.symbol,
        },
        _ => pal.symbol,
    }
}

fn trigger_labels(kind: ControllerKind) -> [&'static str; 4] {
    match kind {
        ControllerKind::Xbox => ["LT", "RT", "LB", "RB"],
        ControllerKind::Nintendo => ["ZL", "ZR", "L", "R"],
        _ => ["L2", "R2", "L1", "R1"],
    }
}

#[derive(Clone)]
enum Hit {
    Circle(Pos2, f32),
    Rect(Rect, f32),
    Poly(Vec<Pos2>),
}

impl Hit {
    fn fill(&self, p: &egui::Painter, col: Color32) {
        match self {
            Hit::Circle(c, r) => {
                p.circle_filled(*c, *r, col);
            }
            Hit::Rect(r, round) => {
                p.rect_filled(*r, Rounding::same(*round), col);
            }
            Hit::Poly(pts) => {
                p.add(egui::Shape::convex_polygon(pts.clone(), col, Stroke::new(2.0_f32, col)));
            }
        }
    }

    fn ring(&self, p: &egui::Painter, grow: f32, stroke: Stroke) {
        match self {
            Hit::Circle(c, r) => {
                p.circle_stroke(*c, r + grow, stroke);
            }
            Hit::Rect(r, round) => {
                p.rect_stroke(r.expand(grow), Rounding::same(round + grow), stroke);
            }
            Hit::Poly(pts) => {
                let c = pts.iter().fold(Vec2::ZERO, |a, q| a + q.to_vec2()) / pts.len() as f32;
                let grown: Vec<Pos2> = pts.iter().map(|q| *q + (q.to_vec2() - c).normalized() * grow).collect();
                p.add(egui::Shape::closed_line(grown, stroke));
            }
        }
    }
}

/// Glow on a pressed part. `pressed` 0..1 (partial for half-pulled triggers).
/// Lights a pressed part: a fill inside its own outline only, no halo or ring.
fn light(p: &egui::Painter, hit: &Hit, level: f32, colour: Color32) {
    if level <= 0.0 {
        return;
    }
    hit.fill(p, colour.gamma_multiply(0.85 * level.clamp(0.0, 1.0)));
}

/// Brightness of a pressed part: a quick bright flash on press that settles to a steady fill while
/// held, then off on release. `active` is the press amount (0..1). Keyed per drawing slot.
pub fn flash(ctx: &egui::Context, slot: &str, e: Element, active: f32) -> f32 {
    const PEAK: f32 = 1.0;
    const HELD: f32 = 0.55;
    const FADE: f64 = 0.18;
    let id = egui::Id::new(("flash", slot, e));
    if active <= 0.0 {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return 0.0;
    }
    let now = ctx.input(|i| i.time);
    let t0 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let dt = now - t0;
    let level = if dt >= FADE {
        HELD
    } else {
        ctx.request_repaint();
        HELD + (PEAK - HELD) * (1.0 - (dt / FADE) as f32)
    };
    level * active.clamp(0.0, 1.0).max(if active > 0.0 { 0.35 } else { 0.0 })
}

fn rotate(v: Vec2, quarter_turns: u8) -> Vec2 {
    match quarter_turns % 4 {
        0 => v,
        1 => vec2(-v.y, v.x),
        2 => vec2(-v.x, -v.y),
        _ => vec2(v.y, -v.x),
    }
}

fn draw_ps_symbol(p: &egui::Painter, b: Btn, c: Pos2, r: f32, col: Color32) {
    let st = Stroke::new((r * 0.14).max(1.1), col);
    let k = r * 0.46;
    match b {
        Btn::A => {
            p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], st);
            p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], st);
        }
        Btn::B => {
            p.circle_stroke(c, k * 1.05, st);
        }
        Btn::X => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::splat(k * 1.85)), Rounding::same(1.0), st);
        }
        Btn::Y => {
            let pts = vec![c + vec2(0.0, -k * 1.15), c + vec2(k * 1.1, k * 0.78), c + vec2(-k * 1.1, k * 0.78)];
            p.add(egui::Shape::closed_line(pts, st));
        }
        _ => {}
    }
}

/// How strongly an element is being used right now (1 = pressed; triggers ramp with pull).
pub fn element_active(set: Option<&Set>, snap: &PadSnapshot, e: Element) -> f32 {
    match e {
        Element::Button(b) => {
            if snap.buttons[b.index()] {
                1.0
            } else {
                0.0
            }
        }
        Element::Trigger(s) => {
            let v = snap.triggers[s.idx()].clamp(0.0, 1.0);
            let th = set.map(|x| x.triggers[s.idx()].threshold).unwrap_or(0.35);
            if v >= th { 1.0 } else { v * 0.6 }
        }
        Element::Stick(s) => {
            let (dz, outer) = set.map(|x| (x.sticks[s.idx()].deadzone, x.sticks[s.idx()].outer)).unwrap_or((0.15, 0.95));
            let [x, y] = snap.sticks[s.idx()];
            let (_, _, n) = mapping::radial(x, y, dz.max(0.12), outer);
            if n > 0.0 { 1.0 } else { 0.0 }
        }
    }
}

/// Options for one drawing.
pub struct PaintOpts {
    /// Pulsing ring around this element (button setup).
    pub target: Option<Element>,
    /// Move the stick caps with the sticks.
    pub move_sticks: bool,
    /// Glow colour for pressed parts.
    pub glow: Color32,
    /// Texture cache slot ("main", "overlay").
    pub slot: &'static str,
    /// DualSense Edge: uses the Edge picture when the user set one.
    pub edge: bool,
    /// Use the background-removed copy of a user picture (overlay).
    pub cutout: bool,
}

impl Default for PaintOpts {
    fn default() -> Self {
        Self { target: None, move_sticks: true, glow: ACCENT, slot: "main", edge: false, cutout: false }
    }
}

/// Main-window diagram: fills the available width.
pub fn show(ui: &mut egui::Ui, set: &Set, snap: Option<&PadSnapshot>, target: Option<Element>, kind: ControllerKind, edge: bool) {
    let avail = ui.available_width();
    let scale = (avail / DESIGN.x).clamp(0.55, 1.35);
    let (rect, _) = ui.allocate_exact_size(vec2(avail, DESIGN.y * scale), Sense::hover());
    let snap = snap.copied().unwrap_or_default();
    paint(ui, rect, Some(set), &snap, kind, &PaintOpts { target, edge, ..Default::default() });
}

/// Draws the controller fitted into `rect`.
pub fn paint(ui: &egui::Ui, rect: Rect, set: Option<&Set>, snap: &PadSnapshot, kind: ControllerKind, opts: &PaintOpts) {
    if super::picture::paint(ui, rect, set, snap, crate::pictures::PictureModel::from_kind(kind, opts.edge), opts) {
        return;
    }
    let scale = (rect.width() / DESIGN.x).min(rect.height() / DESIGN.y).max(0.05);
    let size = DESIGN * scale;
    let origin = rect.center() - size / 2.0;
    let pad = body::PAD;
    let painter = ui.painter_at(rect.expand(pad * scale));
    let lay = layout(kind);
    let pal = palette(kind);
    let fr = Frame::of(kind);
    let at = |x: f32, y: f32| origin + vec2(fr.x(x), fr.y(y)) * scale;
    let mm = |v: f32| fr.len(v) * scale;
    let rect_mm = |r: (f32, f32, f32, f32)| Rect::from_min_max(at(r.0, r.1), at(r.2, r.3));
    let mirror = |r: (f32, f32, f32, f32)| (fr.w_mm - r.2, r.1, fr.w_mm - r.0, r.3);
    let mut hits: Vec<(Element, Hit)> = Vec::new();
    let ctx = ui.ctx().clone();
    let glow = |painter: &egui::Painter, e: Element, h: &Hit| light(painter, h, flash(&ctx, opts.slot, e, element_active(set, snap, e)), opts.glow);

    // Triggers, then bumpers, behind the top edge.
    let labels = trigger_labels(kind);
    for (side, r, label) in [(Side::Left, lay.trigger, labels[0]), (Side::Right, mirror(lay.trigger), labels[1])] {
        let rr = rect_mm(r);
        let round = mm(5.0);
        painter.rect_filled(rr.translate(vec2(0.0, 1.5)), Rounding::same(round), Color32::from_black_alpha(70));
        painter.rect_filled(rr, Rounding::same(round), pal.trigger);
        painter.text(pos2(rr.center().x, rr.top() + mm(4.0)), Align2::CENTER_CENTER, label, FontId::new(mm(3.2).max(7.0), semibold()), pal.label);
        let h = Hit::Rect(rr, round);
        glow(&painter, Element::Trigger(side), &h);
        hits.push((Element::Trigger(side), h));
    }
    for (b, r) in [(Btn::LB, lay.bumper), (Btn::RB, mirror(lay.bumper))] {
        let rr = rect_mm(r);
        let round = mm(3.0);
        painter.rect_filled(rr.translate(vec2(0.0, 1.0)), Rounding::same(round), Color32::from_black_alpha(70));
        painter.rect_filled(rr, Rounding::same(round), pal.bumper);
        let h = Hit::Rect(rr, round);
        glow(&painter, Element::Button(b), &h);
        hits.push((Element::Button(b), h));
    }

    // Body.
    let tex = body::texture(ui.ctx(), kind, scale, opts.slot);
    let body_rect = Rect::from_min_max(origin - Vec2::splat(pad * scale), origin + (DESIGN + Vec2::splat(pad)) * scale);
    painter.image(tex.id(), body_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);

    // Model details.
    match kind {
        ControllerKind::PlayStation => {
            let bar = rgb(0x3B82F6);
            for (a, b) in [((45.2, 1.6), (50.0, 24.8)), ((114.8, 1.6), (110.0, 24.8))] {
                for (w, al) in [(3.0, 45u8), (1.6, 140), (0.9, 255)] {
                    painter.line_segment([at(a.0, a.1), at(b.0, b.1)], Stroke::new(mm(w), Color32::from_rgba_unmultiplied(bar.r(), bar.g(), bar.b(), al)));
                }
            }
            for row in 0..2 {
                for col in 0..5 {
                    painter.circle_filled(at(76.0 + col as f32 * 2.0, 39.8 + row as f32 * 2.0), mm(0.55), rgb(0x5C5F67));
                }
            }
            painter.circle_filled(at(80.0, 69.0), mm(0.5), rgb(0x4A4C53));
        }
        ControllerKind::PlayStation4 => {
            for row in 0..10 {
                for col in 0..20 {
                    painter.circle_filled(at(56.0 + col as f32 * 2.6, 2.6 + row as f32 * 2.7), mm(0.32), rgb(0x2A2D40));
                }
            }
            for row in 0..3 {
                for col in 0..(5 - row % 2) {
                    painter.circle_filled(at(76.6 + col as f32 * 1.9 + (row % 2) as f32 * 0.95, 36.4 + row as f32 * 1.4), mm(0.45), rgb(0x171926));
                }
            }
        }
        _ => {}
    }
    if let Some(tp) = body::touchpad_mm(kind) {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &tp {
            x0 = x0.min(p[0]);
            y0 = y0.min(p[1]);
            x1 = x1.max(p[0]);
            y1 = y1.max(p[1]);
        }
        let h = Hit::Rect(rect_mm((x0, y0, x1, y1)), mm(8.0));
        glow(&painter, Element::Button(Btn::Touchpad), &h);
        hits.push((Element::Button(Btn::Touchpad), h));
    }

    // D-pad.
    let dc = at(lay.dpad.0, lay.dpad.1);
    if lay.dpad_well > 0.0 {
        painter.circle_filled(dc, mm(lay.dpad_well), pal.well);
    }
    let dirs = [(Btn::DUp, 0u8), (Btn::DRight, 1), (Btn::DDown, 2), (Btn::DLeft, 3)];
    match lay.dpad_style {
        Dpad::Split { outer, mid, tip, half_w } => {
            for (b, q) in dirs {
                let base = [vec2(-half_w, -outer), vec2(half_w, -outer), vec2(half_w, -mid), vec2(0.0, -tip), vec2(-half_w, -mid)];
                let pts: Vec<Pos2> = base.iter().map(|v| dc + rotate(*v, q) * fr.s * scale).collect();
                let shadow: Vec<Pos2> = pts.iter().map(|p| *p + vec2(0.0, mm(0.5))).collect();
                painter.add(egui::Shape::convex_polygon(shadow, Color32::from_black_alpha(60), Stroke::new(mm(1.0), Color32::from_black_alpha(60))));
                let edge = if lay.face_style == Face::PsLight { Stroke::new(mm(0.35).max(1.0), pal.btn_edge) } else { Stroke::new(mm(1.0), pal.dpad) };
                painter.add(egui::Shape::convex_polygon(pts.clone(), pal.dpad, Stroke::new(mm(1.0), pal.dpad)));
                if lay.face_style == Face::PsLight {
                    painter.add(egui::Shape::closed_line(pts.clone(), edge));
                }
                let tip_c = dc + rotate(vec2(0.0, -(outer + mid) / 2.0 - 0.6), q) * fr.s * scale;
                let t = mm(1.2);
                let tri: Vec<Pos2> = [vec2(0.0, -t), vec2(t, t * 0.75), vec2(-t, t * 0.75)].iter().map(|v| tip_c + rotate(*v, q)).collect();
                painter.add(egui::Shape::convex_polygon(tri, pal.dpad_arrow, Stroke::NONE));
                let h = Hit::Poly(pts);
                glow(&painter, Element::Button(b), &h);
                hits.push((Element::Button(b), h));
            }
        }
        Dpad::Cross { len, half_w } => {
            let arm = mm(half_w);
            let l = mm(len);
            let v = Rect::from_center_size(dc, vec2(arm * 2.0, l * 2.0));
            let h = Rect::from_center_size(dc, vec2(l * 2.0, arm * 2.0));
            for r in [v, h] {
                painter.rect_filled(r.translate(vec2(0.0, mm(0.6))), Rounding::same(mm(1.4)), Color32::from_black_alpha(60));
            }
            for r in [v, h] {
                painter.rect_filled(r, Rounding::same(mm(1.4)), pal.dpad);
            }
            for (b, q) in dirs {
                let off = rotate(vec2(0.0, -1.0), q);
                let centre = dc + off * (l - arm);
                let hr = Rect::from_center_size(centre, Vec2::splat(arm * 2.0));
                if pal.dpad_arrow != pal.dpad {
                    let tip = dc + off * (l - arm * 0.8);
                    let t = mm(1.1);
                    let tri: Vec<Pos2> = [vec2(0.0, -t), vec2(t, t * 0.75), vec2(-t, t * 0.75)].iter().map(|v| tip + rotate(*v, q)).collect();
                    painter.add(egui::Shape::convex_polygon(tri, pal.dpad_arrow, Stroke::NONE));
                }
                let hh = Hit::Rect(hr, mm(1.4));
                glow(&painter, Element::Button(b), &hh);
                hits.push((Element::Button(b), hh));
            }
        }
    }

    // Face buttons.
    let fc = at(lay.face.0, lay.face.1);
    if lay.face_well > 0.0 {
        painter.circle_filled(fc, mm(lay.face_well), pal.well);
    }
    let fr_px = mm(lay.face_r);
    let g = lay.face_gap;
    for (b, dx, dy) in [(Btn::Y, 0.0, -g), (Btn::X, -g, 0.0), (Btn::B, g, 0.0), (Btn::A, 0.0, g)] {
        let c = at(lay.face.0 + dx, lay.face.1 + dy);
        painter.circle_filled(c + vec2(0.0, mm(0.5)), fr_px, Color32::from_black_alpha(70));
        painter.circle_filled(c, fr_px, pal.btn);
        if lay.face_style == Face::PsLight {
            painter.circle_stroke(c, fr_px, Stroke::new(mm(0.35).max(1.0), pal.btn_edge));
        }
        let col = symbol_colour(kind, b, &pal);
        match lay.face_style {
            Face::PsLight | Face::PsColour => draw_ps_symbol(&painter, b, c, fr_px, col),
            Face::Xbox | Face::Nintendo => {
                painter.text(c, Align2::CENTER_CENTER, kind.label(b), FontId::new((fr_px * 1.15).max(7.0), semibold()), col);
            }
        }
        let h = Hit::Circle(c, fr_px);
        glow(&painter, Element::Button(b), &h);
        hits.push((Element::Button(b), h));
    }

    // Small buttons.
    let glyph_st = Stroke::new(mm(0.35).max(1.0), pal.symbol);
    for (b, shape, glyph) in &lay.smalls {
        let h = match *shape {
            Small::Pill(x, y, len, w, vertical) => {
                let r = if vertical { Rect::from_center_size(at(x, y), vec2(mm(w), mm(len))) } else { Rect::from_center_size(at(x, y), vec2(mm(len), mm(w))) };
                let round = Rounding::same(mm(w / 2.0));
                painter.rect_filled(r.translate(vec2(0.0, mm(0.4))), round, Color32::from_black_alpha(60));
                painter.rect_filled(r, round, pal.small);
                painter.rect_stroke(r, round, Stroke::new(mm(0.3).max(1.0), pal.small_edge));
                Hit::Rect(r, mm(w / 2.0))
            }
            Small::Circle(x, y, r) => {
                let c = at(x, y);
                let rad = mm(r);
                painter.circle_filled(c + vec2(0.0, mm(0.4)), rad, Color32::from_black_alpha(60));
                painter.circle_filled(c, rad, pal.small);
                let k = rad * 0.45;
                match glyph {
                    Glyph::Menu => {
                        for dy in [-0.7, 0.0, 0.7] {
                            painter.line_segment([c + vec2(-k, k * dy), c + vec2(k, k * dy)], glyph_st);
                        }
                    }
                    Glyph::View => {
                        let r1 = Rect::from_center_size(c + vec2(-k * 0.25, -k * 0.25), Vec2::splat(k * 1.2));
                        painter.rect_stroke(r1, Rounding::same(1.0), glyph_st);
                        painter.rect_stroke(r1.translate(Vec2::splat(k * 0.5)), Rounding::same(1.0), glyph_st);
                    }
                    Glyph::Minus => {
                        painter.line_segment([c + vec2(-k, 0.0), c + vec2(k, 0.0)], glyph_st);
                    }
                    Glyph::Plus => {
                        painter.line_segment([c + vec2(-k, 0.0), c + vec2(k, 0.0)], glyph_st);
                        painter.line_segment([c + vec2(0.0, -k), c + vec2(0.0, k)], glyph_st);
                    }
                    _ => {}
                }
                Hit::Circle(c, rad)
            }
            Small::Square(x, y, s) => {
                let r = Rect::from_center_size(at(x, y), Vec2::splat(mm(s)));
                painter.rect_filled(r.translate(vec2(0.0, mm(0.4))), Rounding::same(mm(0.9)), Color32::from_black_alpha(60));
                painter.rect_filled(r, Rounding::same(mm(0.9)), pal.small);
                if *glyph == Glyph::Ring {
                    painter.circle_stroke(r.center(), mm(s * 0.24), glyph_st);
                }
                Hit::Rect(r, mm(0.9))
            }
        };
        glow(&painter, Element::Button(*b), &h);
        hits.push((Element::Button(*b), h));
    }
    {
        let (x, y, r) = lay.guide;
        let c = at(x, y);
        let rad = mm(r);
        painter.circle_filled(c + vec2(0.0, mm(0.4)), rad, Color32::from_black_alpha(60));
        painter.circle_filled(c, rad, pal.guide);
        let st = Stroke::new(mm(0.5).max(1.0), pal.guide_mark);
        match kind {
            ControllerKind::Xbox => {
                let k = rad * 0.42;
                painter.line_segment([c + vec2(-k, -k), c + vec2(k, k)], Stroke::new(mm(1.1), pal.guide_mark));
                painter.line_segment([c + vec2(-k, k), c + vec2(k, -k)], Stroke::new(mm(1.1), pal.guide_mark));
            }
            ControllerKind::Nintendo => {
                painter.circle_stroke(c, rad * 0.5, st);
                let _ = Glyph::Home;
            }
            _ => {
                painter.circle_stroke(c, rad * 0.55, st);
            }
        }
        let h = Hit::Circle(c, rad);
        glow(&painter, Element::Button(Btn::Guide), &h);
        hits.push((Element::Button(Btn::Guide), h));
    }

    // Thumbsticks.
    for (side, (x, y), click) in [(Side::Left, lay.ls, Btn::LStick), (Side::Right, lay.rs, Btn::RStick)] {
        let c = at(x, y);
        if lay.stick_ring > 0.0 {
            painter.circle_filled(c, mm(lay.stick_ring), pal.stick_ring);
        }
        let well = mm(lay.stick_well);
        painter.circle_filled(c, well, pal.stick_well);
        let [sx, sy] = if opts.move_sticks { snap.sticks[side.idx()] } else { [0.0, 0.0] };
        let travel = mm((lay.stick_well - lay.stick_cap).max(0.6) + 0.8);
        let cap_c = c + vec2(sx, -sy) * travel;
        let r = mm(lay.stick_cap);
        painter.circle_filled(cap_c + vec2(0.0, mm(0.6)), r, Color32::from_black_alpha(90));
        painter.circle_filled(cap_c, r, pal.cap);
        painter.circle_filled(cap_c, r * 0.74, pal.cap_inner);
        painter.circle_stroke(cap_c - vec2(0.0, 0.7), r - 1.0, Stroke::new(1.0_f32, Color32::from_white_alpha(18)));
        let h = Hit::Circle(c, well);
        glow(&painter, Element::Stick(side), &h);
        hits.push((Element::Stick(side), h));
        let click_level = flash(&ctx, opts.slot, Element::Button(click), if snap.buttons[click.index()] { 1.0 } else { 0.0 });
        light(&painter, &Hit::Circle(cap_c, r * 0.74), click_level, opts.glow);
    }

    // Button setup: a pulsing teal ring around the button being asked for.
    if let Some(t) = opts.target {
        if let Some((_, h)) = hits.iter().find(|(e, _)| *e == t) {
            let pulse = (ui.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5;
            let teal = |a: f32| Color32::from_rgba_unmultiplied(TEAL.r(), TEAL.g(), TEAL.b(), a as u8);
            h.ring(&painter, 2.0, Stroke::new(2.5_f32, teal(255.0)));
            h.ring(&painter, 4.0 + pulse * 5.0, Stroke::new(3.0_f32, teal(140.0 * (1.0 - pulse))));
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_sits_on_its_controller() {
        for kind in [ControllerKind::PlayStation, ControllerKind::PlayStation4, ControllerKind::Xbox, ControllerKind::Nintendo] {
            let l = layout(kind);
            let mut pts = vec![l.dpad, l.ls, l.rs, l.face, (l.face.0 + l.face_gap, l.face.1), (l.face.0, l.face.1 + l.face_gap), (l.guide.0, l.guide.1)];
            for (_, s, _) in &l.smalls {
                pts.push(match *s {
                    Small::Pill(x, y, ..) | Small::Circle(x, y, _) | Small::Square(x, y, _) => (x, y),
                });
            }
            for (x, y) in pts {
                assert!(body::inside_body(kind, x, y), "{kind:?}: ({x}, {y}) is off the body");
            }
            for (x, y) in [l.ls, l.rs] {
                for (dx, dy) in [(0.0, l.stick_well), (l.stick_well, 0.0), (-l.stick_well, 0.0)] {
                    assert!(body::inside_body(kind, x + dx, y + dy), "{kind:?}: stick at ({x},{y}) overhangs");
                }
            }
        }
    }

    #[test]
    fn layouts_are_distinct_per_model() {
        let ps = layout(ControllerKind::PlayStation);
        let xb = layout(ControllerKind::Xbox);
        assert!(ps.ls.1 > ps.dpad.1, "DualSense sticks sit below the d-pad");
        assert!(xb.ls.1 < xb.dpad.1, "Xbox left stick sits above the d-pad");
    }
}
