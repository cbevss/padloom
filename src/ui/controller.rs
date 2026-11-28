//! Controller illustration that matches the connected model (Xbox, DualSense, DualShock 4, Switch Pro).
//! Buttons are drawn as part of the controller; pressing or selecting one lights it up in place.

use super::theme::*;
use crate::mapping::{self, PadSnapshot};
use crate::model::{Btn, ControllerKind, Element, Set, Side};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2, pos2, vec2};

const DESIGN: Vec2 = Vec2::new(640.0, 380.0);

struct Xf {
    origin: Pos2,
    scale: f32,
}

impl Xf {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }
    fn s(&self, v: f32) -> f32 {
        v * self.scale
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.p(x0, y0), self.p(x1, y1))
    }
}

struct Geometry {
    left_stick: (f32, f32),
    right_stick: (f32, f32),
    dpad: (f32, f32),
    face: (f32, f32),
}

fn geometry(kind: ControllerKind) -> Geometry {
    if kind.is_playstation() {
        Geometry { left_stick: (266.0, 252.0), right_stick: (374.0, 252.0), dpad: (204.0, 172.0), face: (436.0, 172.0) }
    } else {
        Geometry { left_stick: (210.0, 168.0), right_stick: (378.0, 248.0), dpad: (262.0, 248.0), face: (430.0, 168.0) }
    }
}

/// Colors of the physical parts for each model.
struct Pal {
    btn: Color32,
    btn_edge: Color32,
    symbol: Color32,
    well: Color32,
    cap: Color32,
    cap_ring: Color32,
    trigger: Color32,
    small: Color32,
    label: Color32,
}

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn palette(kind: ControllerKind) -> Pal {
    match kind {
        ControllerKind::PlayStation => Pal {
            btn: rgb(0xF4F5F8),
            btn_edge: rgb(0xBFC3CC),
            symbol: rgb(0x7C818E),
            well: rgb(0x141519),
            cap: rgb(0x2C2E35),
            cap_ring: rgb(0x212328),
            trigger: rgb(0xD9DCE4),
            small: rgb(0xF4F5F8),
            label: rgb(0x8B91A5),
        },
        ControllerKind::PlayStation4 => Pal {
            btn: rgb(0x30323A),
            btn_edge: rgb(0x17181C),
            symbol: rgb(0xB8BCC6),
            well: rgb(0x18191D),
            cap: rgb(0x35373F),
            cap_ring: rgb(0x2A2C32),
            trigger: rgb(0x2C2E35),
            small: rgb(0x3A3C44),
            label: rgb(0x8B91A5),
        },
        ControllerKind::Xbox => Pal {
            btn: rgb(0x34363D),
            btn_edge: rgb(0x1C1D22),
            symbol: rgb(0xD5D7DD),
            well: rgb(0x1D1E23),
            cap: rgb(0x3B3D44),
            cap_ring: rgb(0x2F3137),
            trigger: rgb(0x303238),
            small: rgb(0x3E4047),
            label: rgb(0x8B91A5),
        },
        ControllerKind::Nintendo => Pal {
            btn: rgb(0x3C3E46),
            btn_edge: rgb(0x202126),
            symbol: rgb(0xD7D9DF),
            well: rgb(0x22232A),
            cap: rgb(0x3E4048),
            cap_ring: rgb(0x33353C),
            trigger: rgb(0x34363D),
            small: rgb(0x45474F),
            label: rgb(0x8B91A5),
        },
    }
}

/// Face-symbol colors where the real controller prints them in color.
fn symbol_color(kind: ControllerKind, b: Btn, pal: &Pal) -> Color32 {
    match kind {
        ControllerKind::Xbox => match b {
            Btn::A => rgb(0x5DBB63),
            Btn::B => rgb(0xE0534F),
            Btn::X => rgb(0x3D8BDB),
            Btn::Y => rgb(0xE8B931),
            _ => pal.symbol,
        },
        ControllerKind::PlayStation4 => match b {
            Btn::A => rgb(0x7FB0E6),
            Btn::B => rgb(0xE87070),
            Btn::X => rgb(0xD79AC9),
            Btn::Y => rgb(0x5CC9A0),
            _ => pal.symbol,
        },
        _ => pal.symbol,
    }
}

