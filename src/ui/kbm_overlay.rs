//! Keyboard and mouse picture, drawn flat and clean like the controller pictures: grey keycaps
//! that fill with the glow colour while held, and a mouse beside them that lights the same way
//! (its wheel lights the top half when scrolled up and the bottom half when scrolled down).
//! The overlay shows it; the Keyboard & mouse page shows it too and lets you click a key to pick it.

use crate::kbm::{WHEEL_DOWN, WHEEL_UP};
use crate::keyboards::{Art, CapStyle, KeyboardLook};
use crate::mice::{Extra, Model, Pic, part};
use crate::model::KbmSize;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Rounding, Stroke, pos2, vec2};
use std::sync::{Arc, Mutex};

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

/// The mouse takes this many key units beside a five-row keyboard, when its picture can't be read.
const MOUSE_UNITS: f32 = 3.8;
/// The space between the keyboard and the mouse, in key units.
const MOUSE_GAP: f32 = 0.4;

/// How many key units the mouse takes beside a keyboard `h_units` tall: the gap, then just the
/// width of the picture in use, so nothing hangs out past the mouse.
fn mouse_units(h_units: f32) -> f32 {
    crate::mice::start();
    let pic = crate::mice::current().shown(crate::mice::design());
    match mouse_art(pic) {
        Some(art) => {
            let (w, h) = art.base.dimensions();
            // mouse_rect fills 97% of the height and at most 92% of the width.
            MOUSE_GAP + h_units * 0.97 * w as f32 / h as f32 / 0.92
        }
        None => MOUSE_UNITS * h_units / 5.0,
    }
}

/// The size the keyboard and mouse are drawn at inside a space of `avail`.
pub fn fit(avail: egui::Vec2, size: KbmSize) -> egui::Vec2 {
    let (row_w, rows_h) = extent(&keys(size));
    let h_units = rows_h.max(3.0);
    let units_w = row_w + mouse_units(h_units);
    let unit = (avail.x / units_w).min(avail.y / h_units);
    vec2(unit * units_w, unit * h_units)
}

/// How tall a keyboard picture counts as, in key units, when it stands in for the drawn keys.
const PICTURE_ROWS: f32 = 6.0;

/// The connected keyboard's own picture, when there is one and the look asks for it.
fn keyboard_picture() -> Option<(Arc<Art>, KeyboardLook)> {
    crate::keyboards::start();
    let look = crate::keyboards::look();
    crate::keyboards::art().filter(|a| a.image(look).is_some()).map(|a| (a, look))
}

/// Width and height in key units of what stands beside the mouse: the picture, or the drawn keys.
fn board_units(keys: &[Key], picture: Option<&(Arc<Art>, KeyboardLook)>) -> (f32, f32) {
    match picture.and_then(|(a, look)| a.image(*look)) {
        Some(img) => (PICTURE_ROWS * img.width() as f32 / img.height().max(1) as f32, PICTURE_ROWS),
        None => extent(keys),
    }
}

/// The same for the Keyboard & mouse page, which shows the connected keyboard's picture when
/// there is one.
pub fn aspect_page(size: KbmSize) -> f32 {
    let (w, h) = board_units(&keys(size), keyboard_picture().as_ref());
    let h = h.max(3.0);
    (w + mouse_units(h)) / h
}

/// Keys a picture's plan gives as two boxes, one on top of the other, for one keycap (a UK Enter
/// is an upside-down L): the upper and lower box of each. A number pad's Enter is the same key to
/// Windows but sits apart, so it stays a key of its own.
fn joined(keys: &[crate::keyboards::KeyRect]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, a) in keys.iter().enumerate() {
        for (j, b) in keys.iter().enumerate().skip(i + 1) {
            let taken = out.iter().any(|(t, l)| [*t, *l].contains(&i) || [*t, *l].contains(&j));
            // Stacked: one ends where the other starts, and they share some width.
            let (top, low, ti, li) = if a.y <= b.y { (a, b, i, j) } else { (b, a, j, i) };
            let stacked = (top.y + top.h - low.y).abs() < 0.02 && top.x < low.x + low.w && low.x < top.x + top.w;
            if a.vk == b.vk && !taken && stacked {
                out.push((ti, li));
            }
        }
    }
    out
}

