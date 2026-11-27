//! Procedural app icon. Shared by build.rs (exe .ico) and the app (window, tray, sidebar logo).
//! A violet squircle with a white gamepad glyph, a cut-out d-pad and two teal face buttons.

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

fn hex(v: u32) -> Rgb {
    Rgb(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0)
}

fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

fn smooth_union(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Superellipse "squircle" approximated as a distance in normalized units.
fn sd_squircle(px: f32, py: f32, r: f32) -> f32 {
    let n = 5.0_f32;
    let x = ((px - 0.5).abs() / r).max(1e-6);
    let y = ((py - 0.5).abs() / r).max(1e-6);
    let v = (x.powf(n) + y.powf(n)).powf(1.0 / n);
    (v - 1.0) * r
}

fn over(dst: &mut [f32; 4], c: Rgb, a: f32) {
    let out_a = a + dst[3] * (1.0 - a);
    if out_a <= 0.0 {
        return;
    }
    for (i, v) in [c.0, c.1, c.2].into_iter().enumerate() {
        dst[i] = (v * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
    }
    dst[3] = out_a;
}

/// Renders the icon as straight-alpha RGBA8, `size` x `size`.
pub fn render(size: u32) -> Vec<u8> {
    let top = hex(0x8B7BFF);
    let bottom = hex(0x4A34D6);
    let teal = hex(0x2EE6C5);
    let white = Rgb(1.0, 1.0, 1.0);
    let s = size as f32;
    let px_unit = 1.0 / s;
    let cov = |d: f32| (0.5 - d / px_unit).clamp(0.0, 1.0);
    let mut out = Vec::with_capacity((size * size * 4) as usize);

    for yi in 0..size {
        for xi in 0..size {
            let x = (xi as f32 + 0.5) / s;
            let y = (yi as f32 + 0.5) / s;
            let mut c = [0.0f32; 4];

            let bg_t = ((x * 0.35 + y) / 1.35).clamp(0.0, 1.0);
            let mut bg = lerp(top, bottom, bg_t);
            let glow = (1.0 - (((x - 0.3).powi(2) + (y - 0.22).powi(2)).sqrt() / 0.55)).clamp(0.0, 1.0);
            bg = lerp(bg, white, glow * glow * 0.18);
            over(&mut c, bg, cov(sd_squircle(x, y, 0.46)));

            let body = sd_round_box(x, y, 0.5, 0.5, 0.29, 0.13, 0.13);
            let grip_l = sd_circle(x, y, 0.315, 0.615, 0.115);
            let grip_r = sd_circle(x, y, 0.685, 0.615, 0.115);
            let pad = smooth_union(smooth_union(body, grip_l, 0.07), grip_r, 0.07);
            over(&mut c, white, cov(pad));

            let dpad_h = sd_round_box(x, y, 0.345, 0.5, 0.075, 0.024, 0.012);
            let dpad_v = sd_round_box(x, y, 0.345, 0.5, 0.024, 0.075, 0.012);
            over(&mut c, bg, cov(dpad_h.min(dpad_v)));

            let b1 = sd_circle(x, y, 0.625, 0.462, 0.034);
            let b2 = sd_circle(x, y, 0.695, 0.538, 0.034);
            over(&mut c, teal, cov(b1.min(b2)));

            for v in c {
                out.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        }
    }
    out
}