fn trigger_labels(kind: ControllerKind) -> [&'static str; 2] {
    match kind {
        ControllerKind::Xbox => ["LT", "RT"],
        ControllerKind::Nintendo => ["ZL", "ZR"],
        _ => ["L2", "R2"],
    }
}

#[derive(Clone)]
enum Hit {
    Circle(Pos2, f32),
    Rect(Rect, f32),
    Poly(Vec<Pos2>),
}

impl Hit {
    fn bounds(&self) -> Rect {
        match self {
            Hit::Circle(c, r) => Rect::from_center_size(*c, Vec2::splat(r * 2.0)),
            Hit::Rect(r, _) => *r,
            Hit::Poly(p) => Rect::from_points(p),
        }
    }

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

/// Lights a part: accent fill when pressed, soft accent ring when selected, faint lift on hover.
fn light(p: &egui::Painter, hit: &Hit, pressed: f32, selected: bool, hovered: bool) {
    if pressed > 0.0 {
        let a = (pressed.clamp(0.0, 1.0) * 130.0) as u8;
        hit.fill(p, Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), a));
        for (g, al) in [(2.0, 90u8), (5.0, 45), (9.0, 18)] {
            hit.ring(p, g, Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), (al as f32 * pressed) as u8)));
        }
    } else if hovered {
        hit.fill(p, Color32::from_white_alpha(22));
    }
    if selected {
        hit.ring(p, 3.0, Stroke::new(2.0_f32, ACCENT));
        hit.ring(p, 6.0, Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 60)));
    }
}

fn shaded_circle(p: &egui::Painter, c: Pos2, r: f32, fill: Color32, edge: Color32) {
    p.circle_filled(c + vec2(0.0, r * 0.08 + 0.6), r, Color32::from_black_alpha(70));
    p.circle_filled(c, r, fill);
    p.circle_stroke(c, r, Stroke::new(1.0_f32, edge));
    p.circle_stroke(c - vec2(0.0, 0.6), r - 1.4, Stroke::new(1.0_f32, Color32::from_white_alpha(28)));
}

fn draw_ps_symbol(p: &egui::Painter, b: Btn, c: Pos2, r: f32, col: Color32) {
    let st = Stroke::new((r * 0.13).max(1.2), col);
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

fn rotate(v: Vec2, quarter_turns: u8) -> Vec2 {
    match quarter_turns % 4 {
        0 => v,
        1 => vec2(-v.y, v.x),
        2 => vec2(-v.x, -v.y),
        _ => vec2(v.y, -v.x),
    }
}

/// True when an element is being pressed/moved on the controller right now.
pub fn element_active(set: &Set, snap: &PadSnapshot, e: Element) -> f32 {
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
            if v >= set.triggers[s.idx()].threshold { 1.0 } else { v * 0.6 }
        }
        Element::Stick(s) => {
            let c = &set.sticks[s.idx()];
            let [x, y] = snap.sticks[s.idx()];
            let (_, _, n) = mapping::radial(x, y, c.deadzone.max(0.12), c.outer);
            if n > 0.0 { 1.0 } else { 0.0 }
        }
    }
}

