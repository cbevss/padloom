//! Procedural app icon. Shared by build.rs (exe .ico) and the app (window, tray, sidebar logo).
//! A graphite squircle with two interlocking rings: two thumbsticks woven together, one white and
//! one violet, each passing over the other once (the "loom").

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    Rgb(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

fn hex(v: u32) -> Rgb {
    Rgb(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0)
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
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

fn ring(x: f32, y: f32, cx: f32, cy: f32, r: f32, w: f32) -> f32 {
    sd_circle(x, y, cx, cy, r).abs() - w
}

/// Renders the icon as straight-alpha RGBA8, `size` x `size`.
pub fn render(size: u32) -> Vec<u8> {
    let top = hex(0x2E3034);
    let bottom = hex(0x121315);
    let edge = hex(0x45484E);
    let violet_a = hex(0x9C8FFF);
    let violet_b = hex(0x6A55F5);
    let white = hex(0xF4F5F7);
    let s = size as f32;
    let px_unit = 1.0 / s;
    let cov = |d: f32| (0.5 - d / px_unit).clamp(0.0, 1.0);
    let (r, w) = (0.165, 0.042);
    let (lx, rx, cy) = (0.395, 0.605, 0.5);
    let mut out = Vec::with_capacity((size * size * 4) as usize);

    for yi in 0..size {
        for xi in 0..size {
            let x = (xi as f32 + 0.5) / s;
            let y = (yi as f32 + 0.5) / s;
            let mut c = [0.0f32; 4];

            // Tile: graphite, lit from above, with a fine lighter rim.
            let tile = sd_squircle(x, y, 0.46);
            let bg = lerp(top, bottom, ((y - 0.04) / 0.92).clamp(0.0, 1.0));
            over(&mut c, edge, cov(tile));
            over(&mut c, bg, cov(tile + px_unit.max(0.006)));

            let violet = lerp(violet_a, violet_b, (((x - 0.44) / 0.33 + (y - 0.33) / 0.66) * 0.5).clamp(0.0, 1.0));
            let dl = ring(x, y, lx, cy, r, w);
            let dr = ring(x, y, rx, cy, r, w);
            // A thin gap in the tile colour around whichever ring passes on top.
            let gap = 0.018;
            if y < cy {
                // Upper crossing: white over violet.
                over(&mut c, violet, cov(dr));
                over(&mut c, bg, cov(dl - gap));
                over(&mut c, white, cov(dl));
            } else {
                // Lower crossing: violet over white.
                over(&mut c, white, cov(dl));
                over(&mut c, bg, cov(dr - gap));
                over(&mut c, violet, cov(dr));
            }

            for v in c {
                out.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        }
    }
    out
}
