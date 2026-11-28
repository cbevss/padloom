//! Controller body silhouettes per model, rasterized from signed distance fields into a cached texture.
//! Shapes are drawn in the diagram's 640x380 design space so the buttons drawn on top line up.

use crate::model::ControllerKind;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

pub const PAD: f32 = 30.0;
const DESIGN_W: f32 = 640.0;
const DESIGN_H: f32 = 380.0;

fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn sd_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let (pax, pay, bax, bay) = (px - ax, py - ay, bx - ax, by - ay);
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);
    let (dx, dy) = (pax - bax * h, pay - bay * h);
    (dx * dx + dy * dy).sqrt() - r
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Smooth subtraction of b from a.
fn ssub(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, b, k)
}

fn mirror_x(px: f32) -> f32 {
    if px > 320.0 { 640.0 - px } else { px }
}

/// Body outline. Negative inside. Every model is mirror-symmetric about x = 320.
pub fn body_sdf(kind: ControllerKind, px: f32, py: f32) -> f32 {
    let mx = mirror_x(px);
    match kind {
        ControllerKind::Xbox => {
            let top = sd_round_box(px, py, 320.0, 168.0, 196.0, 74.0, 74.0);
            let grip = sd_capsule(mx, py, 196.0, 190.0, 176.0, 296.0, 66.0);
            let center = sd_round_box(px, py, 320.0, 240.0, 112.0, 56.0, 44.0);
            ssub(smin(smin(top, grip, 46.0), center, 30.0), sd_circle(px, py, 320.0, 358.0, 64.0), 26.0)
        }
        // Measured from a DualSense front view, scaled 1.5x around x = 320 with the top edge at y = 96:
        // wide shoulders, long near-vertical grips, a center section that drops low between them.
        ControllerKind::PlayStation => {
            let top = sd_round_box(px, py, 320.0, 170.0, 194.0, 74.0, 64.0);
            // Tapered grip: full width under the shoulder, narrowing toward a rounded tip that leans out.
            let grip = smin(sd_capsule(mx, py, 177.0, 206.0, 174.0, 306.0, 45.0), sd_circle(mx, py, 180.0, 196.0, 52.0), 40.0);
            let center = sd_round_box(px, py, 320.0, 258.0, 104.0, 44.0, 40.0);
            ssub(smin(smin(top, grip, 34.0), center, 30.0), sd_circle(px, py, 320.0, 380.0, 82.0), 22.0)
        }
        // DualShock 4: same footprint family, slightly shorter and stubbier grips.
        ControllerKind::PlayStation4 => {
            let top = sd_round_box(px, py, 320.0, 170.0, 190.0, 72.0, 56.0);
            let grip = smin(sd_capsule(mx, py, 180.0, 204.0, 178.0, 298.0, 46.0), sd_circle(mx, py, 182.0, 194.0, 52.0), 40.0);
            let center = sd_round_box(px, py, 320.0, 258.0, 100.0, 40.0, 36.0);
            ssub(smin(smin(top, grip, 32.0), center, 26.0), sd_circle(px, py, 320.0, 376.0, 82.0), 22.0)
        }
        ControllerKind::Nintendo => {
            let top = sd_round_box(px, py, 320.0, 166.0, 204.0, 76.0, 76.0);
            let grip = sd_capsule(mx, py, 205.0, 200.0, 196.0, 292.0, 64.0);
            let center = sd_round_box(px, py, 320.0, 240.0, 112.0, 56.0, 46.0);
            ssub(smin(smin(top, grip, 50.0), center, 32.0), sd_circle(px, py, 320.0, 358.0, 64.0), 28.0)
        }
    }
}

/// The DualSense's black lower center. Negative inside.
fn panel_sdf(kind: ControllerKind, px: f32, py: f32) -> Option<f32> {
    match kind {
        // Black lower center: starts under the touchpad and flows down between the grips.
        ControllerKind::PlayStation => {
            // Straight edge under the touchpad, wraps around each stick, narrows into the bottom notch.
            let neck = sd_round_box(px, py, 320.0, 186.0, 90.0, 14.0, 6.0);
            let sticks = sd_circle(mirror_x(px), py, 228.0, 216.0, 48.0);
            let lower = sd_round_box(px, py, 320.0, 282.0, 104.0, 92.0, 52.0);
            Some(smin(smin(neck, sticks, 30.0), lower, 50.0))
        }
        _ => None,
    }
}

