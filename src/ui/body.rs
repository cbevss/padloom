//! Controller bodies, one per model, built from measurements (mm) of real controllers and the user's
//! reference art. Outlines are smooth Catmull-Rom curves through measured points; colored regions
//! (DualSense black centre, Xbox top plate, grip tones) are clipped to the body. Flat-vector look with a
//! soft offset shadow and a gentle rim light.

use crate::model::ControllerKind;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

pub const PAD: f32 = 30.0;
pub const DESIGN_W: f32 = 640.0;
pub const DESIGN_H: f32 = 400.0;
const BODY_W: f32 = 420.0;
const TOP: f32 = 66.0;

pub type P = [f32; 2];

#[derive(Clone, Copy)]
pub struct Frame {
    pub s: f32,
    pub w_mm: f32,
}

impl Frame {
    pub fn of(kind: ControllerKind) -> Self {
        let w_mm = width_mm(kind);
        Self { s: BODY_W / w_mm, w_mm }
    }
    pub fn x(&self, mm: f32) -> f32 {
        320.0 + (mm - self.w_mm / 2.0) * self.s
    }
    pub fn y(&self, mm: f32) -> f32 {
        TOP + mm * self.s
    }
    pub fn len(&self, mm: f32) -> f32 {
        mm * self.s
    }
}

pub fn width_mm(kind: ControllerKind) -> f32 {
    match kind {
        ControllerKind::PlayStation => 160.0,
        ControllerKind::PlayStation4 => 162.0,
        ControllerKind::Xbox => 154.0,
        ControllerKind::Nintendo => 152.0,
    }
}

/// Left half of the outline: top centre → around the left side → bottom centre (y grows downward).
fn half_outline(kind: ControllerKind) -> Vec<P> {
    match kind {
        ControllerKind::PlayStation => vec![
            [80.0, 0.0], [62.0, 0.0], [44.0, 0.0], [40.0, 1.4], [30.0, 3.4], [19.0, 5.4], [11.5, 8.8], [6.2, 14.0], [3.0, 22.0],
            [1.2, 32.0], [0.6, 45.0], [1.0, 60.0], [2.4, 76.0], [4.8, 90.0], [8.4, 101.0], [13.0, 107.5], [19.0, 110.5], [25.0, 109.5],
            [29.0, 105.0], [31.0, 97.0], [32.6, 87.0], [34.4, 79.0], [37.4, 74.4], [43.0, 71.6], [52.0, 70.6], [66.0, 70.5], [80.0, 70.5],
        ],
        ControllerKind::PlayStation4 => vec![
            [81.0, 0.0], [66.0, 0.0], [54.0, 0.0], [44.0, 0.6], [32.0, 1.6], [21.0, 3.2], [13.0, 5.8], [7.6, 10.0], [3.8, 16.0],
            [1.6, 24.0], [0.6, 34.0], [0.8, 48.0], [1.8, 63.0], [3.4, 77.0], [6.0, 89.0], [9.6, 98.0], [14.0, 103.0], [19.5, 104.0],
            [23.4, 100.0], [25.4, 92.0], [27.6, 84.0], [31.0, 76.0], [35.0, 68.5], [39.0, 64.2], [46.0, 63.0], [62.0, 63.0], [81.0, 63.0],
        ],
        ControllerKind::Xbox => vec![
            [77.0, -1.0], [66.0, -1.0], [57.0, -0.4], [50.0, 0.8], [46.0, 1.8], [38.0, 2.8], [28.0, 5.2], [21.0, 8.0], [17.2, 10.5],
            [12.4, 16.0], [9.0, 25.0], [6.8, 37.0], [3.2, 50.0], [0.8, 61.6], [1.4, 75.0], [3.4, 88.0], [7.0, 98.0], [12.0, 103.0],
            [18.0, 103.4], [22.4, 99.4], [25.0, 92.4], [28.4, 84.0], [32.4, 77.6], [37.0, 73.6], [45.0, 71.3], [60.0, 70.8], [77.0, 70.8],
        ],
        ControllerKind::Nintendo => vec![
            [76.0, 0.0], [56.0, 0.0], [40.0, 0.5], [25.0, 1.5], [15.0, 4.0], [8.6, 10.6], [4.0, 20.0], [1.7, 34.0], [0.7, 58.6],
            [2.5, 83.3], [6.0, 95.0], [10.6, 102.6], [17.2, 106.7], [23.0, 105.5], [27.1, 100.6], [31.0, 93.0], [33.3, 85.7], [36.2, 77.4],
            [40.6, 74.9], [58.0, 74.7], [76.0, 74.7],
        ],
    }
}

