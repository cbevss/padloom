//! Drawing the controller pictures, with the press glow at each button's marked spot. Only
//! Padloom's own pictures are drawn; a look of one's own comes from the Designer tab.

use super::controller::{PaintOpts, element_active};
use super::theme::*;
use crate::mapping::PadSnapshot;
use crate::model::*;
use crate::pictures::{self, Mark, Picture, PictureModel};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct TexSlot {
    tex: Option<egui::TextureHandle>,
    tried: Instant,
}

fn texture(ctx: &egui::Context, model: PictureModel, pic: &Picture, cutout: bool) -> Option<egui::TextureHandle> {
    let cutout = cutout && pic.cutout_file.is_some();
    let id = egui::Id::new(("picture_tex", model, pic.version, pic.file.clone(), cutout));
    if let Some(slot) = ctx.data(|d| d.get_temp::<TexSlot>(id)) {
        // A loaded texture is kept; a failed load is retried every 3 seconds.
        if slot.tex.is_some() || slot.tried.elapsed() < Duration::from_secs(3) {
            return slot.tex;
        }
    }
    let tex = match pictures::load_rgba(pic, model, cutout) {
        Ok(img) => {
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            Some(ctx.load_texture(format!("picture-{}-{}-{cutout}", model.slug(), pic.version), ci, egui::TextureOptions::LINEAR))
        }
        Err(msg) => {
            pictures::log(&msg);
            None
        }
    };
    ctx.data_mut(|d| d.insert_temp(id, TexSlot { tex: tex.clone(), tried: Instant::now() }));
    tex
}

/// Why this model's picture couldn't be loaded, if it couldn't.
fn fit(rect: Rect, size: Vec2) -> Rect {
    let s = (rect.width() / size.x).min(rect.height() / size.y);
    Rect::from_center_size(rect.center(), size * s)
}

fn spot(img: Rect, m: &Mark) -> (Pos2, f32) {
    (img.min + vec2(m.x * img.width(), m.y * img.height()), (m.r * img.width()).max(3.0))
}

/// Decoded picture pixels, cached alongside the texture, for working out button shapes.
fn pixels(ctx: &egui::Context, model: PictureModel, pic: &Picture) -> Option<Arc<image::RgbaImage>> {
    let id = egui::Id::new(("picture_px", model, pic.version, pic.file.clone()));
    if let Some(p) = ctx.data(|d| d.get_temp::<Option<Arc<image::RgbaImage>>>(id)) {
        return p;
    }
    let px = pictures::load_rgba(pic, model, false).ok().map(Arc::new);
    ctx.data_mut(|d| d.insert_temp(id, px.clone()));
    px
}

/// The stick cap as its own image (a disc of the marked size, taken from the picture), the area it
/// covers (fractions of the picture), and the colour around it, used to fill the gap when it moves.
fn stick_sprite(ctx: &egui::Context, model: PictureModel, pic: &Picture, key: &str, m: &Mark) -> Option<(Rect, egui::TextureHandle, Color32)> {
    let id = egui::Id::new(("picture_stick", model, pic.version, key.to_string()));
    if let Some(v) = ctx.data(|d| d.get_temp::<Option<(Rect, egui::TextureHandle, Color32)>>(id)) {
        return v;
    }
    let made = pixels(ctx, model, pic).and_then(|img| {
        let (w, h) = img.dimensions();
        let (cx, cy, r) = (m.x * w as f32, m.y * h as f32, (m.r * w as f32).max(3.0));
        let x0 = (cx - r).floor().max(0.0) as u32;
        let y0 = (cy - r).floor().max(0.0) as u32;
        let x1 = ((cx + r).ceil() as u32).min(w - 1);
        let y1 = ((cy + r).ceil() as u32).min(h - 1);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut rgba = Vec::with_capacity((bw * bh * 4) as usize);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let px = img.get_pixel(x, y);
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let a = (r + 0.5 - d).clamp(0.0, 1.0);
                rgba.extend_from_slice(&[px[0], px[1], px[2], (px[3] as f32 * a) as u8]);
            }
        }
        // Colour just outside the cap (the stick well / body), by median.
        let mut ch: [Vec<u8>; 3] = Default::default();
        let outer = r * 1.3;
        let (ox0, oy0) = ((cx - outer).max(0.0) as u32, (cy - outer).max(0.0) as u32);
        let (ox1, oy1) = (((cx + outer) as u32).min(w - 1), ((cy + outer) as u32).min(h - 1));
        for y in oy0..=oy1 {
            for x in ox0..=ox1 {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                let px = img.get_pixel(x, y);
                if d >= r * 1.04 && d <= outer && px[3] > 200 {
                    for c in 0..3 {
                        ch[c].push(px[c]);
                    }
                }
            }
        }
        let fill = if ch[0].is_empty() {
            Color32::from_rgb(20, 21, 24)
        } else {
            let med = |v: &mut Vec<u8>| {
                v.sort_unstable();
                v[v.len() / 2]
            };
            let (r_, g_, b_) = (med(&mut ch[0]), med(&mut ch[1]), med(&mut ch[2]));
            Color32::from_rgb(r_, g_, b_)
        };
        let ci = egui::ColorImage::from_rgba_unmultiplied([bw as usize, bh as usize], &rgba);
        let tex = ctx.load_texture(format!("stick-{}-{key}-{}", model.slug(), pic.version), ci, egui::TextureOptions::LINEAR);
        let area = Rect::from_min_size(Pos2::new(x0 as f32 / w as f32, y0 as f32 / h as f32), vec2(bw as f32 / w as f32, bh as f32 / h as f32));
        Some((area, tex, fill))
    });
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