/// Two stacked boxes as one shape: the boxes meeting exactly, and the outline around both.
fn join(top: Rect, low: Rect) -> (Rect, Rect, Vec<egui::Pos2>) {
    let mid = (top.bottom() + low.top()) / 2.0;
    // Edges that are meant to line up do, so the outline has no tiny steps.
    let snap = |a: f32, b: f32| if (a - b).abs() < 1.5 { a } else { b };
    let low = Rect::from_min_max(pos2(snap(top.left(), low.left()), mid), pos2(snap(top.right(), low.right()), low.bottom()));
    let top = Rect::from_min_max(top.min, pos2(top.right(), mid));
    let mut outline = vec![top.left_top(), top.right_top(), top.right_bottom(), low.right_top(), low.right_bottom(), low.left_bottom(), low.left_top(), top.left_bottom()];
    outline.dedup_by(|a, b| a.distance(*b) < 0.5);
    // A point halfway down a straight side is no corner.
    for i in (0..outline.len()).rev() {
        let (before, after) = (outline[(i + outline.len() - 1) % outline.len()], outline[(i + 1) % outline.len()]);
        if (before.x == outline[i].x && after.x == outline[i].x) || (before.y == outline[i].y && after.y == outline[i].y) {
            outline.remove(i);
        }
    }
    (top, low, outline)
}

/// A keyboard picture as a texture, made once for each look.
fn keyboard_tex(ctx: &egui::Context, art: &Art, look: KeyboardLook) -> Option<egui::TextureHandle> {
    type Cache = std::collections::HashMap<(String, u8), egui::TextureHandle>;
    let id = egui::Id::new("keyboard-pictures");
    let key = (art.slug.clone(), look as u8);
    if let Some(hit) = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).get(&key).cloned()) {
        return Some(hit);
    }
    let img = art.image(look)?;
    // Big enough to stay sharp, small enough for any graphics card.
    let shrunk;
    let img = if img.width().max(img.height()) > 4096 {
        shrunk = image::imageops::resize(img, img.width() * 4096 / img.width().max(img.height()), img.height() * 4096 / img.width().max(img.height()), image::imageops::FilterType::Triangle);
        &shrunk
    } else {
        img
    };
    let tex = ctx.load_texture(format!("keyboard:{}:{}", art.slug, look as u8), egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).insert(key, tex.clone()));
    Some(tex)
}

/// Width over height of a layout with its mouse, for giving it the right amount of room.
pub fn aspect(size: KbmSize) -> f32 {
    let (w, h) = extent(&keys(size));
    let h = h.max(3.0);
    (w + mouse_units(h)) / h
}


/// A lit part: a soft halo, then the colour itself.
fn lit(glow: Color32) -> Color32 {
    glow.gamma_multiply(0.92)
}