fn mirror_half(half: &[P], w: f32) -> Vec<P> {
    let mut ring = half.to_vec();
    for p in half.iter().rev().skip(1).take(half.len().saturating_sub(2)) {
        ring.push([w - p[0], p[1]]);
    }
    ring
}

fn mirror_poly(poly: &[P], w: f32) -> Vec<P> {
    poly.iter().rev().map(|p| [w - p[0], p[1]]).collect()
}

/// Closed Catmull-Rom spline through the points.
fn smooth_closed(pts: &[P], steps: usize) -> Vec<P> {
    let n = pts.len();
    let mut out = Vec::with_capacity(n * steps);
    for i in 0..n {
        let p0 = pts[(i + n - 1) % n];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % n];
        let p3 = pts[(i + 2) % n];
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3);
            out.push([f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1])]);
        }
    }
    out
}

pub fn body_mm(kind: ControllerKind) -> Vec<P> {
    smooth_closed(&mirror_half(&half_outline(kind), width_mm(kind)), 8)
}

/// A colored area inside the body, clipped to it.
pub struct Region {
    pub pts: Vec<P>,
    pub color: u32,
    /// Darken the seam line around this region.
    pub seam: bool,
}

/// Touchpad outline in mm (PlayStation models).
pub fn touchpad_mm(kind: ControllerKind) -> Option<Vec<P>> {
    match kind {
        // Trapezoid: wide at the top edge, narrower with round lower corners.
        ControllerKind::PlayStation => Some(smooth_closed(
            &[[44.6, 0.2], [80.0, 0.2], [115.4, 0.2], [113.2, 12.0], [111.0, 24.0], [107.0, 31.4], [100.0, 33.0], [80.0, 33.0], [60.0, 33.0], [53.0, 31.4], [49.0, 24.0], [46.8, 12.0]],
            6,
        )),
        ControllerKind::PlayStation4 => Some(smooth_closed(
            &[[54.0, 0.4], [80.0, 0.4], [108.0, 0.4], [108.4, 15.0], [107.4, 28.4], [104.0, 30.0], [80.0, 30.0], [58.0, 30.0], [54.6, 28.4], [53.6, 15.0]],
            6,
        )),
        _ => None,
    }
}

