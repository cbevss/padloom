//! Custom controller designs: a colour tint and layers (your name, shapes, pictures) drawn over
//! the controller picture, in the app and on the overlay. Everything is placed as a fraction of
//! the picture, so a design looks the same at any size.

use crate::pictures::PictureModel;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

/// What a layer draws.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LayerKind {
    #[default]
    Text,
    Rect,
    Ellipse,
    Line,
    Image,
}

impl LayerKind {
    pub fn label(self) -> &'static str {
        match self {
            LayerKind::Text => "Text",
            LayerKind::Rect => "Rectangle",
            LayerKind::Ellipse => "Circle",
            LayerKind::Line => "Line",
            LayerKind::Image => "Picture",
        }
    }
}

/// How text in more than one colour is coloured.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TextPaint {
    /// The colours run across the whole text in any direction.
    #[default]
    Bands,
    /// Each letter takes the next colour.
    Letters,
}

/// The most colours one piece of text can have.
pub const MAX_COLOURS: usize = 8;

/// Where one colour gives way to the next along the text, from 0 to 1: `n` colours meeting at
/// hard edges, or blending from one into the next.
pub fn colour_cuts(n: usize, soft: bool) -> Vec<f32> {
    let parts = if soft { n.saturating_sub(1) } else { n };
    (1..parts).map(|k| k as f32 / parts as f32).collect()
}

/// The colour at `t` (0 to 1) along the text.
pub fn colour_at(colours: &[[u8; 4]], t: f32, soft: bool) -> [u8; 4] {
    let n = colours.len();
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    match n {
        0 => [255; 4],
        1 => colours[0],
        _ if soft => {
            let x = t * (n - 1) as f32;
            let i = (x.floor() as usize).min(n - 2);
            let f = x - i as f32;
            std::array::from_fn(|c| (colours[i][c] as f32 + (colours[i + 1][c] as f32 - colours[i][c] as f32) * f).round() as u8)
        }
        _ => colours[((t * n as f32) as usize).min(n - 1)],
    }
}

/// One thing drawn on the controller.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Layer {
    pub kind: LayerKind,
    pub text: String,
    pub bold: bool,
    /// The font, by the name Windows lists it under. Empty is Padloom's own.
    pub font: String,
    /// More colours after `colour`, for text in more than one, and how they are laid on.
    pub colours: Vec<[u8; 4]>,
    pub paint: TextPaint,
    /// The direction the colours run across the text: degrees clockwise from left-to-right.
    pub paint_angle: f32,
    /// Whether the colours blend into each other or meet at hard edges.
    pub paint_soft: bool,
    /// The picture file, for a picture layer.
    pub image: String,
    /// Its centre: across as a fraction of the picture's width, down as a fraction of its height.
    pub pos: [f32; 2],
    /// Width and height as fractions of the picture's height (so shapes keep their proportions).
    /// Text only uses the height: the height of its letters.
    pub size: [f32; 2],
    /// Turned clockwise, in degrees.
    pub rot: f32,
    /// Red, green, blue and opacity.
    pub colour: [u8; 4],
    pub outline: [u8; 4],
    /// Outline thickness as a fraction of the picture's height. 0 is none.
    pub outline_w: f32,
    /// How round a rectangle's corners are, 0 to 1.
    pub round: f32,
    pub hidden: bool,
}

impl Default for Layer {
    fn default() -> Self {
        Self { kind: LayerKind::Text, text: String::new(), bold: true, font: String::new(), colours: Vec::new(), paint: TextPaint::Bands, paint_angle: 0.0, paint_soft: false, image: String::new(), pos: [0.5, 0.5], size: [0.2, 0.07], rot: 0.0, colour: [255, 255, 255, 255], outline: [0, 0, 0, 255], outline_w: 0.0, round: 0.0, hidden: false }
    }
}

impl Layer {
    pub fn text(text: &str, pos: [f32; 2], height: f32, colour: [u8; 4]) -> Self {
        Self { text: text.into(), pos, size: [0.2, height], colour, ..Default::default() }
    }

    pub fn shape(kind: LayerKind, pos: [f32; 2], size: [f32; 2], colour: [u8; 4]) -> Self {
        Self { kind, pos, size, colour, ..Default::default() }
    }

    /// Every colour of the text, the first one first.
    pub fn all_colours(&self) -> Vec<[u8; 4]> {
        std::iter::once(self.colour).chain(self.colours.iter().copied()).collect()
    }