fn cap(p: &egui::Painter, r: Rect, label: &str, on: bool, glow: Color32, unit: f32, style: &CapStyle) {
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let r = r.shrink(unit * style.gap);
    let round = Rounding::same(unit * style.round);
    if on {
        p.rect_filled(r.expand(unit * 0.07), Rounding::same(unit * (style.round + 0.05)), glow.gamma_multiply(0.22));
        p.rect_filled(r, round, lit(glow));
    } else {
        p.rect_filled(r, round, rgb(style.body));
        // A sculpted cap: its raised face, set a little high like the real thing.
        if let Some(face) = style.face {
            let inner = Rect::from_min_max(r.min + vec2(unit * 0.07, unit * 0.04), r.max - vec2(unit * 0.07, unit * 0.11));
            if inner.is_positive() {
                p.rect_filled(inner, Rounding::same(unit * style.round * 0.8), rgb(face));
            }
        }
        // A hairline of light along the edge gives each key its shape without any clutter.
        p.rect_stroke(r.shrink(0.5), round, Stroke::new(1.0_f32, Color32::from_white_alpha(10)));
    }
    let ink = if on { rgb(style.lit_label) } else { rgb(style.label) };
    // Arrow keys get a drawn arrow, the same weight in every direction.
    let arrow = match label {
        "Up" => Some(vec2(0.0, -1.0)),
        "Down" => Some(vec2(0.0, 1.0)),
        "Left" => Some(vec2(-1.0, 0.0)),
        "Right" => Some(vec2(1.0, 0.0)),
        _ => None,
    };
    if let Some(d) = arrow {
        let (c, s) = (r.center(), unit * 0.13);
        let side = vec2(-d.y, d.x);
        p.add(egui::Shape::convex_polygon(vec![c + d * s, c - d * s * 0.7 + side * s, c - d * s * 0.7 - side * s], ink, Stroke::NONE));
        return;
    }
    // One size for letters and one for words, so the legends read as a set.
    let n = label.chars().count() as f32;
    let size = if n > 1.0 { (unit * 0.2).min(r.width() / (n * 0.56)) } else { unit * 0.3 };
    p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(size), ink);
}

/// A mouse picture decoded: the picture, and for every pixel which part it belongs to and how much.
struct MouseArt {
    /// Colour already multiplied by alpha, so scaling it leaves no dark fringe.
    base: image::RgbaImage,
    ids: Vec<u8>,
    cover: Vec<u8>,
    /// The mouse in its own colours, opaque and at its own size.
    skin: Option<image::RgbImage>,
}

impl MouseArt {
    fn decode(pic: &Pic) -> Option<Self> {
        let mut base = image::load_from_memory(&pic.base.open()).ok()?.to_rgba8();
        let map = image::load_from_memory(&pic.map.open()).ok()?.to_luma_alpha8();
        if base.dimensions() != map.dimensions() {
            return None;
        }
        for px in base.pixels_mut() {
            let a = px[3] as u32;
            for c in 0..3 {
                px[c] = (px[c] as u32 * a / 255) as u8;
            }
        }
        let (ids, cover) = map.pixels().map(|p| (p[0], p[1])).unzip();
        let skin = image::load_from_memory(&pic.skin.open()).ok().map(|i| i.to_rgb8());
        Some(Self { base, ids, cover, skin })
    }

    /// The part under a point given as fractions of the picture, if a part is solidly there.
    fn part_at(&self, x: f32, y: f32) -> Option<u8> {
        let (w, h) = self.base.dimensions();
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        let i = (y * h as f32) as usize * w as usize + (x * w as f32) as usize;
        (self.cover[i] > 96 && self.ids[i] != 0).then_some(self.ids[i])
    }

    /// The parts this picture has.
    fn parts(&self) -> Vec<u8> {
        let mut seen = [false; 256];
        for (id, c) in self.ids.iter().zip(&self.cover) {
            seen[*id as usize] |= *c > 96;
        }
        (1..=255u8).filter(|i| seen[*i as usize]).collect()
    }
}

