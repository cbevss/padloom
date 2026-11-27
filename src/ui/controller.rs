//! Interactive controller diagram that matches the connected controller family
//! (Xbox, PlayStation, Nintendo): live input state, mapped/selected highlighting, click to select.

use super::theme::*;
use crate::mapping::PadSnapshot;
use crate::model::{Btn, ControllerKind, Element, Set, Side, StickMode};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2, pos2, vec2};

const DESIGN: Vec2 = Vec2::new(640.0, 380.0);

const PS_CROSS: Color32 = Color32::from_rgb(0x7C, 0xB2, 0xE8);
const PS_CIRCLE: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);
const PS_SQUARE: Color32 = Color32::from_rgb(0xE3, 0x9F, 0xD6);
const PS_TRIANGLE: Color32 = Color32::from_rgb(0x40, 0xE2, 0xA0);
const NINTENDO_FACE: Color32 = Color32::from_rgb(0xC9, 0xCD, 0xD8);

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

/// Positions in design space for the parts that move between controller families.
struct Geometry {
    left_stick: (f32, f32),
    right_stick: (f32, f32),
    dpad: (f32, f32),
    face: (f32, f32),
}

fn geometry(kind: ControllerKind) -> Geometry {
    match kind {
        ControllerKind::PlayStation | ControllerKind::PlayStation4 => Geometry { left_stick: (262.0, 250.0), right_stick: (378.0, 250.0), dpad: (200.0, 172.0), face: (440.0, 172.0) },
        _ => Geometry { left_stick: (210.0, 168.0), right_stick: (378.0, 248.0), dpad: (262.0, 248.0), face: (430.0, 168.0) },
    }
}

fn face_color(kind: ControllerKind, b: Btn) -> Option<Color32> {
    match kind {
        ControllerKind::Xbox => match b {
            Btn::A => Some(FACE_A),
            Btn::B => Some(FACE_B),
            Btn::X => Some(FACE_X),
            Btn::Y => Some(FACE_Y),
            _ => None,
        },
        ControllerKind::PlayStation | ControllerKind::PlayStation4 => match b {
            Btn::A => Some(PS_CROSS),
            Btn::B => Some(PS_CIRCLE),
            Btn::X => Some(PS_SQUARE),
            Btn::Y => Some(PS_TRIANGLE),
            _ => None,
        },
        ControllerKind::Nintendo => matches!(b, Btn::A | Btn::B | Btn::X | Btn::Y).then_some(NINTENDO_FACE),
    }
}

fn is_mapped(set: &Set, e: Element) -> bool {
    match e {
        Element::Button(b) => set.button(b).is_some(),
        Element::Trigger(s) => {
            let t = &set.triggers[s.idx()];
            !t.binding.is_empty() || !t.full_binding.is_empty()
        }
        Element::Stick(s) => set.sticks[s.idx()].mode != StickMode::Off,
    }
}

fn bumper_labels(kind: ControllerKind) -> [&'static str; 4] {
    match kind {
        ControllerKind::Xbox => ["LT", "RT", "LB", "RB"],
        ControllerKind::PlayStation | ControllerKind::PlayStation4 => ["L2", "R2", "L1", "R1"],
        ControllerKind::Nintendo => ["ZL", "ZR", "L", "R"],
    }
}

fn draw_ps_symbol(p: &egui::Painter, b: Btn, c: Pos2, r: f32, col: Color32) {
    let st = Stroke::new((r * 0.16).max(1.2), col);
    let k = r * 0.48;
    match b {
        Btn::A => {
            p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], st);
            p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], st);
        }
        Btn::B => {
            p.circle_stroke(c, k * 1.05, st);
        }
        Btn::X => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::splat(k * 1.9)), Rounding::same(1.0), st);
        }
        Btn::Y => {
            let pts = vec![c + vec2(0.0, -k * 1.15), c + vec2(k * 1.1, k * 0.8), c + vec2(-k * 1.1, k * 0.8)];
            p.add(egui::Shape::closed_line(pts, st));
        }
        _ => {}
    }
}