    /// What the layers list calls it.
    pub fn title(&self) -> String {
        match self.kind {
            LayerKind::Text if !self.text.trim().is_empty() => self.text.chars().take(18).collect(),
            LayerKind::Image if !self.image.is_empty() => self.image.rsplit(['\\', '/']).next().unwrap_or("Picture").chars().take(18).collect(),
            k => k.label().to_string(),
        }
    }

    /// Keeps every number somewhere sensible, whatever a file or a slip of the hand put there.
    pub fn tidy(&mut self) {
        let fix = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        self.pos = [fix(self.pos[0], -0.2, 1.2, 0.5), fix(self.pos[1], -0.2, 1.2, 0.5)];
        self.size = [fix(self.size[0], 0.004, 2.0, 0.2), fix(self.size[1], 0.004, 2.0, 0.07)];
        self.rot = if self.rot.is_finite() { self.rot.rem_euclid(360.0) } else { 0.0 };
        self.outline_w = fix(self.outline_w, 0.0, 0.05, 0.0);
        self.round = fix(self.round, 0.0, 1.0, 0.0);
        self.paint_angle = if self.paint_angle.is_finite() { self.paint_angle.rem_euclid(360.0) } else { 0.0 };
        self.colours.truncate(MAX_COLOURS - 1);
    }
}

/// A whole design.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct PadDesign {
    pub name: String,
    /// The colour the controller is tinted with, and how strongly (0 is not at all).
    pub tint: [u8; 3],
    pub tint_strength: f32,
    /// A built-in skin wrapped over the controller (one of `SKINS`), or empty for none.
    pub skin: String,
    pub layers: Vec<Layer>,
}

impl Default for PadDesign {
    fn default() -> Self {
        Self { name: "My design".into(), tint: [255, 255, 255], tint_strength: 0.0, skin: String::new(), layers: Vec::new() }
    }
}

/// The built-in skins, by the name saved in a design.
pub const SKINS: [&str; 4] = ["Undertow", "Gilt", "Apex", "Ion"];

/// A built-in skin's artwork for one controller: a see-through picture the same size as that
/// controller's own, so it lies exactly over it. None for a name that isn't a skin.
pub fn skin_bytes(skin: &str, model: PictureModel) -> Option<&'static [u8]> {
    macro_rules! skin {
        ($dir:literal) => {
            match model {
                PictureModel::DualSense => include_bytes!(concat!("../assets/skins/", $dir, "/dualsense.png")).as_slice(),
                PictureModel::DualSenseEdge => include_bytes!(concat!("../assets/skins/", $dir, "/dualsense-edge.png")).as_slice(),
                PictureModel::DualShock4 => include_bytes!(concat!("../assets/skins/", $dir, "/dualshock4.png")).as_slice(),
                PictureModel::Xbox | PictureModel::SwitchPro => include_bytes!(concat!("../assets/skins/", $dir, "/xbox.png")).as_slice(),
                // A skin is drawn to one controller's outline; these two have none yet.
                PictureModel::EightBitDo2C | PictureModel::GameSirCyclone2 => return None,
            }
        };
    }
    Some(match skin {
        "Undertow" => skin!("undertow"),
        "Gilt" => skin!("gilt"),
        "Apex" => skin!("apex"),
        "Ion" => skin!("ion"),
        _ => return None,
    })
}

/// The most layers a design can have, so a broken file can't slow the overlay down.
pub const MAX_LAYERS: usize = 64;

impl PadDesign {
    /// Nothing to draw: the controller looks as it always does.
    pub fn is_blank(&self) -> bool {
        self.tint_strength <= 0.0 && skin_bytes(&self.skin, PictureModel::Xbox).is_none() && self.layers.iter().all(|l| l.hidden)
    }

    pub fn tidy(&mut self) {
        self.tint_strength = if self.tint_strength.is_finite() { self.tint_strength.clamp(0.0, 1.0) } else { 0.0 };
        self.layers.truncate(MAX_LAYERS);
        self.layers.iter_mut().for_each(Layer::tidy);
    }

    /// The colour the controller picture is multiplied by: white at no strength, the tint at full.
    pub fn tint_rgb(&self) -> [u8; 3] {
        let s = self.tint_strength.clamp(0.0, 1.0);
        self.tint.map(|c| (255.0 + (c as f32 - 255.0) * s).round() as u8)
    }