fn mouse_art(pic: &'static Pic) -> Option<Arc<MouseArt>> {
    static ART: Mutex<Vec<(&'static str, Option<Arc<MouseArt>>)>> = Mutex::new(Vec::new());
    let mut all = ART.lock().unwrap();
    if let Some((_, a)) = all.iter().find(|(s, _)| *s == pic.slug) {
        return a.clone();
    }
    let art = MouseArt::decode(pic).map(Arc::new);
    all.push((pic.slug, art.clone()));
    art
}

/// A mouse picture scaled to the size it is shown at: the picture and one mask for each part.
/// Scaled here rather than by the graphics card, which would make thin lines jagged.
#[derive(Clone)]
struct MouseTex {
    slug: &'static str,
    px: [u32; 2],
    design: bool,
    base: egui::TextureHandle,
    parts: Vec<(u8, egui::TextureHandle)>,
}

fn mouse_tex(ctx: &egui::Context, pic: &'static Pic, art: &MouseArt, px: [u32; 2], design: bool) -> MouseTex {
    // One per window: the overlay and the page show it at different sizes at the same time.
    let id = egui::Id::new(("kbm-mouse-tex", ctx.viewport_id()));
    if let Some(t) = ctx.data(|d| d.get_temp::<MouseTex>(id)).filter(|t| t.slug == pic.slug && t.px == px && t.design == design) {
        return t;
    }
    use image::imageops::{FilterType, resize};
    let size = [px[0] as usize, px[1] as usize];
    let mut base = resize(&art.base, px[0], px[1], FilterType::Triangle);
    if let Some(skin) = art.skin.as_ref().filter(|_| design) {
        // The designed mouse, cut out along the plain picture's outline.
        let skin = resize(skin, px[0], px[1], FilterType::Triangle);
        for (out, colour) in base.pixels_mut().zip(skin.pixels()) {
            let a = out[3] as u32;
            for c in 0..3 {
                out[c] = (colour[c] as u32 * a / 255) as u8;
            }
        }
    }
    let base = ctx.load_texture(format!("mouse-{}", pic.slug), egui::ColorImage::from_rgba_premultiplied(size, base.as_raw()), egui::TextureOptions::LINEAR);
    let (w, h) = art.base.dimensions();
    let parts = art
        .parts()
        .into_iter()
        .map(|part| {
            let only: Vec<u8> = art.ids.iter().zip(&art.cover).map(|(i, c)| if *i == part { *c } else { 0 }).collect();
            let mask = resize(&image::GrayImage::from_raw(w, h, only).unwrap(), px[0], px[1], FilterType::Triangle);
            let rgba: Vec<u8> = mask.as_raw().iter().flat_map(|a| [*a; 4]).collect();
            (part, ctx.load_texture(format!("mouse-{}-{part}", pic.slug), egui::ColorImage::from_rgba_premultiplied(size, &rgba), egui::TextureOptions::LINEAR))
        })
        .collect();
    let tex = MouseTex { slug: pic.slug, px, design, base, parts };
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// The number-row keys a twelve-button thumb grid sends, in the grid's own order.
const NUMBER_ROW: [u16; 12] = [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30, 0xBD, 0xBB];

/// The key or mouse button a part of the picture stands for, if Windows has one for it.
fn part_vk(pic: &Pic, p: u8) -> Option<u16> {
    match p {
        part::LEFT => Some(0x01),
        part::RIGHT => Some(0x02),
        part::WHEEL_UP | part::WHEEL_DOWN => Some(0x04),
        part::FORWARD => Some(0x06),
        part::BACK => Some(0x05),
        // A twelve-button grid types the number row; on a six-button one the first two are forward and back.
        _ if p >= part::THUMB_1 && p < part::THUMB_1 + pic.thumbs => match pic.thumbs {
            12 => Some(NUMBER_ROW[(p - part::THUMB_1) as usize]),
            _ => [0x06, 0x05].get((p - part::THUMB_1) as usize).copied(),
        },
        _ => None,
    }
}

/// Whether a part of the picture is lit: its button is held, the wheel is turning its way, or the
/// mouse itself says one of its own buttons (DPI and the like) is down.
fn part_lit(model: &Model, pic: &Pic, p: u8, down: &dyn Fn(u16) -> bool, extra: &dyn Fn(Extra) -> bool) -> bool {
    (p == part::WHEEL_UP && down(WHEEL_UP))
        || (p == part::WHEEL_DOWN && down(WHEEL_DOWN))
        || part_vk(pic, p).is_some_and(down)
        || model.extras.iter().any(|(e, at)| *at == p && extra(*e))
}

/// Where the picture sits in the room given to the mouse: as large as fits, on whole pixels.
fn mouse_rect(r: Rect, art: &MouseArt, ppp: f32) -> (Rect, [u32; 2]) {
    let (w, h) = art.base.dimensions();
    let scale = (r.height() * 0.97 / h as f32).min(r.width() * 0.92 / w as f32);
    let px = [((w as f32 * scale * ppp).round() as u32).max(1), ((h as f32 * scale * ppp).round() as u32).max(1)];
    let size = vec2(px[0] as f32, px[1] as f32) / ppp;
    let min = r.center() - size / 2.0;
    (Rect::from_min_size(pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp), size), px)
}

/// Draws the picture of `model` with its held buttons lit inside their own edges. With `pick`, the
/// buttons can be clicked; returns the one that was.
fn mouse(ui: &egui::Ui, p: &egui::Painter, r: Rect, model: &Model, down: &dyn Fn(u16) -> bool, extra: &dyn Fn(Extra) -> bool, glow: Color32, pick: Option<&Pick>) -> Option<u16> {
    let design = crate::mice::design();
    let pic = model.shown(design);
    let art = mouse_art(pic)?;
    let (img, px) = mouse_rect(r, &art, ui.ctx().pixels_per_point());
    let tex = mouse_tex(ui.ctx(), pic, &art, px, design);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    p.image(tex.base.id(), img, uv, Color32::WHITE);

    // What the pointer is over, and the click.
    let mut clicked = None;
    let mut hovered = None;
    if pick.is_some() {
        let resp = ui.interact(img, ui.id().with("kbm-mouse"), egui::Sense::click());
        hovered = resp
            .hover_pos()
            .and_then(|at| art.part_at((at.x - img.left()) / img.width(), (at.y - img.top()) / img.height()))
            .and_then(|part| part_vk(pic, part))
            // Only the mouse's own buttons are picked here; the thumb grid's keys are on the keyboard.
            .filter(|vk| matches!(vk, 0x01 | 0x02 | 0x04 | 0x05 | 0x06));
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                clicked = hovered;
            }
        }
    }
    for (part, mask) in &tex.parts {
        let vk = part_vk(pic, *part);
        let tint = if part_lit(model, pic, *part, down, extra) {
            Some(lit(glow))
        } else if let (Some(pick), Some(vk)) = (pick, vk) {
            if pick.selected == Some(vk) {
                Some(pick.accent.gamma_multiply(0.6))
            } else if hovered == Some(vk) {
                Some(Color32::from_white_alpha(46))
            } else if (pick.bound)(vk) && matches!(vk, 0x01 | 0x02 | 0x04 | 0x05 | 0x06) {
                Some(pick.accent.gamma_multiply(0.3))
            } else {
                None
            }
        } else {
            None
        };
        if let Some(tint) = tint {
            p.image(mask.id(), img, uv, tint);
        }
    }
    clicked
}