/// Touchpad rectangle (x0, y0, x1, y1) in design space; shared with the diagram's hit area.
pub fn touchpad_rect(kind: ControllerKind) -> Option<(f32, f32, f32, f32)> {
    match kind {
        ControllerKind::PlayStation => Some((230.0, 89.0, 410.0, 176.0)),
        ControllerKind::PlayStation4 => Some((244.0, 96.0, 396.0, 172.0)),
        _ => None,
    }
}

/// Raised touchpad surface on PlayStation controllers. Negative inside.
pub fn touchpad_sdf(kind: ControllerKind, px: f32, py: f32) -> Option<f32> {
    let (x0, y0, x1, y1) = touchpad_rect(kind)?;
    let r = if kind == ControllerKind::PlayStation { 14.0 } else { 10.0 };
    Some(sd_round_box(px, py, (x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0, r))
}

#[derive(Clone, Copy)]
struct Tones {
    main: [f32; 3],
    panel: [f32; 3],
    touchpad: [f32; 3],
    outline: f32,
}

fn tones(kind: ControllerKind) -> Tones {
    let c = |r: u8, g: u8, b: u8| [r as f32, g as f32, b as f32];
    match kind {
        ControllerKind::Xbox => Tones { main: c(0x2A, 0x2C, 0x32), panel: c(0x2A, 0x2C, 0x32), touchpad: c(0, 0, 0), outline: 0x4A as f32 },
        ControllerKind::PlayStation => Tones { main: c(0xDF, 0xE2, 0xEA), panel: c(0x22, 0x24, 0x2B), touchpad: c(0xEC, 0xEE, 0xF3), outline: 0x8A as f32 },
        ControllerKind::PlayStation4 => Tones { main: c(0x26, 0x28, 0x2F), panel: c(0x26, 0x28, 0x2F), touchpad: c(0x1C, 0x1E, 0x24), outline: 0x48 as f32 },
        ControllerKind::Nintendo => Tones { main: c(0x30, 0x32, 0x39), panel: c(0x30, 0x32, 0x39), touchpad: c(0, 0, 0), outline: 0x50 as f32 },
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rasterizes the body into straight-alpha RGBA covering the design area plus `PAD` on every side.
/// `units_per_px` is design units per output pixel.
pub fn rasterize(kind: ControllerKind, w: usize, h: usize, units_per_px: f32) -> Vec<u8> {
    let t = tones(kind);
    let mut out = vec![0u8; w * h * 4];
    let aa = units_per_px;
    for yi in 0..h {
        for xi in 0..w {
            let px = (xi as f32 + 0.5) * units_per_px - PAD;
            let py = (yi as f32 + 0.5) * units_per_px - PAD;
            let d = body_sdf(kind, px, py);
            let i = (yi * w + xi) * 4;

            // Soft drop shadow below the body.
            let mut shadow_a = 0.0;
            if d > -aa {
                let ds = body_sdf(kind, px, py - 12.0);
                shadow_a = 0.42 * (1.0 - smoothstep(-6.0, 26.0, ds));
            }

            let cover = (0.5 - d / aa).clamp(0.0, 1.0);
            let mut col = t.main;
            if let Some(pd) = panel_sdf(kind, px, py) {
                let k = (0.5 - pd / aa).clamp(0.0, 1.0);
                for c in 0..3 {
                    col[c] += (t.panel[c] - col[c]) * k;
                }
            }
            if let Some(td) = touchpad_sdf(kind, px, py) {
                // Raised pad: a darker seam around it and a faint shadow below.
                let k = (0.5 - td / aa).clamp(0.0, 1.0);
                let seam = (1.0 - (td + 0.8).abs() / (aa.max(0.8) * 1.4)).clamp(0.0, 1.0);
                let below = if td > 0.0 { (1.0 - td / 5.0).clamp(0.0, 1.0) * 0.12 } else { 0.0 };
                for c in 0..3 {
                    col[c] += (t.touchpad[c] - col[c]) * k;
                    col[c] *= 1.0 - seam * 0.28 - below;
                }
            }
            // Gentle top-to-bottom falloff.
            let shade = 1.0 + 0.10 * (1.0 - (py / DESIGN_H).clamp(0.0, 1.0)) - 0.06;
            for c in col.iter_mut() {
                *c *= shade;
            }
            // Bevel: light from above on the rim.
            if d > -9.0 && cover > 0.0 {
                let e = 0.75;
                let ny = body_sdf(kind, px, py + e) - body_sdf(kind, px, py - e);
                let nx = body_sdf(kind, px + e, py) - body_sdf(kind, px - e, py);
                let len = (nx * nx + ny * ny).sqrt().max(1e-4);
                let light = -(ny / len) * 0.85 - (nx / len) * 0.15;
                let rim = (1.0 - (-d / 9.0)).clamp(0.0, 1.0).powf(1.6);
                let amt = light * rim * 26.0;
                for c in col.iter_mut() {
                    *c += amt;
                }
            }
            // Thin outline.
            let line = (1.0 - (d + 1.0).abs() / (aa.max(0.8) * 1.2)).clamp(0.0, 1.0);
            for c in col.iter_mut() {
                *c += (t.outline - *c) * line * 0.6;
            }

            let a = cover + shadow_a * (1.0 - cover);
            if a <= 0.0 {
                continue;
            }
            let body_part = cover / a;
            for c in 0..3 {
                out[i + c] = (col[c] * body_part).clamp(0.0, 255.0) as u8;
            }
            out[i + 3] = (a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[derive(Clone)]
struct Cached {
    key: (ControllerKind, u32),
    tex: TextureHandle,
}

/// Returns a texture covering the design area plus PAD, sized for `scale` points per design unit.
pub fn texture(ctx: &egui::Context, kind: ControllerKind, scale: f32) -> TextureHandle {
    let ppp = ctx.pixels_per_point();
    let full_w = DESIGN_W + PAD * 2.0;
    let full_h = DESIGN_H + PAD * 2.0;
    let w_px = ((full_w * scale * ppp) / 8.0).round().max(8.0) as u32 * 8;
    let key = (kind, w_px);
    let id = egui::Id::new("padloom-body-texture");
    if let Some(c) = ctx.data(|d| d.get_temp::<Cached>(id)) {
        if c.key == key {
            return c.tex;
        }
    }
    let units_per_px = full_w / w_px as f32;
    let h_px = (full_h / units_per_px).round() as usize;
    let rgba = rasterize(kind, w_px as usize, h_px, units_per_px);
    let img = ColorImage::from_rgba_unmultiplied([w_px as usize, h_px], &rgba);
    let tex = ctx.load_texture("controller-body", img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, Cached { key, tex: tex.clone() }));
    tex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_sit_on_the_body() {
        // Element centers used by the diagram must be inside every silhouette.
        let pts: &[(ControllerKind, &[(f32, f32)])] = &[
            (ControllerKind::Xbox, &[(210.0, 168.0), (262.0, 290.0), (378.0, 290.0), (430.0, 168.0), (475.0, 168.0)]),
            (ControllerKind::Nintendo, &[(210.0, 168.0), (262.0, 290.0), (378.0, 290.0), (430.0, 168.0)]),
            (ControllerKind::PlayStation, &[(164.0, 160.0), (228.0, 246.0), (412.0, 246.0), (466.0, 160.0), (494.0, 160.0), (170.0, 340.0)]),
            (ControllerKind::PlayStation4, &[(164.0, 160.0), (228.0, 246.0), (412.0, 246.0), (466.0, 160.0), (494.0, 160.0)]),
        ];
        for (kind, list) in pts {
            for &(x, y) in *list {
                assert!(body_sdf(*kind, x, y) < 0.0, "{kind:?} ({x},{y}) outside body");
            }
            assert!(body_sdf(*kind, 320.0, 375.0) > 0.0, "{kind:?} notch missing");
        }
    }

    #[test]
    fn rasterizes_with_transparent_corners() {
        let img = rasterize(ControllerKind::PlayStation, 70, 44, 10.0);
        assert_eq!(img.len(), 70 * 44 * 4);
        assert_eq!(img[3], 0);
        let mid = (22 * 70 + 35) * 4;
        assert_eq!(img[mid + 3], 255);
    }
}