fn regions(kind: ControllerKind) -> Vec<Region> {
    let w = width_mm(kind);
    let mut r = Vec::new();
    match kind {
        ControllerKind::PlayStation => {
            // Black centre: straight under the touchpad, out around the sticks, down to the bottom between the grips.
            // Black centre: straight under the touchpad, out around the sticks, then down the inside of each
            // grip to its tip (the white shell only covers the outer half of the grips). Extends past the
            // body and is clipped to it.
            let half = vec![
                [80.0, 31.0], [60.0, 31.0], [51.0, 31.0], [46.0, 35.0], [41.6, 40.6], [37.6, 47.0], [35.2, 54.0], [33.6, 62.0], [32.2, 71.0],
                [30.4, 81.0], [28.0, 92.0], [25.0, 103.0], [21.0, 114.0], [40.0, 116.0], [60.0, 116.0], [80.0, 116.0],
            ];
            r.push(Region { pts: smooth_closed(&mirror_half(&half, w), 6), color: 0x2B2C32, seam: true });
            // Thin light bevel along the inner edge of each grip.
            let stripe = vec![[36.6, 74.6], [38.8, 74.0], [35.6, 82.0], [32.6, 93.0], [29.8, 103.0], [26.6, 109.6], [25.0, 109.4], [28.0, 101.0], [30.8, 90.0], [33.6, 80.0]];
            r.push(Region { pts: smooth_closed(&stripe, 5), color: 0xC4C7CF, seam: false });
            r.push(Region { pts: smooth_closed(&mirror_poly(&stripe, w), 5), color: 0xC4C7CF, seam: false });
        }
        ControllerKind::PlayStation4 => {
            // Lighter textured grip tips.
            let tip = vec![[1.0, 84.0], [12.0, 86.0], [26.6, 86.0], [25.0, 95.0], [21.0, 104.6], [12.0, 104.6], [5.0, 97.0]];
            r.push(Region { pts: smooth_closed(&tip, 5), color: 0x33374C, seam: false });
            r.push(Region { pts: smooth_closed(&mirror_poly(&tip, w), 5), color: 0x33374C, seam: false });
        }
        ControllerKind::Xbox => {
            // Black top plate between the bumpers, around the guide button.
            let half = vec![[77.0, -2.0], [64.0, -2.0], [54.0, -2.0], [53.4, 3.4], [56.4, 9.0], [62.0, 12.8], [70.0, 14.4], [77.0, 14.8]];
            r.push(Region { pts: smooth_closed(&mirror_half(&half, w), 6), color: 0x17171A, seam: false });
        }
        ControllerKind::Nintendo => {
            // Grips in a lighter grey than the body.
            let grip = vec![[0.2, 60.0], [16.0, 62.0], [33.0, 64.0], [37.0, 75.0], [33.0, 88.0], [28.0, 101.0], [17.0, 108.0], [7.0, 102.0], [1.6, 85.0]];
            r.push(Region { pts: smooth_closed(&grip, 5), color: 0x3C3F46, seam: true });
            r.push(Region { pts: smooth_closed(&mirror_poly(&grip, w), 5), color: 0x3C3F46, seam: true });
        }
    }
    r
}

fn base_color(kind: ControllerKind) -> (u32, u32) {
    // (shell, touchpad)
    match kind {
        ControllerKind::PlayStation => (0xE4E6EC, 0xEBEDF2),
        ControllerKind::PlayStation4 => (0x25283A, 0x1D2030),
        ControllerKind::Xbox => (0xE9E9EC, 0xE9E9EC),
        ControllerKind::Nintendo => (0x2A2C31, 0x2A2C31),
    }
}

/// Point-in-polygon in mm (tests use it to keep every button on its controller).
#[cfg(test)]
pub fn inside_body(kind: ControllerKind, x: f32, y: f32) -> bool {
    let poly = body_mm(kind);
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            inside = !inside;
        }
    }
    inside
}

/// Anti-aliased polygon coverage (pixel coordinates): 4 sub-rows with exact horizontal coverage.
fn fill(poly: &[P], w: usize, h: usize) -> Vec<f32> {
    let mut cov = vec![0.0f32; w * h];
    let n = poly.len();
    let mut xs: Vec<f32> = Vec::with_capacity(32);
    for row in 0..h {
        for sub in 0..4 {
            let y = row as f32 + (sub as f32 + 0.5) / 4.0;
            xs.clear();
            for i in 0..n {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                if (a[1] <= y) != (b[1] <= y) {
                    xs.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            for pair in xs.chunks(2) {
                if pair.len() < 2 {
                    continue;
                }
                let (xa, xb) = (pair[0].clamp(0.0, w as f32), pair[1].clamp(0.0, w as f32));
                if xb <= xa {
                    continue;
                }
                let (p0, p1) = (xa.floor() as usize, (xb.floor() as usize).min(w - 1));
                let base = row * w;
                if p0 == p1 {
                    cov[base + p0] += (xb - xa) * 0.25;
                } else {
                    cov[base + p0] += (p0 as f32 + 1.0 - xa) * 0.25;
                    for p in p0 + 1..p1 {
                        cov[base + p] += 0.25;
                    }
                    cov[base + p1] += (xb - p1 as f32) * 0.25;
                }
            }
        }
    }
    for c in cov.iter_mut() {
        *c = c.clamp(0.0, 1.0);
    }
    cov
}

fn box_blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return src.to_vec();
    }
    let inv = 1.0 / (2 * r + 1) as f32;
    let mut tmp = vec![0.0; w * h];
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut acc: f32 = (0..=r).map(|i| row[i.min(w - 1)]).sum::<f32>() + row[0] * r as f32;
        for x in 0..w {
            tmp[y * w + x] = acc * inv;
            acc += row[(x + r + 1).min(w - 1)] - row[x.saturating_sub(r)];
        }
    }
    let mut out = vec![0.0; w * h];
    for x in 0..w {
        let mut acc: f32 = (0..=r).map(|i| tmp[i.min(h - 1) * w + x]).sum::<f32>() + tmp[x] * r as f32;
        for y in 0..h {
            out[y * w + x] = acc * inv;
            acc += tmp[(y + r + 1).min(h - 1) * w + x] - tmp[y.saturating_sub(r) * w + x];
        }
    }
    out
}