/// Picking on the Keyboard & mouse page: which key is selected, and which have something bound.
pub struct Pick<'a> {
    pub selected: Option<u16>,
    pub bound: &'a dyn Fn(u16) -> bool,
    pub accent: Color32,
}

fn draw(ui: &egui::Ui, rect: Rect, size: KbmSize, down: &dyn Fn(u16) -> bool, extra: &dyn Fn(Extra) -> bool, glow: Color32, pick: Option<&Pick>) -> Option<u16> {
    crate::mice::start();
    let model = crate::mice::current();
    let keys = keys(size);
    // Where keys can be picked, the connected keyboard's own picture stands in for the drawn
    // keys. Anywhere else (the overlay) the keys are drawn, with that keyboard's keycaps.
    let picture = pick.and_then(|_| keyboard_picture());
    let style = crate::keyboards::cap_style();
    let (row_w, rows_h) = board_units(&keys, picture.as_ref());
    // The mouse is never shorter than three rows, so it stays mouse-shaped on small layouts.
    let h_units = rows_h.max(3.0);
    let mouse_w = mouse_units(h_units);
    let units_w = row_w + mouse_w;
    let unit = (rect.width() / units_w).min(rect.height() / h_units);
    let total = vec2(unit * units_w, unit * h_units);
    let origin = rect.center() - total / 2.0;
    let p = ui.painter_at(rect);
    let mut clicked = None;
    // Marks a pickable spot: hover, bound and selected outlines, and the click itself.
    // `more` is the other piece of a key that comes in two boxes (a UK Enter).
    let mut spot = |r: Rect, more: Option<Rect>, vk: u16, salt: usize, round: f32, shape: Option<Vec<egui::Pos2>>| {
        let Some(pick) = pick else { return };
        let mut resp = ui.interact(r, ui.id().with(("kbm-key", salt)), egui::Sense::click());
        if let Some(more) = more {
            resp = resp.union(ui.interact(more, ui.id().with(("kbm-key-more", salt)), egui::Sense::click()));
        }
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
        match (stroke, shape) {
            (Some(s), Some(shape)) => {
                p.add(egui::Shape::closed_line(shape, s));
            }
            (Some(s), None) => {
                p.rect_stroke(r, Rounding::same(round), s);
            }
            _ => {}
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    };
    match &picture {
        Some((art, look)) => {
            let board = Rect::from_min_size(pos2(origin.x, origin.y + (total.y - unit * rows_h) / 2.0), vec2(unit * row_w, unit * rows_h));
            if let Some(tex) = keyboard_tex(ui.ctx(), art, *look) {
                p.image(tex.id(), board, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let place = |k: &crate::keyboards::KeyRect| Rect::from_min_size(pos2(board.left() + k.x * board.width(), board.top() + k.y * board.height()), vec2(k.w * board.width(), k.h * board.height()));
            let pairs = joined(&art.plan.keys);
            for (i, k) in art.plan.keys.iter().enumerate() {
                // The lower piece of a two-box key is drawn with its upper piece.
                if pairs.iter().any(|(_, low)| *low == i) {
                    continue;
                }
                let r = place(k);
                let round = r.width().min(r.height()) * 0.16;
                let lower = pairs.iter().find(|(top, _)| *top == i).map(|(_, low)| place(&art.plan.keys[*low]));
                match lower {
                    Some(low) => {
                        // One key in two boxes: lit, outlined and clicked as the one shape it is.
                        let (top, low, outline) = join(r, low);
                        if down(k.vk) {
                            p.rect_filled(top, Rounding::ZERO, glow.gamma_multiply(0.6));
                            p.rect_filled(low, Rounding::ZERO, glow.gamma_multiply(0.6));
                            p.add(egui::Shape::closed_line(outline.clone(), Stroke::new(1.5_f32, glow)));
                        }
                        spot(top, Some(low), k.vk, i, round, Some(outline));
                    }
                    None => {
                        if down(k.vk) {
                            // See-through, so what is printed on the key still shows.
                            p.rect_filled(r.expand(round * 0.4), Rounding::same(round * 1.3), glow.gamma_multiply(0.22));
                            p.rect(r, Rounding::same(round), glow.gamma_multiply(0.6), Stroke::new(1.5_f32, glow));
                        }
                        spot(r, None, k.vk, i, round, None);
                    }
                }
            }
        }
        None => {
            for (i, k) in keys.iter().enumerate() {
                let r = Rect::from_min_size(pos2(origin.x + k.x * unit, origin.y + k.y * unit), vec2(unit * k.w, unit * k.h));
                cap(&p, r, k.label, down(k.vk), glow, unit, &style);
                spot(r.shrink(unit * style.gap), None, k.vk, i, unit * style.round, None);
            }
        }
    }
    let m = Rect::from_min_size(pos2(origin.x + unit * (row_w + MOUSE_GAP), origin.y), vec2(unit * (mouse_w - MOUSE_GAP), total.y));
    if let Some(vk) = mouse(ui, &p, m, model, down, extra, glow, pick) {
        clicked = Some(vk);
    }
    clicked
}

/// Paints the keyboard and mouse into `rect`. `down` says whether a key or mouse button is held.
pub fn paint(ui: &egui::Ui, rect: Rect, size: KbmSize, down: impl Fn(u16) -> bool, glow: Color32) {
    draw(ui, rect, size, &down, &crate::mice::extra_down, glow, None);
}

/// Paints it with nothing lit but what `down` says, whatever the mouse is doing now.
pub fn paint_only(ui: &egui::Ui, rect: Rect, size: KbmSize, down: impl Fn(u16) -> bool, glow: Color32) {
    draw(ui, rect, size, &down, &|_| false, glow, None);
}

/// Paints it with keys you can click. Returns the key or mouse button that was clicked.
pub fn paint_pick(ui: &egui::Ui, rect: Rect, size: KbmSize, down: impl Fn(u16) -> bool, glow: Color32, pick: &Pick) -> Option<u16> {
    draw(ui, rect, size, &down, &crate::mice::extra_down, glow, Some(pick))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mouse_picture_has_its_buttons() {
        for pic in crate::mice::PICS.iter().chain(crate::mice::MORE_PICS) {
            let art = MouseArt::decode(pic).unwrap_or_else(|| panic!("{} does not decode", pic.slug));
            // Its designed version is there, and the same shape as the plain one.
            let skin = art.skin.as_ref().unwrap_or_else(|| panic!("{} has no design", pic.slug));
            let (plain, designed) = (art.base.width() as f32 / art.base.height() as f32, skin.width() as f32 / skin.height() as f32);
            assert!((plain - designed).abs() < 0.01, "{}", pic.slug);
            let parts = art.parts();
            // Left and right buttons, both halves of the wheel, and both side buttons or a thumb grid.
            for need in [part::LEFT, part::RIGHT, part::WHEEL_UP, part::WHEEL_DOWN] {
                assert!(parts.contains(&need), "{} lacks part {need}", pic.slug);
            }
            for i in 0..pic.thumbs {
                assert!(parts.contains(&(part::THUMB_1 + i)), "{} lacks thumb button {}", pic.slug, i + 1);
            }
            if pic.thumbs == 0 {
                assert!(parts.contains(&part::FORWARD) && parts.contains(&part::BACK), "{}", pic.slug);
            }
            // The left button is left of the right one, and the wheel's upper half is above its lower.
            let (w, _) = art.base.dimensions();
            let centre = |part: u8| {
                let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
                for (i, id) in art.ids.iter().enumerate() {
                    if *id == part && art.cover[i] > 96 {
                        x += (i % w as usize) as f32;
                        y += (i / w as usize) as f32;
                        n += 1.0;
                    }
                }
                (x / n, y / n)
            };
            assert!(centre(part::LEFT).0 < centre(part::RIGHT).0, "{}", pic.slug);
            assert!(centre(part::WHEEL_UP).1 < centre(part::WHEEL_DOWN).1, "{}", pic.slug);
            assert!(centre(part::WHEEL_UP).0 > centre(part::LEFT).0 && centre(part::WHEEL_UP).0 < centre(part::RIGHT).0, "{}", pic.slug);
            // A point in the middle of a button is found as that button.
            let (cx, cy) = centre(part::WHEEL_DOWN);
            assert_eq!(art.part_at(cx / w as f32, cy / art.base.height() as f32), Some(part::WHEEL_DOWN), "{}", pic.slug);
        }
    }

    #[test]
    fn every_model_lights_parts_its_picture_has() {
        for m in crate::mice::MODELS.iter().chain([&crate::mice::GENERIC]) {
            let parts = MouseArt::decode(m.pic).unwrap().parts();
            for (e, at) in m.extras {
                assert!(parts.contains(at), "{}: no part {at} for {e:?}", m.name);
                // Nothing else lights with it, and it lights only when the mouse says so.
                assert!(part_lit(m, m.pic, *at, &|_| false, &|x| x == *e));
                assert!(!part_lit(m, m.pic, *at, &|_| false, &|_| false));
            }
        }
    }

    #[test]
    fn wheel_lights_by_half_and_buttons_by_key() {
        let m = &crate::mice::GENERIC;
        let none = |_: Extra| false;
        // Scrolling up lights only the top half, down only the bottom; a middle click lights both.
        assert!(part_lit(m, m.pic, part::WHEEL_UP, &|vk| vk == WHEEL_UP, &none) && !part_lit(m, m.pic, part::WHEEL_DOWN, &|vk| vk == WHEEL_UP, &none));
        assert!(part_lit(m, m.pic, part::WHEEL_DOWN, &|vk| vk == WHEEL_DOWN, &none) && !part_lit(m, m.pic, part::WHEEL_UP, &|vk| vk == WHEEL_DOWN, &none));
        assert!(part_lit(m, m.pic, part::WHEEL_UP, &|vk| vk == 0x04, &none) && part_lit(m, m.pic, part::WHEEL_DOWN, &|vk| vk == 0x04, &none));
        // Forward is the front side button.
        assert!(part_lit(m, m.pic, part::FORWARD, &|vk| vk == 0x06, &none) && !part_lit(m, m.pic, part::BACK, &|vk| vk == 0x06, &none));
        assert!(part_lit(m, m.pic, part::LEFT, &|vk| vk == 0x01, &none) && !part_lit(m, m.pic, part::RIGHT, &|vk| vk == 0x01, &none));
        // A Naga's grid is the number row.
        let naga = crate::mice::MODELS.iter().find(|m| m.name == "Razer Naga V2 Pro").unwrap();
        assert_eq!(part_vk(naga.pic, part::THUMB_1), Some(0x31));
        assert_eq!(part_vk(naga.pic, part::THUMB_1 + 11), Some(0xBB));
        assert_eq!(part_vk(m.pic, part::THUMB_1), None);
    }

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

    #[test]
    fn a_two_box_enter_is_one_key_on_every_keyboard() {
        use crate::keyboards::{Plan, PICS};
        let mut uk = 0;
        for pic in PICS {
            let plan = Plan::parse(&pic.keys.text()).unwrap();
            let pairs = joined(&plan.keys);
            // Only ever Enter, and at most one such key on a keyboard.
            assert!(pairs.len() <= 1 && pairs.iter().all(|(t, l)| plan.keys[*t].vk == 0x0D && plan.keys[*l].vk == 0x0D), "{}", pic.slug);
            assert_eq!(pairs.len() == 1, pic.slug.ends_with("-uk"), "{}", pic.slug);
            // Once joined, no two spots for the same key touch each other.
            let left: Vec<_> = plan.keys.iter().enumerate().filter(|(i, k)| k.vk == 0x0D && !pairs.iter().any(|(_, l)| l == i)).collect();
            assert!(left.len() <= 2, "{}: Enter and a number pad's Enter at most", pic.slug);
            uk += pairs.len();
        }
        assert_eq!(uk, 22);
        // The outline of an L: six corners, going round both boxes.
        let (top, low, outline) = join(Rect::from_min_max(pos2(10.0, 0.0), pos2(40.0, 20.0)), Rect::from_min_max(pos2(20.0, 20.4), pos2(40.5, 40.0)));
        assert_eq!((top.bottom(), low.top(), low.right()), (20.2, 20.2, 40.0));
        assert_eq!(outline.len(), 6);
    }
}