/// The shape of the button under a mark, as a white mask texture plus the area it covers
/// (fractions of the picture). Grown from the colour at the middle of the mark, stopping at the
/// button's outline; holes such as printed symbols are filled in.
fn mask(ctx: &egui::Context, model: PictureModel, pic: &Picture, key: &str, m: &Mark) -> Option<(Rect, egui::TextureHandle)> {
    let id = egui::Id::new(("picture_mask", model, pic.version, key.to_string()));
    if let Some(v) = ctx.data(|d| d.get_temp::<Option<(Rect, egui::TextureHandle)>>(id)) {
        return v;
    }
    let made = pixels(ctx, model, pic).and_then(|img| {
        let (w, h) = img.dimensions();
        let wide = key == pictures::element_key(Element::Button(Btn::Touchpad));
        let alpha = match &m.poly {
            Some(poly) => {
                let pts: Vec<[f32; 2]> = poly.iter().map(|p| [p[0] * w as f32, p[1] * h as f32]).collect();
                pictures::polygon_mask(&pts, w, h)?
            }
            None => {
                let (cx, cy, r) = (m.x * w as f32, m.y * h as f32, m.r * w as f32);
                // The built-in home buttons carry the Padloom logo: all of it lights up.
                let logo = if key == pictures::element_key(Element::Button(Btn::Guide)) && pictures::is_bundled(pic) { pictures::logo_mask(&img, cx, cy, r) } else { None };
                match logo {
                    Some(v) => v,
                    None => pictures::button_mask(&img, cx, cy, r, wide)?,
                }
            }
        };
        let (x0, y0, mw, mh, a) = alpha;
        let rgba: Vec<u8> = a.iter().flat_map(|v| [255, 255, 255, *v]).collect();
        let ci = egui::ColorImage::from_rgba_unmultiplied([mw as usize, mh as usize], &rgba);
        let tex = ctx.load_texture(format!("mask-{}-{key}-{}", model.slug(), pic.version), ci, egui::TextureOptions::LINEAR);
        let r = Rect::from_min_size(Pos2::new(x0 as f32 / w as f32, y0 as f32 / h as f32), vec2(mw as f32 / w as f32, mh as f32 / h as f32));
        Some((r, tex))
    });
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

/// The controller's picture, for showing small.
pub fn base_texture(ctx: &egui::Context, kind: crate::model::ControllerKind, edge: bool, cutout: bool) -> Option<egui::TextureHandle> {
    let model = PictureModel::from_kind(kind, edge);
    texture(ctx, model, &pictures::bundled(model), cutout)
}

/// Where the controller picture sits when drawn into `rect`, for placing things on it.
pub fn image_rect(ctx: &egui::Context, rect: Rect, kind: crate::model::ControllerKind, edge: bool, cutout: bool) -> Option<Rect> {
    let model = PictureModel::from_kind(kind, edge);
    let tex = texture(ctx, model, &pictures::bundled(model), cutout)?;
    Some(fit(rect, tex.size_vec2()))
}

pub fn paint(ui: &egui::Ui, rect: Rect, set: Option<&Set>, snap: &PadSnapshot, model: PictureModel, opts: &PaintOpts) {
    let pic = pictures::bundled(model);
    let Some(tex) = texture(ui.ctx(), model, &pic, opts.cutout) else { return };
    let pic = &pic;
    let img = fit(rect, tex.size_vec2());
    let p = ui.painter_at(rect.expand(24.0));
    // A design from the Designer tab: its tint on the picture, its layers over it (under the
    // sticks and the press lights, so those still show).
    let design = crate::design::active();
    let tint = design.as_ref().map_or(Color32::WHITE, |d| {
        let [r, g, b] = d.tint_rgb();
        Color32::from_rgb(r, g, b)
    });
    p.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint);
    if let Some(d) = &design {
        super::designer::paint_design(ui, &ui.painter_at(rect), img, d, model);
    }
    let click = ui.input(|i| if i.pointer.primary_clicked() { i.pointer.interact_pos() } else { None }).filter(|p| rect.contains(*p) && opts.slot == "main");
    for e in pictures::markable(model) {
        let Some(m) = pic.marks.get(&pictures::element_key(e)) else { continue };
        let (c, r) = spot(img, m);
        if click.is_some_and(|pt| pt.distance(c) <= r.max(10.0)) {
            // Clicking a part of the controller opens its settings.
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("picture-picked"), e));
        }
        let a = element_active(set, snap, e);
        if let Element::Stick(s) = e {
            // Tilting only moves the cap; clicking (L3/R3) pushes it in slightly and lights it up.
            let [sx, sy] = if opts.move_sticks { snap.sticks[s.idx()] } else { [0.0, 0.0] };
            let click = if s == Side::Left { Btn::LStick } else { Btn::RStick };
            let pushed = snap.buttons[click.index()];
            let level = super::controller::flash(ui.ctx(), opts.slot, Element::Button(click), if pushed { 1.0 } else { 0.0 });
            let mut cap_at = (c, r);
            if sx.abs() > 0.02 || sy.abs() > 0.02 || pushed {
                if let Some((area, sprite, fill)) = stick_sprite(ui.ctx(), model, pic, &pictures::element_key(e), m) {
                    // Cover the cap where it sits in the picture with the colour around it, then draw it moved.
                    p.circle_filled(c, r * 1.08, fill);
                    // A skin's ring around the stick sits right where that cover goes: put the
                    // skin back over it, so the ring stays whole while the stick is held over.
                    if let Some(skin) = design.as_ref().and_then(|d| super::designer::skin_texture(ui.ctx(), &d.skin, model)) {
                        let mut mesh = egui::Mesh::with_texture(skin.id());
                        let uv = |pt: Pos2| Pos2::new((pt.x - img.min.x) / img.width(), (pt.y - img.min.y) / img.height());
                        mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: uv(c), color: Color32::WHITE });
                        for i in 0..=48u32 {
                            let a = i as f32 * std::f32::consts::TAU / 48.0;
                            let pt = c + vec2(a.cos(), a.sin()) * r * 1.08;
                            mesh.vertices.push(egui::epaint::Vertex { pos: pt, uv: uv(pt), color: Color32::WHITE });
                            if i > 0 {
                                mesh.indices.extend([0, i, i + 1]);
                            }
                        }
                        p.add(egui::Shape::mesh(mesh));
                    }
                    let scale = if pushed { 0.9 } else { 1.0 };
                    let size = vec2(area.width() * img.width(), area.height() * img.height()) * scale;
                    let centre = c + vec2(sx, -sy) * r * 0.32;
                    p.circle_filled(centre + vec2(0.0, r * 0.06), size.x * 0.5, Color32::from_black_alpha(70));
                    p.image(sprite.id(), Rect::from_center_size(centre, size), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint);
                    cap_at = (centre, size.x * 0.5);
                }
            }
            if level > 0.0 {
                p.circle_filled(cap_at.0, cap_at.1 * 0.96, opts.glow.gamma_multiply(0.85 * level));
            }
            if opts.target == Some(e) {
                let t = ui.input(|i| i.time) as f32;
                let pulse = 0.5 + 0.5 * (t * 4.0).sin();
                p.circle_stroke(c, r + 3.0 + pulse * 3.0, Stroke::new(2.0_f32, pal().teal));
                ui.ctx().request_repaint();
            }
            continue;
        }
        if matches!(e, Element::Button(Btn::LStick) | Element::Button(Btn::RStick)) {
            continue;
        }
        let mut level = super::controller::flash(ui.ctx(), opts.slot, e, a);
        let mut glow = opts.glow;
        // The DualSense's mute button has an orange light of its own: it shows orange when
        // pressed, and stays lit for as long as the controller's light is on.
        if e == Element::Button(Btn::Misc1) && matches!(model, PictureModel::DualSense | PictureModel::DualSenseEdge) {
            glow = Color32::from_rgb(255, 146, 30);
            if crate::mutelight::on() {
                level = 1.0;
            }
        }
        if level > 0.0 {
            let key = pictures::element_key(e);
            match mask(ui.ctx(), model, pic, &key, m) {
                Some((area, tex)) => {
                    let dst = Rect::from_min_size(img.min + vec2(area.min.x * img.width(), area.min.y * img.height()), vec2(area.width() * img.width(), area.height() * img.height()));
                    p.image(tex.id(), dst, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), glow.gamma_multiply(0.85 * level));
                }
                None => {
                    p.circle_filled(c, r, glow.gamma_multiply(0.85 * level));
                }
            }
        }
        if opts.target == Some(e) {
            let t = ui.input(|i| i.time) as f32;
            let pulse = 0.5 + 0.5 * (t * 4.0).sin();
            p.circle_stroke(c, r + 3.0 + pulse * 3.0, Stroke::new(2.0_f32, pal().teal));
            ui.ctx().request_repaint();
        }
    }
}
