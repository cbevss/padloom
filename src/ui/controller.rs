//! The controller in the Controller tab and the overlay: always one of the controller pictures
//! (the user's own, or the built-in one for that model), with pressed parts flashing inside their
//! outline and sticks that move.

use super::theme::*;
use crate::mapping::{self, PadSnapshot};
use crate::model::*;
use crate::pictures::PictureModel;
use eframe::egui::{self, Color32, Rect, Sense, vec2};

/// Size the Controller tab gives the picture (width x height).
const DESIGN: egui::Vec2 = egui::Vec2::new(640.0, 400.0);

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
    /// Colour pressed parts flash in.
    pub glow: Color32,
    /// Cache slot for flash timing ("main", "overlay", "preview").
    pub slot: &'static str,
    /// DualSense Edge picture instead of the DualSense one.
    pub edge: bool,
    /// Use the picture without its backdrop (overlay).
    pub cutout: bool,
}

impl Default for PaintOpts {
    fn default() -> Self {
        Self { target: None, move_sticks: true, glow: pal().glow, slot: "main", edge: false, cutout: false }
    }
}

/// Main-window controller: fills the available width.
pub fn show(ui: &mut egui::Ui, set: &Set, snap: Option<&PadSnapshot>, target: Option<Element>, kind: ControllerKind, edge: bool) {
    let avail = ui.available_width();
    let scale = (avail / DESIGN.x).clamp(0.55, 1.35);
    let (rect, _) = ui.allocate_exact_size(vec2(avail, DESIGN.y * scale), Sense::hover());
    let snap = snap.copied().unwrap_or_default();
    // In the light theme, drop the picture's dark backdrop so it sits on the page.
    paint(ui, rect, Some(set), &snap, kind, &PaintOpts { target, edge, cutout: pal().light, ..Default::default() });
}

/// Draws the controller picture fitted into `rect`.
pub fn paint(ui: &egui::Ui, rect: Rect, set: Option<&Set>, snap: &PadSnapshot, kind: ControllerKind, opts: &PaintOpts) {
    super::picture::paint(ui, rect, set, snap, PictureModel::from_kind(kind, opts.edge), opts);
}

/// Says when a part was pressed, for a picture of a moment that has been.
pub fn flash_since(ctx: &egui::Context, slot: &str, e: Element, at: f64) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("flash", slot, e)), at));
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