pub fn show(ui: &mut egui::Ui, set: &Set, snap: Option<&PadSnapshot>, selected: &mut Element, kind: ControllerKind) {
    let avail = ui.available_width();
    let scale = (avail / DESIGN.x).clamp(0.55, 1.35);
    let size = DESIGN * scale;
    let (rect, _) = ui.allocate_exact_size(vec2(avail, size.y), Sense::hover());
    let xf = Xf { origin: pos2(rect.center().x - size.x / 2.0, rect.top()), scale };
    let pad = super::body::PAD;
    let painter = ui.painter_at(rect.expand(xf.s(pad)));
    let snap = snap.copied().unwrap_or_default();
    let geo = geometry(kind);
    let pal = palette(kind);
    let id_base = ui.id().with("pad");

    let mut hits: Vec<(Element, Hit)> = Vec::new();
    let pointer = ui.ctx().pointer_hover_pos();
    let hovered_el = |hits: &Vec<(Element, Hit)>| -> Option<Element> {
        let pos = pointer?;
        if !rect.contains(pos) {
            return None;
        }
        hits.iter().rev().find(|(_, h)| match h {
            Hit::Circle(c, r) => c.distance(pos) <= *r + 2.0,
            Hit::Rect(r, _) => r.expand(2.0).contains(pos),
            Hit::Poly(p) => Rect::from_points(p).expand(2.0).contains(pos),
        }).map(|(e, _)| *e)
    };

    // Triggers and bumpers sit behind the body's top edge.
    let [lt, rt] = trigger_labels(kind);
    for (side, x0, label) in [(Side::Left, 176.0, lt), (Side::Right, 396.0, rt)] {
        let r = xf.rect(x0, 54.0, x0 + 68.0, 110.0);
        let rr = xf.s(20.0);
        painter.rect_filled(r.translate(vec2(0.0, 1.5)), Rounding::same(rr), Color32::from_black_alpha(80));
        painter.rect_filled(r, Rounding::same(rr), pal.trigger);
        painter.rect_stroke(r, Rounding::same(rr), Stroke::new(1.0_f32, pal.btn_edge));
        painter.text(xf.p(x0 + 34.0, 42.0), Align2::CENTER_CENTER, label, FontId::new(xf.s(12.0).max(9.0), semibold()), pal.label);
        hits.push((Element::Trigger(side), Hit::Rect(r, rr)));
    }
    for (b, x0) in [(Btn::LB, 152.0), (Btn::RB, 376.0)] {
        let r = xf.rect(x0, 84.0, x0 + 112.0, 112.0);
        let rr = xf.s(13.0);
        painter.rect_filled(r.translate(vec2(0.0, 1.5)), Rounding::same(rr), Color32::from_black_alpha(80));
        painter.rect_filled(r, Rounding::same(rr), pal.trigger);
        painter.rect_stroke(r, Rounding::same(rr), Stroke::new(1.0_f32, pal.btn_edge));
        hits.push((Element::Button(b), Hit::Rect(r, rr)));
    }
    // Light the back parts now, before the body covers their lower half.
    let hov = hovered_el(&hits);
    for (e, h) in hits.clone() {
        light(&painter, &h, element_active(set, &snap, e), *selected == e, hov == Some(e));
    }
    let back_hits = hits.len();

    // Body.
    let tex = super::body::texture(ui.ctx(), kind, scale);
    let body_rect = Rect::from_min_max(xf.p(-pad, -pad), xf.p(DESIGN.x + pad, DESIGN.y + pad));
    painter.image(tex.id(), body_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);

    let bar = rgb(0x3D7BFF);
    match kind {
        ControllerKind::PlayStation => {
            for (a, b) in [((257.0, 106.0), (255.0, 174.0)), ((383.0, 106.0), (385.0, 174.0))] {
                for (w, al) in [(9.0, 30u8), (5.0, 70), (2.6, 255)] {
                    painter.line_segment([xf.p(a.0, a.1), xf.p(b.0, b.1)], Stroke::new(xf.s(w), Color32::from_rgba_unmultiplied(bar.r(), bar.g(), bar.b(), al)));
                }
            }
            // Speaker grille.
            for row in 0..3 {
                for col in 0..(7 - row % 2) {
                    let x = 302.0 + col as f32 * 6.0 + (row % 2) as f32 * 3.0;
                    painter.circle_filled(xf.p(x, 192.0 + row as f32 * 5.0), xf.s(1.3), rgb(0x4A4D57));
                }
            }
        }
        ControllerKind::PlayStation4 => {
            for (w, al) in [(8.0, 30u8), (4.0, 255)] {
                painter.line_segment([xf.p(276.0, 101.0), xf.p(364.0, 101.0)], Stroke::new(xf.s(w), Color32::from_rgba_unmultiplied(bar.r(), bar.g(), bar.b(), al)));
            }
        }
        _ => {}
    }
    if kind.has_touchpad() {
        let tr = if kind == ControllerKind::PlayStation { xf.rect(262.0, 102.0, 378.0, 178.0) } else { xf.rect(264.0, 104.0, 376.0, 176.0) };
        hits.push((Element::Button(Btn::Touchpad), Hit::Rect(tr, xf.s(12.0))));
    }

    // D-pad.
    let dc = xf.p(geo.dpad.0, geo.dpad.1);
    let dirs = [(Btn::DUp, 0u8), (Btn::DRight, 1), (Btn::DDown, 2), (Btn::DLeft, 3)];
    if kind.is_playstation() {
        for (b, q) in dirs {
            let base = [vec2(-12.0, -42.0), vec2(12.0, -42.0), vec2(12.0, -21.0), vec2(0.0, -10.0), vec2(-12.0, -21.0)];
            let pts: Vec<Pos2> = base.iter().map(|v| dc + rotate(*v, q) * xf.scale).collect();
            let shadow: Vec<Pos2> = pts.iter().map(|q| *q + vec2(0.0, 1.2)).collect();
            painter.add(egui::Shape::convex_polygon(shadow, Color32::from_black_alpha(60), Stroke::new(xf.s(4.0), Color32::from_black_alpha(60))));
            painter.add(egui::Shape::convex_polygon(pts.clone(), pal.btn, Stroke::new(xf.s(4.0), pal.btn)));
            let tip = dc + rotate(vec2(0.0, -31.0), q) * xf.scale;
            let t = xf.s(4.5);
            let tri: Vec<Pos2> = [vec2(0.0, -t), vec2(t, t * 0.7), vec2(-t, t * 0.7)].iter().map(|v| tip + rotate(*v, q)).collect();
            painter.add(egui::Shape::convex_polygon(tri, pal.symbol, Stroke::NONE));
            hits.push((Element::Button(b), Hit::Poly(pts)));
        }
    } else {
        painter.circle_filled(dc, xf.s(46.0), pal.well);
        let arm = xf.s(17.0);
        let len = xf.s(40.0);
        let v = Rect::from_center_size(dc, vec2(arm * 2.0, len * 2.0));
        let h = Rect::from_center_size(dc, vec2(len * 2.0, arm * 2.0));
        for r in [v, h] {
            painter.rect_filled(r.translate(vec2(0.0, 1.2)), Rounding::same(xf.s(6.0)), Color32::from_black_alpha(70));
        }
        for r in [v, h] {
            painter.rect_filled(r, Rounding::same(xf.s(6.0)), pal.btn);
        }
        for (b, q) in dirs {
            let off = rotate(vec2(0.0, -1.0), q);
            let center = dc + off * xf.s(25.0);
            let hr = Rect::from_center_size(center, if q % 2 == 0 { vec2(arm * 2.0, xf.s(30.0)) } else { vec2(xf.s(30.0), arm * 2.0) });
            let t = xf.s(4.5);
            let tip = dc + off * xf.s(30.0);
            let tri: Vec<Pos2> = [vec2(0.0, -t), vec2(t, t * 0.7), vec2(-t, t * 0.7)].iter().map(|v| tip + rotate(*v, q)).collect();
            painter.add(egui::Shape::convex_polygon(tri, pal.symbol.gamma_multiply(0.7), Stroke::NONE));
            hits.push((Element::Button(b), Hit::Rect(hr, xf.s(6.0))));
        }
    }

    // Face buttons.
    let (fx, fy) = geo.face;
    let fr = xf.s(if kind.is_playstation() { 17.0 } else { 18.0 });
    for (b, dx, dy) in [(Btn::Y, 0.0, -37.0), (Btn::X, -37.0, 0.0), (Btn::B, 37.0, 0.0), (Btn::A, 0.0, 37.0)] {
        let c = xf.p(fx + dx, fy + dy);
        shaded_circle(&painter, c, fr, pal.btn, pal.btn_edge);
        let col = symbol_color(kind, b, &pal);
        if kind.is_playstation() {
            draw_ps_symbol(&painter, b, c, fr, col);
        } else {
            painter.text(c, Align2::CENTER_CENTER, kind.label(b), FontId::new(xf.s(15.0).max(9.0), semibold()), col);
        }
        hits.push((Element::Button(b), Hit::Circle(c, fr)));
    }

    // Small center buttons.
    let pill = |painter: &egui::Painter, r: Rect| {
        let rr = Rounding::same(r.width().min(r.height()) / 2.0);
        painter.rect_filled(r.translate(vec2(0.0, 1.0)), rr, Color32::from_black_alpha(70));
        painter.rect_filled(r, rr, pal.small);
        painter.rect_stroke(r, rr, Stroke::new(1.0_f32, pal.btn_edge));
    };
    let glyph = Stroke::new(xf.s(1.3).max(1.0), pal.symbol);
    let guide;
    match kind {
        ControllerKind::PlayStation | ControllerKind::PlayStation4 => {
            let (bx, w, h) = if kind == ControllerKind::PlayStation { (243.0, 11.0, 22.0) } else { (246.0, 9.0, 19.0) };
            for (b, x) in [(Btn::Back, bx), (Btn::Start, 640.0 - bx)] {
                let r = Rect::from_center_size(xf.p(x, 114.0), vec2(xf.s(w), xf.s(h)));
                pill(&painter, r);
                hits.push((Element::Button(b), Hit::Rect(r.expand(xf.s(3.0)), xf.s(6.0))));
            }
            if kind == ControllerKind::PlayStation {
                let r = Rect::from_center_size(xf.p(320.0, 238.0), vec2(xf.s(22.0), xf.s(7.0)));
                pill(&painter, r);
                painter.rect_filled(r.shrink(xf.s(2.0)), Rounding::same(xf.s(2.0)), rgb(0xE07A3A).gamma_multiply(0.35));
                hits.push((Element::Button(Btn::Misc1), Hit::Rect(r.expand(xf.s(3.0)), xf.s(5.0))));
            }
            guide = (xf.p(320.0, if kind == ControllerKind::PlayStation { 218.0 } else { 206.0 }), xf.s(10.0));
        }
        ControllerKind::Xbox => {
            for (b, x) in [(Btn::Back, 284.0), (Btn::Start, 356.0)] {
                let c = xf.p(x, 152.0);
                let r = xf.s(10.0);
                shaded_circle(&painter, c, r, pal.small, pal.btn_edge);
                if b == Btn::Start {
                    for dy in [-3.0, 0.0, 3.0] {
                        painter.line_segment([c + vec2(-xf.s(4.0), xf.s(dy)), c + vec2(xf.s(4.0), xf.s(dy))], glyph);
                    }
                } else {
                    let a = Rect::from_center_size(c + vec2(-xf.s(1.3), -xf.s(1.3)), Vec2::splat(xf.s(6.0)));
                    painter.rect_stroke(a, Rounding::same(1.0), glyph);
                    painter.rect_stroke(a.translate(Vec2::splat(xf.s(2.6))), Rounding::same(1.0), glyph);
                }
                hits.push((Element::Button(b), Hit::Circle(c, r + xf.s(2.0))));
            }
            let r = Rect::from_center_size(xf.p(320.0, 176.0), vec2(xf.s(16.0), xf.s(9.0)));
            pill(&painter, r);
            hits.push((Element::Button(Btn::Misc1), Hit::Rect(r.expand(xf.s(3.0)), xf.s(5.0))));
            guide = (xf.p(320.0, 116.0), xf.s(15.0));
        }
        ControllerKind::Nintendo => {
            for (b, x) in [(Btn::Back, 282.0), (Btn::Start, 358.0)] {
                let c = xf.p(x, 140.0);
                let r = xf.s(8.0);
                shaded_circle(&painter, c, r, pal.small, pal.btn_edge);
                painter.line_segment([c + vec2(-xf.s(4.0), 0.0), c + vec2(xf.s(4.0), 0.0)], glyph);
                if b == Btn::Start {
                    painter.line_segment([c + vec2(0.0, -xf.s(4.0)), c + vec2(0.0, xf.s(4.0))], glyph);
                }
                hits.push((Element::Button(b), Hit::Circle(c, r + xf.s(3.0))));
            }
            let r = Rect::from_center_size(xf.p(292.0, 184.0), Vec2::splat(xf.s(12.0)));
            painter.rect_filled(r, Rounding::same(xf.s(2.5)), pal.small);
            painter.circle_stroke(r.center(), xf.s(3.0), glyph);
            hits.push((Element::Button(Btn::Misc1), Hit::Rect(r.expand(xf.s(3.0)), xf.s(3.0))));
            guide = (xf.p(348.0, 184.0), xf.s(10.0));
        }
    }
    {
        let (c, r) = guide;
        shaded_circle(&painter, c, r, pal.small, pal.btn_edge);
        painter.circle_stroke(c, r * 0.48, Stroke::new(xf.s(1.6), pal.symbol));
        hits.push((Element::Button(Btn::Guide), Hit::Circle(c, r + xf.s(2.0))));
    }

    // Thumbsticks.
    for (side, (cx, cy), click) in [(Side::Left, geo.left_stick, Btn::LStick), (Side::Right, geo.right_stick, Btn::RStick)] {
        let c = xf.p(cx, cy);
        painter.circle_filled(c, xf.s(40.0), pal.well);
        painter.circle_stroke(c, xf.s(40.0), Stroke::new(1.0_f32, Color32::from_black_alpha(90)));
        let [x, y] = snap.sticks[side.idx()];
        let cap = c + vec2(x, -y) * xf.s(12.0);
        let r = xf.s(27.0);
        painter.circle_filled(cap + vec2(0.0, xf.s(2.5)), r, Color32::from_black_alpha(90));
        painter.circle_filled(cap, r, pal.cap);
        painter.circle_filled(cap, r * 0.74, pal.cap_ring);
        painter.circle_stroke(cap, r * 0.74, Stroke::new(1.0_f32, Color32::from_white_alpha(10)));
        painter.circle_stroke(cap - vec2(0.0, 0.8), r - 1.0, Stroke::new(1.0_f32, Color32::from_white_alpha(22)));
        hits.push((Element::Stick(side), Hit::Circle(c, xf.s(40.0))));
        if snap.buttons[click.index()] {
            light(&painter, &Hit::Circle(cap, r * 0.74), 1.0, false, false);
        }
    }

    // Light the front parts, then handle clicks and the tooltip.
    let hov = hovered_el(&hits);
    for (e, h) in hits.iter().skip(back_hits) {
        light(&painter, h, element_active(set, &snap, *e), *selected == *e, hov == Some(*e));
    }
    for (e, h) in &hits {
        let resp = ui.interact(h.bounds(), id_base.with(format!("{e:?}")), Sense::click());
        if resp.hovered() && hov == Some(*e) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && hov == Some(*e) {
            *selected = *e;
        }
    }
    if let (Some(e), Some(pos)) = (hov, pointer) {
        let bind = super::editor::element_summary(set, e);
        let text = if bind == "—" { format!("{}  ·  not mapped", e.label(kind)) } else { format!("{}  →  {bind}", e.label(kind)) };
        let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), TEXT);
        let r = Rect::from_min_size(pos + vec2(14.0, 14.0), galley.size() + vec2(16.0, 10.0));
        let tp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, id_base.with("tip")));
        tp.rect_filled(r, Rounding::same(6.0), Color32::from_rgb(0x25, 0x29, 0x37));
        tp.rect_stroke(r, Rounding::same(6.0), Stroke::new(1.0_f32, BORDER));
        tp.galley(r.min + vec2(8.0, 5.0), galley, TEXT);
    }
}