fn soft(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    box_blur(&box_blur(&box_blur(src, w, h, r), w, h, r), w, h, r)
}

fn shifted(src: &[f32], w: usize, h: usize, dy: i32) -> Vec<f32> {
    let mut out = vec![0.0; w * h];
    for y in 0..h as i32 {
        let sy = y - dy;
        if sy >= 0 && sy < h as i32 {
            out[(y as usize) * w..(y as usize + 1) * w].copy_from_slice(&src[(sy as usize) * w..(sy as usize + 1) * w]);
        }
    }
    out
}

fn rgb(v: u32) -> [f32; 3] {
    [((v >> 16) & 255) as f32, ((v >> 8) & 255) as f32, (v & 255) as f32]
}

/// Straight-alpha RGBA covering the design area plus PAD. `upp` = design units per pixel.
pub fn rasterize(kind: ControllerKind, w: usize, h: usize, upp: f32) -> Vec<u8> {
    let f = Frame::of(kind);
    let to_px = |p: &P| [(f.x(p[0]) + PAD) / upp, (f.y(p[1]) + PAD) / upp];
    let body: Vec<P> = body_mm(kind).iter().map(to_px).collect();
    let b = fill(&body, w, h);
    let px = |design: f32| (design / upp).round().max(1.0) as usize;

    let mut layers: Vec<(Vec<f32>, [f32; 3], bool)> = Vec::new();
    let (shell, tp_col) = base_color(kind);
    for reg in regions(kind) {
        let poly: Vec<P> = reg.pts.iter().map(to_px).collect();
        let c: Vec<f32> = fill(&poly, w, h).iter().zip(&b).map(|(a, b)| a * b).collect();
        layers.push((c, rgb(reg.color), reg.seam));
    }
    if let Some(tp) = touchpad_mm(kind) {
        let poly: Vec<P> = tp.iter().map(to_px).collect();
        let c: Vec<f32> = fill(&poly, w, h).iter().zip(&b).map(|(a, b)| a * b).collect();
        layers.push((c, rgb(tp_col), true));
    }

    let shadow = soft(&shifted(&b, w, h, px(10.0) as i32), w, h, px(7.0));
    let rim_up = soft(&b.iter().zip(shifted(&b, w, h, px(2.5) as i32)).map(|(a, s)| (a - s).max(0.0)).collect::<Vec<_>>(), w, h, 1);
    let rim_down = soft(&b.iter().zip(shifted(&b, w, h, -(px(3.0) as i32))).map(|(a, s)| (a - s).max(0.0)).collect::<Vec<_>>(), w, h, px(1.5));
    let seams: Vec<Vec<f32>> = layers
        .iter()
        .map(|(c, _, seam)| if *seam { soft(&c.iter().map(|v| (v * (1.0 - v) * 4.0).clamp(0.0, 1.0)).collect::<Vec<_>>(), w, h, 1) } else { Vec::new() })
        .collect();
    let light_shell = rgb(shell).iter().sum::<f32>() / 3.0 > 128.0;

    let mut out = vec![0u8; w * h * 4];
    for i in 0..w * h {
        let cover = b[i];
        let sh = shadow[i] * 0.55;
        let a = cover + sh * (1.0 - cover);
        if a <= 0.001 {
            continue;
        }
        let mut col = rgb(shell);
        let mut seam = 0.0f32;
        for (k, (c, lc, _)) in layers.iter().enumerate() {
            for ch in 0..3 {
                col[ch] += (lc[ch] - col[ch]) * c[i];
            }
            if let Some(s) = seams[k].get(i) {
                seam = seam.max(*s);
            }
        }
        let y = (i / w) as f32 * upp - PAD;
        let grad = 1.03 - 0.06 * ((y - TOP) / 300.0).clamp(0.0, 1.0);
        let up = if light_shell { 18.0 } else { 26.0 };
        let light = rim_up[i] * up - rim_down[i] * 30.0 - seam * if light_shell { 60.0 } else { 18.0 };
        let k = cover / a;
        for ch in 0..3 {
            out[i * 4 + ch] = ((col[ch] * grad + light).clamp(0.0, 255.0) * k) as u8;
        }
        out[i * 4 + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
    }
    out
}

#[derive(Clone)]
struct Cached {
    key: (ControllerKind, u32),
    tex: TextureHandle,
}

/// Texture covering the design area plus PAD at `scale` points per design unit. `slot` keeps separate
/// caches for the main window and the overlay.
pub fn texture(ctx: &egui::Context, kind: ControllerKind, scale: f32, slot: &str) -> TextureHandle {
    let ppp = ctx.pixels_per_point();
    let full_w = DESIGN_W + PAD * 2.0;
    let full_h = DESIGN_H + PAD * 2.0;
    let w_px = ((full_w * scale * ppp) / 16.0).round().max(8.0) as u32 * 16;
    let key = (kind, w_px);
    let id = egui::Id::new(("padloom-body-texture", slot));
    if let Some(c) = ctx.data(|d| d.get_temp::<Cached>(id)) {
        if c.key == key {
            return c.tex;
        }
    }
    let upp = full_w / w_px as f32;
    let h_px = (full_h / upp).round() as usize;
    let rgba = rasterize(kind, w_px as usize, h_px, upp);
    let img = ColorImage::from_rgba_unmultiplied([w_px as usize, h_px], &rgba);
    let tex = ctx.load_texture(format!("controller-body-{slot}"), img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, Cached { key, tex: tex.clone() }));
    tex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_are_closed_and_have_grips() {
        for kind in [ControllerKind::PlayStation, ControllerKind::PlayStation4, ControllerKind::Xbox, ControllerKind::Nintendo] {
            let w = width_mm(kind);
            assert!(inside_body(kind, w / 2.0, 20.0), "{kind:?} centre");
            assert!(!inside_body(kind, w / 2.0, 95.0), "{kind:?} gap between grips");
            assert!(inside_body(kind, 12.0, 85.0) && inside_body(kind, w - 12.0, 85.0), "{kind:?} grips");
            assert!(!inside_body(kind, -1.0, 40.0) && !inside_body(kind, w + 1.0, 40.0), "{kind:?} sides");
        }
    }

    #[test]
    fn models_differ() {
        let a = body_mm(ControllerKind::PlayStation);
        let b = body_mm(ControllerKind::Xbox);
        assert_ne!(a.len(), 0);
        assert!(a.iter().zip(&b).any(|(p, q)| (p[0] - q[0]).abs() > 2.0 || (p[1] - q[1]).abs() > 2.0));
    }

    #[test]
    fn rasterizes_with_transparent_corners() {
        let img = rasterize(ControllerKind::PlayStation, 70, 46, 10.0);
        assert_eq!(img.len(), 70 * 46 * 4);
        assert_eq!(img[3], 0);
        let mid = (16 * 70 + 35) * 4;
        assert!(img[mid + 3] > 200);
    }
}
