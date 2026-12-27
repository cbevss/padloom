//! The overlay drawn into a clip's picture. It is drawn by the same code as the one on screen,
//! in a window of its own that is never shown, and what comes of that is made into dots here:
//! so it can be done on any thread, and the editor and the saved clip show the same thing.

use super::controller::{self, PaintOpts};
use super::theme::{self, pal};
use crate::clips::inputs::{self, FLASH, Held, Overlay};
use crate::model::KbmSize;
use eframe::egui::{self, Color32, Mesh, Rect, TextureId, epaint, pos2, vec2};
use std::collections::HashMap;
use std::sync::Mutex;

/// The colour what is held lights up in, as chosen for the overlay. None is the app's own.
static GLOW: Mutex<Option<Color32>> = Mutex::new(None);

pub fn set_glow(glow: Option<Color32>) {
    *GLOW.lock().unwrap_or_else(|e| e.into_inner()) = glow;
}

fn glow() -> Color32 {
    GLOW.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_else(|| pal().glow)
}

/// The controller pictures are all about this much wider than tall.
const PAD: f32 = 1.5;

/// How much wider than tall the overlay is.
pub fn aspect(kbm: bool, keys: KbmSize) -> f32 {
    if kbm { super::kbm_overlay::aspect(keys) } else { PAD }
}

/// Where the overlay goes in a frame of `w` by `h`: left, top, width, height. It is never partly
/// outside, whatever shape the frame is given later.
pub fn place(o: &Overlay, kbm: bool, w: f32, h: f32) -> [f32; 4] {
    let aspect = aspect(kbm, o.keys);
    let high = (o.size.clamp(*inputs::SIZES.start(), *inputs::SIZES.end()) * w.min(h)).min(w / aspect).min(h);
    let wide = high * aspect;
    [(o.x * w - wide / 2.0).clamp(0.0, w - wide), (o.y * h - high / 2.0).clamp(0.0, h - high), wide, high]
}

/// The overlay as dots: red, green, blue already scaled by how solid each one is.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Sprite {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// A texture, and it made smaller by half again and again: a picture shown small is picked from
/// one about its size, which keeps thin lines whole.
struct Texture(Vec<([usize; 2], Vec<Color32>)>);

impl Texture {
    fn new(size: [usize; 2], dots: Vec<Color32>) -> Self {
        Self(vec![(size, dots)])
    }

    fn put(&mut self, at: [usize; 2], size: [usize; 2], dots: &[Color32]) {
        self.0.truncate(1);
        let ([w, _], all) = &mut self.0[0];
        for (y, row) in dots.chunks_exact(size[0]).enumerate() {
            all[(at[1] + y) * *w + at[0]..][..size[0]].copy_from_slice(row);
        }
    }

    /// Makes sure it is there halved `times` times, or as often as it can be.
    fn halve(&mut self, times: usize) {
        while self.0.len() <= times {
            let ([w, h], dots) = self.0.last().unwrap();
            if *w < 2 || *h < 2 {
                return;
            }
            let (hw, hh) = (w / 2, h / 2);
            let half = (0..hw * hh).map(|i| {
                let at = (i / hw * 2) * w + i % hw * 2;
                let four = [dots[at], dots[at + 1], dots[at + w], dots[at + w + 1]].map(|c| c.to_array());
                let [r, g, b, a] = std::array::from_fn(|c| ((four.iter().map(|p| p[c] as u32).sum::<u32>() + 2) / 4) as u8);
                Color32::from_rgba_premultiplied(r, g, b, a)
            }).collect();
            self.0.push(([hw, hh], half));
        }
    }

    fn pick(&self, level: usize, u: f32, v: f32) -> [f32; 4] {
        let ([w, h], dots) = &self.0[level.min(self.0.len() - 1)];
        let (x, y) = ((u * *w as f32 - 0.5).clamp(0.0, (*w - 1) as f32), (v * *h as f32 - 0.5).clamp(0.0, (*h - 1) as f32));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (x.fract(), y.fract());
        let [a, b, c, d] = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| dots[y * w + x].to_array());
        std::array::from_fn(|n| {
            let top = a[n] as f32 + (b[n] as f32 - a[n] as f32) * fx;
            let foot = c[n] as f32 + (d[n] as f32 - c[n] as f32) * fx;
            top + (foot - top) * fy
        })
    }
}

/// Draws overlays. Making one is slow, so whoever draws keeps theirs.
pub struct Burner {
    ctx: egui::Context,
    textures: HashMap<TextureId, Texture>,
    last: Option<((Held, KbmSize, [usize; 2], Color32), Sprite)>,
}

impl Default for Burner {
    fn default() -> Self {
        let ctx = egui::Context::default();
        theme::apply_quietly(&ctx);
        Self { ctx, textures: HashMap::new(), last: None }
    }
}