    /// Moves layer `i` one step up (drawn later, so on top) or down. Returns where it is now.
    pub fn shift(&mut self, i: usize, up: bool) -> usize {
        let j = if up { i + 1 } else { i.wrapping_sub(1) };
        if i < self.layers.len() && j < self.layers.len() {
            self.layers.swap(i, j);
            j
        } else {
            i
        }
    }
}

/// Turns a point about the origin, clockwise on screen, by `deg` degrees.
pub fn turn(v: [f32; 2], deg: f32) -> [f32; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// Whether `point` is inside a box centred on `centre` with half-sizes `half`, turned by `deg`.
pub fn hit(centre: [f32; 2], half: [f32; 2], deg: f32, point: [f32; 2]) -> bool {
    let local = turn([point[0] - centre[0], point[1] - centre[1]], -deg);
    local[0].abs() <= half[0] && local[1].abs() <= half[1]
}

static ACTIVE: RwLock<Option<Arc<PadDesign>>> = RwLock::new(None);

/// The design to draw on controller pictures now, if one is on.
pub fn active() -> Option<Arc<PadDesign>> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Says which design to draw (None, or a blank one, for the plain controller). Cheap to call
/// every frame: nothing is copied unless the design has changed.
pub fn set_active(design: Option<&PadDesign>) {
    let design = design.filter(|d| !d.is_blank());
    let same = match (&*ACTIVE.read().unwrap_or_else(|e| e.into_inner()), design) {
        (None, None) => true,
        (Some(a), Some(b)) => **a == *b,
        _ => false,
    };
    if !same {
        *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = design.map(|d| Arc::new(d.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designs_are_saved_and_come_back() {
        let d = PadDesign {
            name: "Mine".into(),
            tint: [150, 110, 255],
            tint_strength: 0.5,
            skin: "Gilt".into(),
            layers: vec![Layer { outline_w: 0.006, rot: 12.0, ..Layer::text("Cbevs", [0.5, 0.2], 0.07, [255, 255, 255, 255]) }, Layer { round: 0.4, ..Layer::shape(LayerKind::Rect, [0.4, 0.6], [0.3, 0.1], [10, 12, 18, 200]) }],
        };
        let back: PadDesign = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back, d);
        // A file from an older or a newer version still loads.
        let d: PadDesign = serde_json::from_str(r#"{"layers":[{"text":"hi","extra":1}],"later":true}"#).unwrap();
        assert_eq!((d.layers.len(), d.layers[0].text.as_str(), d.layers[0].colour), (1, "hi", [255, 255, 255, 255]));
    }

    #[test]
    fn every_skin_fits_every_controller() {
        for skin in SKINS {
            for model in [PictureModel::Xbox, PictureModel::DualSense, PictureModel::DualSenseEdge, PictureModel::DualShock4, PictureModel::SwitchPro] {
                // The artwork is the same size as the controller picture it lies over.
                let art = image::load_from_memory(skin_bytes(skin, model).unwrap()).unwrap();
                let pad = image::load_from_memory(crate::pictures::bundled_bytes(model)).unwrap();
                assert_eq!((art.width(), art.height()), (pad.width(), pad.height()), "{skin} {model:?}");
                assert!(art.color().has_alpha(), "{skin} {model:?}");
            }
        }
        assert!(skin_bytes("", PictureModel::Xbox).is_none() && skin_bytes("Nope", PictureModel::Xbox).is_none());
        // A skin alone is a design worth drawing; a name that isn't one is not.
        assert!(!PadDesign { skin: "Apex".into(), ..Default::default() }.is_blank());
        assert!(PadDesign { skin: "Nope".into(), ..Default::default() }.is_blank());
    }

    #[test]
    fn colours_run_along_text_in_bands_or_blended() {
        let (r, g, b) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]);
        // Hard edges: three equal bands, meeting at a third and two thirds.
        assert_eq!(colour_cuts(3, false), vec![1.0 / 3.0, 2.0 / 3.0]);
        assert_eq!([0.0, 0.3, 0.4, 0.6, 0.7, 1.0].map(|t| colour_at(&[r, g, b], t, false)), [r, r, g, g, b, b]);
        // Blended: the colours sit at the ends and the middle, and mix in between.
        assert_eq!(colour_cuts(3, true), vec![0.5]);
        assert_eq!([0.0, 0.5, 1.0].map(|t| colour_at(&[r, g, b], t, true)), [r, g, b]);
        assert_eq!(colour_at(&[r, g, b], 0.25, true), [128, 128, 0, 255]);
        // One colour is that colour everywhere; nonsense is the start.
        assert!(colour_cuts(1, true).is_empty() && colour_cuts(1, false).is_empty());
        assert_eq!((colour_at(&[g], 0.7, true), colour_at(&[r, b], f32::NAN, false), colour_at(&[r, b], 9.0, false)), (g, r, b));
        // No more colours than there is room to edit, and older designs load as one colour.
        let mut l = Layer { colours: vec![r; 20], paint_angle: -90.0, ..Default::default() };
        l.tidy();
        assert_eq!((l.all_colours().len(), l.paint_angle), (MAX_COLOURS, 270.0));
        let old: Layer = serde_json::from_str(r#"{"text":"hi","colour":[1,2,3,4]}"#).unwrap();
        assert_eq!((old.all_colours(), old.font.as_str(), old.paint), (vec![[1, 2, 3, 4]], "", TextPaint::Bands));
    }

    #[test]
    fn bad_numbers_are_tidied() {
        let mut d = PadDesign { tint_strength: f32::NAN, layers: vec![Layer { pos: [f32::INFINITY, -9.0], size: [0.0, 99.0], rot: -90.0, outline_w: 3.0, round: -1.0, ..Default::default() }; 200], ..Default::default() };
        d.tidy();
        let l = &d.layers[0];
        assert_eq!((d.tint_strength, d.layers.len()), (0.0, MAX_LAYERS));
        assert_eq!((l.pos, l.size, l.rot, l.outline_w, l.round), ([0.5, -0.2], [0.004, 2.0], 270.0, 0.05, 0.0));
    }

    #[test]
    fn tint_goes_from_nothing_to_the_colour() {
        let mut d = PadDesign { tint: [200, 100, 0], ..Default::default() };
        assert_eq!(d.tint_rgb(), [255, 255, 255]);
        d.tint_strength = 1.0;
        assert_eq!(d.tint_rgb(), [200, 100, 0]);
        d.tint_strength = 0.5;
        assert_eq!(d.tint_rgb(), [228, 178, 128]);
        // Blank means nothing at all would be drawn.
        assert!(PadDesign::default().is_blank());
        assert!(PadDesign { layers: vec![Layer { hidden: true, ..Default::default() }], ..Default::default() }.is_blank());
        assert!(!d.is_blank());
    }

    #[test]
    fn clicks_find_turned_layers() {
        // A wide, flat box: a point out along its length is inside, until the box is turned upright.
        let (c, half) = ([100.0, 100.0], [50.0, 10.0]);
        assert!(hit(c, half, 0.0, [140.0, 105.0]));
        assert!(!hit(c, half, 90.0, [140.0, 105.0]));
        assert!(hit(c, half, 90.0, [105.0, 140.0]));
        assert!(!hit(c, half, 0.0, [100.0, 111.0]));
        // Turning there and back lands where it started.
        let v = turn(turn([3.0, 4.0], 37.0), -37.0);
        assert!((v[0] - 3.0).abs() < 1e-4 && (v[1] - 4.0).abs() < 1e-4);
        // A quarter turn clockwise on screen takes "right" to "down".
        let v = turn([1.0, 0.0], 90.0);
        assert!(v[0].abs() < 1e-5 && (v[1] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn layers_move_up_and_down_and_the_active_design_follows() {
        let mut d = PadDesign { layers: vec![Layer::text("a", [0.5, 0.5], 0.1, [0; 4]), Layer::text("b", [0.5, 0.5], 0.1, [0; 4])], ..Default::default() };
        assert_eq!(d.shift(0, true), 1);
        assert_eq!(d.layers[1].text, "a");
        // Already on top, or at the bottom: it stays put.
        assert_eq!((d.shift(1, true), d.shift(0, false)), (1, 0));
        set_active(Some(&d));
        assert_eq!(active().as_deref(), Some(&d));
        // A blank design, or none, is the plain controller.
        set_active(Some(&PadDesign::default()));
        assert!(active().is_none());
        set_active(None);
        assert!(active().is_none());
    }
}