pub fn show(ui: &mut egui::Ui, set: &Set, snap: Option<&PadSnapshot>, selected: &mut Element, kind: ControllerKind) {
    let avail = ui.available_width();
    let scale = (avail / DESIGN.x).clamp(0.55, 1.35);
    let size = DESIGN * scale;
    let (rect, _) = ui.allocate_exact_size(vec2(avail, size.y), Sense::hover());
    let xf = Xf { origin: pos2(rect.center().x - size.x / 2.0, rect.top()), scale };
    let painter = ui.painter_at(rect.expand(4.0));
    let snap = snap.copied().unwrap_or_default();
    let geo = geometry(kind);

    let tex = super::body::texture(ui.ctx(), kind, scale);
    let pad = super::body::PAD;
    let body_rect = Rect::from_min_max(xf.p(-pad, -pad), xf.p(DESIGN.x + pad, DESIGN.y + pad));
    let wide_painter = ui.painter_at(rect.expand(xf.s(pad)));
    wide_painter.image(tex.id(), body_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    let bar = super::body::light_bar_color();
    match kind {
        ControllerKind::PlayStation => {
            for x in [254.0, 386.0] {
                painter.line_segment([xf.p(x, 112.0), xf.p(x, 170.0)], Stroke::new(xf.s(3.0), bar.gamma_multiply(0.85)));
            }
        }
        ControllerKind::PlayStation4 => {
            painter.rect_filled(xf.rect(272.0, 96.0, 368.0, 100.0), Rounding::same(xf.s(2.0)), bar.gamma_multiply(0.9));
        }
        _ => {}
    }

    let mut hovered: Option<Element> = None;
    let mut clicked: Option<Element> = None;
    let id_base = ui.id().with("pad");
    let mut hit = |ui: &egui::Ui, r: Rect, e: Element| {
        let resp = ui.interact(r, id_base.with(format!("{e:?}")), Sense::click());
        if resp.hovered() {
            hovered = Some(e);
        }
        if resp.clicked() {
            clicked = Some(e);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    };

    let state_colors = |e: Element, pressed: bool, tint: Option<Color32>| -> (Color32, Stroke) {
        let mapped = is_mapped(set, e);
        let base = tint.map(|c| lerp_color(ELEMENT, c, 0.16)).unwrap_or(ELEMENT);
        let fill = if pressed { tint.unwrap_or(ACCENT) } else { base };
        let stroke = if *selected == e {
            Stroke::new(2.5_f32, ACCENT)
        } else if mapped {
            Stroke::new(1.5_f32, lerp_color(BORDER, tint.unwrap_or(ACCENT), 0.55))
        } else {
            Stroke::new(1.0_f32, Color32::from_rgb(0x34, 0x3A, 0x4C))
        };
        (fill, stroke)
    };
    let label_font = |sz: f32| FontId::new(xf.s(sz).max(9.0), semibold());
    let labels = bumper_labels(kind);

    // Triggers.
    for (side, x0, label) in [(Side::Left, 170.0, labels[0]), (Side::Right, 390.0, labels[1])] {
        let r = xf.rect(x0, 12.0, x0 + 80.0, 52.0);
        let v = snap.triggers[side.idx()].clamp(0.0, 1.0);
        let e = Element::Trigger(side);
        let (fill, stroke) = state_colors(e, false, None);
        let rr = Rounding { nw: xf.s(14.0), ne: xf.s(14.0), sw: xf.s(6.0), se: xf.s(6.0) };
        painter.rect_filled(r, rr, fill);
        if v > 0.01 {
            let fr = Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * v), r.max);
            painter.rect_filled(fr, rr, lerp_color(ACCENT_DIM, ACCENT, v));
        }
        painter.rect_stroke(r, rr, stroke);
        painter.text(r.center(), Align2::CENTER_CENTER, label, label_font(13.0), TEXT);
        hit(ui, r, e);
    }

    // Bumpers.
    for (b, x0, label) in [(Btn::LB, 150.0, labels[2]), (Btn::RB, 370.0, labels[3])] {
        let r = xf.rect(x0, 62.0, x0 + 120.0, 88.0);
        let e = Element::Button(b);
        let (fill, stroke) = state_colors(e, snap.buttons[b.index()], None);
        painter.rect_filled(r, Rounding::same(xf.s(12.0)), fill);
        painter.rect_stroke(r, Rounding::same(xf.s(12.0)), stroke);
        painter.text(r.center(), Align2::CENTER_CENTER, label, label_font(12.0), TEXT);
        if is_mapped(set, e) {
            painter.circle_filled(pos2(r.right() - xf.s(10.0), r.top() + xf.s(6.0)), xf.s(3.2), TEAL);
        }
        hit(ui, r, e);
    }

    // Sticks.
    for (side, (cx, cy), click_btn, label) in [(Side::Left, geo.left_stick, Btn::LStick, "L"), (Side::Right, geo.right_stick, Btn::RStick, "R")] {
        let c = xf.p(cx, cy);
        let e = Element::Stick(side);
        let (_, stroke) = state_colors(e, false, None);
        painter.circle_filled(c, xf.s(42.0), Color32::from_rgb(0x14, 0x17, 0x20));
        painter.circle_stroke(c, xf.s(42.0), stroke);
        let [x, y] = snap.sticks[side.idx()];
        let cap = c + vec2(x, -y) * xf.s(13.0);
        let pressed = snap.buttons[click_btn.index()];
        painter.circle_filled(cap, xf.s(27.0), if pressed { ACCENT } else { ELEMENT });
        painter.circle_stroke(cap, xf.s(27.0), Stroke::new(1.0_f32, Color32::from_rgb(0x3A, 0x40, 0x55)));
        painter.circle_stroke(cap, xf.s(19.0), Stroke::new(1.0_f32, Color32::from_white_alpha(18)));
        painter.text(cap, Align2::CENTER_CENTER, label, label_font(12.0), MUTED);
        if is_mapped(set, Element::Button(click_btn)) {
            painter.circle_filled(c + vec2(xf.s(30.0), -xf.s(30.0)), xf.s(4.0), TEAL);
        }
        hit(ui, Rect::from_center_size(c, Vec2::splat(xf.s(84.0))), e);
    }

    // D-pad.
    let dc = xf.p(geo.dpad.0, geo.dpad.1);
    let arm = xf.s(28.0);
    painter.circle_filled(dc, xf.s(46.0), Color32::from_rgb(0x17, 0x1A, 0x23));
    for (b, off) in [(Btn::DUp, vec2(0.0, -1.0)), (Btn::DDown, vec2(0.0, 1.0)), (Btn::DLeft, vec2(-1.0, 0.0)), (Btn::DRight, vec2(1.0, 0.0))] {
        let r = Rect::from_center_size(dc + off * arm, Vec2::splat(arm));
        let e = Element::Button(b);
        let (fill, stroke) = state_colors(e, snap.buttons[b.index()], None);
        painter.rect_filled(r, Rounding::same(xf.s(6.0)), fill);
        painter.rect_stroke(r, Rounding::same(xf.s(6.0)), stroke);
        let tc = r.center();
        let t = xf.s(5.0);
        let pts = if off.y < 0.0 {
            vec![tc + vec2(0.0, -t), tc + vec2(t, t * 0.6), tc + vec2(-t, t * 0.6)]
        } else if off.y > 0.0 {
            vec![tc + vec2(0.0, t), tc + vec2(-t, -t * 0.6), tc + vec2(t, -t * 0.6)]
        } else if off.x < 0.0 {
            vec![tc + vec2(-t, 0.0), tc + vec2(t * 0.6, -t), tc + vec2(t * 0.6, t)]
        } else {
            vec![tc + vec2(t, 0.0), tc + vec2(-t * 0.6, t), tc + vec2(-t * 0.6, -t)]
        };
        painter.add(egui::Shape::convex_polygon(pts, if is_mapped(set, e) { TEAL } else { MUTED }, Stroke::NONE));
        hit(ui, r, e);
    }
    painter.rect_filled(Rect::from_center_size(dc, Vec2::splat(arm)), Rounding::same(xf.s(3.0)), ELEMENT);

    // Face buttons. Positions are fixed (bottom = A slot); labels and symbols follow the family.
    let (fx, fy) = geo.face;
    for (b, dx, dy) in [(Btn::Y, 0.0, -37.0), (Btn::X, -37.0, 0.0), (Btn::B, 37.0, 0.0), (Btn::A, 0.0, 37.0)] {
        let c = xf.p(fx + dx, fy + dy);
        let e = Element::Button(b);
        let tint = face_color(kind, b);
        let pressed = snap.buttons[b.index()];
        let (fill, stroke) = state_colors(e, pressed, tint);
        let r = xf.s(18.0);
        painter.circle_filled(c, r, fill);
        painter.circle_stroke(c, r, stroke);
        let fg = if pressed { Color32::from_rgb(0x10, 0x12, 0x18) } else { tint.unwrap_or(TEXT) };
        if kind.is_playstation() {
            draw_ps_symbol(&painter, b, c, r, fg);
        } else {
            painter.text(c, Align2::CENTER_CENTER, kind.label(b), label_font(14.0), fg);
        }
        if is_mapped(set, e) {
            painter.circle_filled(c + vec2(r * 0.78, -r * 0.78), xf.s(3.2), TEAL);
        }
        hit(ui, Rect::from_center_size(c, Vec2::splat(r * 2.1)), e);
    }

    if kind.has_touchpad() {
        let tr = xf.rect(262.0, 104.0, 378.0, 178.0);
        let e = Element::Button(Btn::Touchpad);
        let (fill, stroke) = state_colors(e, snap.buttons[Btn::Touchpad.index()], None);
        painter.rect_filled(tr, Rounding::same(xf.s(14.0)), fill);
        painter.rect_stroke(tr, Rounding::same(xf.s(14.0)), stroke);
        painter.text(tr.center(), Align2::CENTER_CENTER, "TOUCHPAD", FontId::new(xf.s(10.0).max(8.0), semibold()), FAINT);
        if is_mapped(set, e) {
            painter.circle_filled(tr.right_top() + vec2(-xf.s(10.0), xf.s(10.0)), xf.s(3.2), TEAL);
        }
        hit(ui, tr, e);
    }

    let small_glyph = Stroke::new(xf.s(1.3).max(1.0), MUTED);
    let mut pill = |ui: &egui::Ui, b: Btn, r: Rect, glyph: &dyn Fn(&egui::Painter, Pos2)| {
        let e = Element::Button(b);
        let (fill, stroke) = state_colors(e, snap.buttons[b.index()], None);
        let rr = Rounding::same(r.height().min(r.width()) / 2.0);
        painter.rect_filled(r, rr, fill);
        painter.rect_stroke(r, rr, stroke);
        glyph(&painter, r.center());
        if is_mapped(set, e) {
            painter.circle_filled(r.right_top() + vec2(-1.0, 1.0), xf.s(3.0), TEAL);
        }
        hit(ui, r.expand(xf.s(4.0)), e);
    };
    let menu_glyph = |p: &egui::Painter, c: Pos2| {
        for dy in [-3.5, 0.0, 3.5] {
            p.line_segment([c + vec2(-xf.s(5.0), xf.s(dy)), c + vec2(xf.s(5.0), xf.s(dy))], small_glyph);
        }
    };
    let view_glyph = |p: &egui::Painter, c: Pos2| {
        let a = Rect::from_center_size(c + vec2(-xf.s(1.5), -xf.s(1.5)), Vec2::splat(xf.s(7.0)));
        p.rect_stroke(a, Rounding::same(1.0), small_glyph);
        p.rect_stroke(a.translate(Vec2::splat(xf.s(3.0))), Rounding::same(1.0), small_glyph);
    };
    let none_glyph = |_: &egui::Painter, _: Pos2| {};

    let guide_center;
    match kind {
        ControllerKind::Xbox => {
            pill(ui, Btn::Back, Rect::from_center_size(xf.p(282.0, 150.0), vec2(xf.s(30.0), xf.s(18.0))), &view_glyph);
            pill(ui, Btn::Start, Rect::from_center_size(xf.p(358.0, 150.0), vec2(xf.s(30.0), xf.s(18.0))), &menu_glyph);
            pill(ui, Btn::Misc1, Rect::from_center_size(xf.p(320.0, 176.0), vec2(xf.s(22.0), xf.s(12.0))), &none_glyph);
            guide_center = xf.p(320.0, 116.0);
        }
        ControllerKind::PlayStation => {
            pill(ui, Btn::Back, Rect::from_center_size(xf.p(242.0, 116.0), vec2(xf.s(12.0), xf.s(24.0))), &none_glyph);
            pill(ui, Btn::Start, Rect::from_center_size(xf.p(398.0, 116.0), vec2(xf.s(12.0), xf.s(24.0))), &none_glyph);
            pill(ui, Btn::Misc1, Rect::from_center_size(xf.p(320.0, 222.0), vec2(xf.s(24.0), xf.s(9.0))), &none_glyph);
            guide_center = xf.p(320.0, 200.0);
        }
        ControllerKind::PlayStation4 => {
            pill(ui, Btn::Back, Rect::from_center_size(xf.p(244.0, 112.0), vec2(xf.s(10.0), xf.s(20.0))), &none_glyph);
            pill(ui, Btn::Start, Rect::from_center_size(xf.p(396.0, 112.0), vec2(xf.s(10.0), xf.s(20.0))), &none_glyph);
            guide_center = xf.p(320.0, 206.0);
        }
        ControllerKind::Nintendo => {
            let minus = |p: &egui::Painter, c: Pos2| {
                p.line_segment([c + vec2(-xf.s(5.0), 0.0), c + vec2(xf.s(5.0), 0.0)], small_glyph);
            };
            let plus = |p: &egui::Painter, c: Pos2| {
                p.line_segment([c + vec2(-xf.s(5.0), 0.0), c + vec2(xf.s(5.0), 0.0)], small_glyph);
                p.line_segment([c + vec2(0.0, -xf.s(5.0)), c + vec2(0.0, xf.s(5.0))], small_glyph);
            };
            pill(ui, Btn::Back, Rect::from_center_size(xf.p(282.0, 140.0), Vec2::splat(xf.s(18.0))), &minus);
            pill(ui, Btn::Start, Rect::from_center_size(xf.p(358.0, 140.0), Vec2::splat(xf.s(18.0))), &plus);
            pill(ui, Btn::Misc1, Rect::from_center_size(xf.p(292.0, 184.0), Vec2::splat(xf.s(14.0))), &none_glyph);
            guide_center = xf.p(348.0, 184.0);
        }
    }
    {
        let e = Element::Button(Btn::Guide);
        let r = xf.s(if kind == ControllerKind::Xbox { 16.0 } else { 12.0 });
        let (fill, stroke) = state_colors(e, snap.buttons[Btn::Guide.index()], Some(TEAL));
        painter.circle_filled(guide_center, r, fill);
        painter.circle_stroke(guide_center, r, stroke);
        painter.circle_stroke(guide_center, r * 0.45, Stroke::new(xf.s(2.0), TEAL));
        hit(ui, Rect::from_center_size(guide_center, Vec2::splat(r * 2.2)), e);
    }

    if let Some(e) = clicked {
        *selected = e;
    }
    if let Some(e) = hovered {
        if let Some(pos) = ui.ctx().pointer_hover_pos() {
            let galley = painter.layout_no_wrap(e.label(kind), FontId::proportional(12.0), TEXT);
            let r = Rect::from_min_size(pos + vec2(14.0, 14.0), galley.size() + vec2(16.0, 10.0));
            let tp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, id_base.with("tip")));
            tp.rect_filled(r, Rounding::same(6.0), Color32::from_rgb(0x25, 0x29, 0x37));
            tp.rect_stroke(r, Rounding::same(6.0), Stroke::new(1.0_f32, BORDER));
            tp.galley(r.min + vec2(8.0, 5.0), galley, TEXT);
        }
    }
}