impl Burner {
    /// What was held, drawn `h` dots high.
    pub fn draw(&mut self, held: &Held, keys: KbmSize, w: usize, h: usize) -> &Sprite {
        let of = (held.clone(), keys, [w, h], glow());
        if self.last.as_ref().is_none_or(|l| l.0 != of) {
            let sprite = self.make(held, keys, w, h, of.3);
            self.last = Some((of, sprite));
        }
        &self.last.as_ref().unwrap().1
    }

    fn make(&mut self, held: &Held, keys: KbmSize, w: usize, h: usize, glow: Color32) -> Sprite {
        // The clock in there stands still: how far a flash has come is said, not waited for.
        const NOW: f64 = 1000.0;
        let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32, h as f32));
        let input = egui::RawInput { screen_rect: Some(all), time: Some(NOW), ..Default::default() };
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                if held.kbm {
                    super::kbm_overlay::paint_only(ui, all, keys, |vk| held.pose.keys.has(vk), glow);
                } else if let Some((kind, edge)) = held.pose.pad() {
                    for (i, since) in held.since.iter().enumerate().filter(|s| *s.1 > 0) {
                        let ago = if *since >= FLASH { 1.0 } else { (*since - 1) as f64 / 60.0 };
                        controller::flash_since(ctx, SLOT, inputs::part(i), NOW - ago);
                    }
                    let opts = PaintOpts { target: None, move_sticks: true, glow, slot: SLOT, edge, cutout: true };
                    controller::paint(ui, all, None, &held.pose.snapshot(), kind, &opts);
                }
            });
        });
        for (id, new) in out.textures_delta.set {
            let (size, dots) = match new.image {
                egui::ImageData::Color(i) => (i.size, i.pixels.clone()),
                egui::ImageData::Font(f) => (f.size, f.srgba_pixels(None).collect()),
            };
            match (new.pos, self.textures.get_mut(&id)) {
                (Some(at), Some(t)) => t.put(at, size, &dots),
                _ => drop(self.textures.insert(id, Texture::new(size, dots))),
            }
        }
        let mut sprite = Sprite { w, h, rgba: vec![0; w * h * 4] };
        for part in self.ctx.tessellate(out.shapes, 1.0) {
            if let epaint::Primitive::Mesh(mesh) = &part.primitive {
                if let Some(t) = self.textures.get_mut(&mesh.texture_id) {
                    fill(&mut sprite, mesh, t, part.clip_rect);
                }
            }
        }
        for id in out.textures_delta.free {
            self.textures.remove(&id);
        }
        sprite
    }
}

const SLOT: &str = "clip";

/// Fills a mesh's triangles, the way a graphics card would.
fn fill(to: &mut Sprite, mesh: &Mesh, texture: &mut Texture, clip: Rect) {
    let (x0, y0) = (clip.left().round().max(0.0) as i32, clip.top().round().max(0.0) as i32);
    let (x1, y1) = ((clip.right().round() as i32).min(to.w as i32), (clip.bottom().round() as i32).min(to.h as i32));
    let [tw, th] = texture.0[0].0;
    for three in mesh.indices.chunks_exact(3) {
        let [a, mut b, mut c] = [three[0], three[1], three[2]].map(|i| mesh.vertices[i as usize]);
        let area = |a: epaint::Pos2, b: epaint::Pos2, c: epaint::Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        let mut all = area(a.pos, b.pos, c.pos);
        if all == 0.0 || !all.is_finite() {
            continue;
        }
        if all < 0.0 {
            std::mem::swap(&mut b, &mut c);
            all = -all;
        }
        // Everything one colour: most of a flat shape is.
        let flat = (a.uv == b.uv && b.uv == c.uv).then(|| texture.pick(0, a.uv.x, a.uv.y));
        // How many of the texture's dots go into one of these.
        let level = if flat.is_some() { 0 } else {
            let dots = area(a.uv, b.uv, c.uv).abs() * tw as f32 * th as f32;
            (0.5 * (dots / all).max(1.0).log2() + 0.35) as usize
        };
        texture.halve(level);
        // A dot on the line between two triangles belongs to only one of them.
        let own = |a: epaint::Pos2, b: epaint::Pos2| (b.y == a.y && b.x > a.x) || b.y < a.y;
        let owned = [own(b.pos, c.pos), own(c.pos, a.pos), own(a.pos, b.pos)];
        let (left, right) = (a.pos.x.min(b.pos.x).min(c.pos.x), a.pos.x.max(b.pos.x).max(c.pos.x));
        let (top, foot) = (a.pos.y.min(b.pos.y).min(c.pos.y), a.pos.y.max(b.pos.y).max(c.pos.y));
        let colours = [a, b, c].map(|v| v.color.to_array().map(|c| c as f32));
        for y in (top.floor() as i32).max(y0)..(foot.ceil() as i32).min(y1) {
            for x in (left.floor() as i32).max(x0)..(right.ceil() as i32).min(x1) {
                let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
                let w = [area(b.pos, c.pos, p), area(c.pos, a.pos, p), area(a.pos, b.pos, p)];
                if w.iter().zip(&owned).any(|(w, own)| *w < 0.0 || (*w == 0.0 && !own)) {
                    continue;
                }
                let w = w.map(|v| v / all);
                let ink = flat.unwrap_or_else(|| texture.pick(level, a.uv.x * w[0] + b.uv.x * w[1] + c.uv.x * w[2], a.uv.y * w[0] + b.uv.y * w[1] + c.uv.y * w[2]));
                let from: [f32; 4] = std::array::from_fn(|n| ink[n] * (colours[0][n] * w[0] + colours[1][n] * w[1] + colours[2][n] * w[2]) / 255.0);
                if from.iter().all(|v| *v < 0.25) {
                    continue;
                }
                let d = &mut to.rgba[(y as usize * to.w + x as usize) * 4..][..4];
                let rest = 1.0 - from[3] / 255.0;
                for (d, from) in d.iter_mut().zip(from) {
                    *d = (from + *d as f32 * rest + 0.5).min(255.0) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::inputs::{Device, made_up};
    use crate::clips::video::SECOND;

    #[test]
    fn two_triangles_make_a_square_with_no_seam() {
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(Rect::from_min_max(pos2(1.0, 1.0), pos2(7.0, 5.0)), Color32::from_rgba_premultiplied(100, 0, 0, 128));
        let mut s = Sprite { w: 8, h: 6, rgba: vec![0; 8 * 6 * 4] };
        let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(8.0, 6.0));
        fill(&mut s, &mesh, &mut Texture::new([1, 1], vec![Color32::WHITE]), all);
        for (i, p) in s.rgba.chunks_exact(4).enumerate() {
            let inside = (1..7).contains(&(i % 8)) && (1..5).contains(&(i / 8));
            // Twice as solid along the middle would mean a dot was filled by both.
            assert_eq!(p, if inside { [100, 0, 0, 128] } else { [0; 4] }, "dot {i}");
        }
        // Only what is inside the clip is touched.
        let mut s = Sprite { w: 8, h: 6, rgba: vec![0; 8 * 6 * 4] };
        fill(&mut s, &mesh, &mut Texture::new([1, 1], vec![Color32::WHITE]), Rect::from_min_max(pos2(0.0, 0.0), pos2(3.0, 6.0)));
        assert_eq!(s.rgba.chunks_exact(4).filter(|p| p[3] > 0).count(), 2 * 4);
    }

    #[test]
    fn it_is_drawn_the_same_every_time_and_lights_what_is_held() {
        let log = made_up(8 * SECOND);
        let (mut one, mut two) = (Burner::default(), Burner::default());
        for (t, what) in [(SECOND / 4, Device::Keys), (6 * SECOND, Device::Pad), (6 * SECOND + SECOND / 5, Device::Auto)] {
            let held = log.at(t, what).unwrap();
            let h = 160;
            let w = (h as f32 * aspect(held.kbm, KbmSize::Gaming)) as usize;
            let first = one.draw(&held, KbmSize::Gaming, w, h).clone();
            assert!(first.rgba.chunks_exact(4).filter(|p| p[3] > 200).count() > w * h / 4, "it is there");
            // Drawn after something else, by another: still the same.
            two.draw(&log.at(t + SECOND, what).unwrap(), KbmSize::Gaming, w, h);
            assert_eq!(*two.draw(&held, KbmSize::Gaming, w, h), first);
            let none = Held { pose: inputs::Pose::default(), ..held.clone() };
            if held.kbm {
                assert_ne!(*two.draw(&none, KbmSize::Gaming, w, h), first, "a held key shows");
            }
        }
    }

    #[test]
    fn it_is_never_partly_outside() {
        for (w, h) in [(1920.0, 1080.0), (1080.0, 1920.0), (1080.0, 1080.0)] {
            for (x, y, size) in [(0.0, 0.0, 0.2), (1.0, 1.0, 0.8), (0.5, 0.9, 0.5)] {
                for (kbm, keys) in [(false, KbmSize::Small), (true, KbmSize::Gaming), (true, KbmSize::Complete)] {
                    let [l, t, wide, high] = place(&Overlay { x, y, size, keys, ..Overlay::default() }, kbm, w, h);
                    assert!(l >= 0.0 && t >= 0.0 && l + wide <= w + 0.01 && t + high <= h + 0.01, "{l} {t} {wide} {high} in {w} {h}");
                }
            }
        }
    }
}
