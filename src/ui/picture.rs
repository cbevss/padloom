//! Drawing user pictures (with press glow at the marked spots), the "Controller pictures" settings
//! card, and the Mark buttons walkthrough.

use super::App;
use super::controller::{PaintOpts, element_active};
use super::theme::*;
use crate::mapping::PadSnapshot;
use crate::model::*;
use crate::pictures::{self, Mark, Picture, PictureModel, Pictures};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Cache {
    pics: Arc<Pictures>,
    stamp: Option<std::time::SystemTime>,
    checked: Instant,
    /// Why the index couldn't be read, if it couldn't. Failed reads are retried, never kept.
    error: Option<String>,
}

/// The picture index, re-read when the file changes (checked at most once a second). A read that
/// fails is retried on the next check instead of being remembered.
pub fn cached(ctx: &egui::Context) -> Arc<Pictures> {
    let id = egui::Id::new("pictures_cache");
    let now = Instant::now();
    let cur: Option<Cache> = ctx.data(|d| d.get_temp(id));
    if let Some(c) = &cur {
        if now.duration_since(c.checked) < Duration::from_secs(1) {
            return c.pics.clone();
        }
    }
    let stamp = pictures::stamp();
    let (pics, stamp, error) = match &cur {
        Some(c) if c.error.is_none() && c.stamp == stamp => (c.pics.clone(), stamp, None),
        _ => match pictures::try_load() {
            Ok(p) => (Arc::new(p), stamp, None),
            Err(e) => {
                if cur.as_ref().and_then(|c| c.error.as_ref()) != Some(&e) {
                    pictures::log(&e);
                }
                (cur.as_ref().map(|c| c.pics.clone()).unwrap_or_default(), None, Some(e))
            }
        },
    };
    ctx.data_mut(|d| d.insert_temp(id, Cache { pics: pics.clone(), stamp, checked: now, error }));
    pics
}

/// Why the picture index couldn't be read, if it couldn't.
pub fn index_error(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<Cache>(egui::Id::new("pictures_cache"))).and_then(|c| c.error)
}

/// Forces the next [`cached`] call to re-read the index (after this process changed it).
pub fn invalidate(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Cache>(egui::Id::new("pictures_cache")));
}

#[derive(Clone)]
struct TexSlot {
    tex: Option<egui::TextureHandle>,
    error: Option<String>,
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
    let (tex, error) = match pictures::load_rgba(pic, model, cutout) {
        Ok(img) => {
            let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            (Some(ctx.load_texture(format!("picture-{}-{}-{cutout}", model.slug(), pic.version), ci, egui::TextureOptions::LINEAR)), None)
        }
        Err(msg) => {
            pictures::log(&msg);
            (None, Some(msg))
        }
    };
    ctx.data_mut(|d| d.insert_temp(id, TexSlot { tex: tex.clone(), error, tried: Instant::now() }));
    tex
}

/// Why this model's picture couldn't be loaded, if it couldn't.
fn texture_error(ctx: &egui::Context, model: PictureModel, pic: &Picture) -> Option<String> {
    let id = egui::Id::new(("picture_tex", model, pic.version, pic.file.clone(), false));
    ctx.data(|d| d.get_temp::<TexSlot>(id)).and_then(|s| s.error)
}

/// Rect the picture occupies when fitted (aspect kept) into `rect`.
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

/// Draws the controller: the user's own picture for this model if they set one (and it loads),
/// otherwise the built-in picture.
/// The controller's own picture, for showing small.
pub fn base_texture(ctx: &egui::Context, kind: crate::model::ControllerKind, edge: bool, cutout: bool) -> Option<egui::TextureHandle> {
    let model = PictureModel::from_kind(kind, edge);
    let pics = cached(ctx);
    pics.models.get(&model).and_then(|p| texture(ctx, model, p, cutout)).or_else(|| texture(ctx, model, &pictures::bundled(model), cutout))
}

/// Where the controller picture sits when drawn into `rect`, for placing things on it.
pub fn image_rect(ctx: &egui::Context, rect: Rect, kind: crate::model::ControllerKind, edge: bool, cutout: bool) -> Option<Rect> {
    let model = PictureModel::from_kind(kind, edge);
    let pics = cached(ctx);
    let tex = pics.models.get(&model).and_then(|p| texture(ctx, model, p, cutout)).or_else(|| texture(ctx, model, &pictures::bundled(model), cutout))?;
    Some(fit(rect, tex.size_vec2()))
}

pub fn paint(ui: &egui::Ui, rect: Rect, set: Option<&Set>, snap: &PadSnapshot, model: PictureModel, opts: &PaintOpts) {
    let pics = cached(ui.ctx());
    let own = pics.models.get(&model).and_then(|p| texture(ui.ctx(), model, p, opts.cutout).map(|t| (p.clone(), t)));
    let (pic, tex) = match own {
        Some(v) => v,
        None => {
            let p = pictures::bundled(model);
            match texture(ui.ctx(), model, &p, opts.cutout) {
                Some(t) => (p, t),
                None => return,
            }
        }
    };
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

/// Mark buttons walkthrough state.
pub struct MarkWizard {
    pub model: PictureModel,
    pub steps: Vec<Element>,
    pub step: usize,
    pub marks: std::collections::BTreeMap<String, Mark>,
    pub size: f32,
    /// Corners clicked so far for an outlined part (the touchpad).
    pub corners: Vec<[f32; 2]>,
}

impl MarkWizard {
    pub fn new(model: PictureModel, existing: &Picture) -> Self {
        let size = existing.marks.values().next().map(|m| m.r).unwrap_or(0.035);
        Self { model, steps: pictures::markable(model), step: 0, marks: existing.marks.clone(), size, corners: Vec::new() }
    }
}

impl App {
    pub(super) fn pictures_card(&mut self, ui: &mut egui::Ui) {
        let pics = cached(ui.ctx());
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Controller pictures");
            ui.label(RichText::new("Use your own picture for any controller, in the Controller tab and the overlay. Import a PNG, JPEG or WebP from a file or a link, then mark the buttons so presses light up. Your picture is kept exactly as it is; if it has a plain backdrop, the overlay can show it without one (Overlay tab).").size(12.0).color(pal().muted));
            ui.add_space(6.0);
            if let Some(e) = index_error(ui.ctx()) {
                ui.add(egui::Label::new(RichText::new(format!("Pictures couldn't be read: {e}")).size(12.0).color(pal().danger)).wrap());
            }
            for model in PictureModel::ALL {
                let pic = pics.models.get(&model);
                ui.separator();
                ui.horizontal(|ui| {
                    // Thumbnail
                    let (r, _) = ui.allocate_exact_size(vec2(64.0, 40.0), Sense::hover());
                    ui.painter().rect_filled(r, Rounding::same(6.0), pal().card_hi);
                    let default_pic = pictures::bundled(model);
                    if let Some(tex) = texture(ui.ctx(), model, pic.unwrap_or(&default_pic), false) {
                        ui.painter().image(tex.id(), fit(r.shrink(3.0), tex.size_vec2()), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(model.label()).family(semibold()));
                        let status = match pic {
                            None => "Default picture".to_string(),
                            Some(p) => {
                                let total = pictures::markable(model).len();
                                let done = pictures::markable(model).iter().filter(|e| p.marks.contains_key(&pictures::element_key(**e))).count();
                                if done == 0 { "Your picture · buttons not marked yet".to_string() } else { format!("Your picture · {done} of {total} buttons marked") }
                            }
                        };
                        ui.label(RichText::new(status).size(12.0).color(if pic.is_some() { pal().teal } else { pal().faint }));
                        if let Some(e) = pic.and_then(|p| texture_error(ui.ctx(), model, p)) {
                            ui.add(egui::Label::new(RichText::new(e).size(11.0).color(pal().danger)).wrap());
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pic.is_some() {
                            if ui.add(egui::Button::new(RichText::new("Use default").color(pal().danger)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, pal().border))).clicked() {
                                let mut all = (*pics).clone();
                                match pictures::remove(&mut all, model) {
                                    Ok(()) => self.notify(format!("{} uses the default picture again", model.label()), false),
                                    Err(e) => self.notify(e, true),
                                }
                                invalidate(ui.ctx());
                            }
                            if ui.add(primary_button("Mark buttons")).clicked() {
                                self.mark = Some(MarkWizard::new(model, pic.unwrap()));
                            }
                        }
                        if ui.add(ghost_button("From link")).clicked() {
                            self.pic_ui.link_for = if self.pic_ui.link_for == Some(model) { None } else { Some(model) };
                        }
                        if ui.add(ghost_button("From file")).clicked() {
                            if let Some(path) = crate::platform::open_image_dialog(self.hwnd.load(std::sync::atomic::Ordering::Relaxed)) {
                                match std::fs::read(&path) {
                                    Ok(bytes) => self.import_picture(ui.ctx(), model, &bytes),
                                    Err(e) => self.notify(format!("Can't read {}: {e}", path.display()), true),
                                }
                            }
                        }
                    });
                });
                if self.pic_ui.link_for == Some(model) {
                    ui.horizontal(|ui| {
                        let w = ui.available_width() - 90.0;
                        let r = ui.add(egui::TextEdit::singleline(&mut self.pic_ui.link).hint_text("https://… link to a PNG, JPEG or WebP").desired_width(w));
                        let go = ui.add_enabled(!self.pic_ui.busy, primary_button("Import")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        if go && !self.pic_ui.link.trim().is_empty() {
                            self.start_link_import(ui.ctx(), model);
                        }
                    });
                    if self.pic_ui.busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Downloading…").size(12.0).color(pal().muted));
                        });
                    }
                }
            }
        });
        self.poll_link_import(ui.ctx());
    }

    fn import_picture(&mut self, ctx: &egui::Context, model: PictureModel, bytes: &[u8]) {
        let result = pictures::process(bytes).and_then(|im| {
            let mut all = pictures::load();
            pictures::store(&mut all, model, &im, false)
        });
        invalidate(ctx);
        match result {
            Ok(()) => {
                self.pic_ui.link_for = None;
                self.pic_ui.link.clear();
                self.notify(format!("Picture set for {}. Mark its buttons so presses light up.", model.label()), false);
                let pics = cached(ctx);
                if let Some(p) = pics.models.get(&model) {
                    self.mark = Some(MarkWizard::new(model, p));
                }
            }
            Err(e) => self.notify(e, true),
        }
    }

    fn start_link_import(&mut self, ctx: &egui::Context, model: PictureModel) {
        let url = self.pic_ui.link.trim().to_string();
        let slot = self.pic_ui.download.clone();
        self.pic_ui.busy = true;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = pictures::download(&url);
            if let Ok(mut s) = slot.lock() {
                *s = Some((model, r));
            }
            ctx.request_repaint();
        });
    }

    fn poll_link_import(&mut self, ctx: &egui::Context) {
        let done = self.pic_ui.download.lock().ok().and_then(|mut s| s.take());
        if let Some((model, r)) = done {
            self.pic_ui.busy = false;
            match r {
                Ok(bytes) => self.import_picture(ctx, model, &bytes),
                Err(e) => self.notify(e, true),
            }
        }
    }

    /// Full-window walkthrough: click each button on the picture.
    pub(super) fn mark_wizard_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.mark.take() else { return };
        let pics = cached(ctx);
        let Some(pic) = pics.models.get(&w.model).cloned() else { return };
        let Some(tex) = texture(ctx, w.model, &pic, false) else { return };
        let kind = w.model.kind();
        let mut close = false;
        let mut save = false;

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("mark_scrim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
        });
        egui::Area::new(egui::Id::new("mark_dialog")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            egui::Frame::none().fill(pal().card).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(20.0)).show(ui, |ui| {
                let max = (screen.size() - vec2(120.0, 150.0)).max(vec2(320.0, 240.0));
                let width = max.x.min(900.0);
                ui.set_width(width);
                let done_all = w.step >= w.steps.len();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Mark buttons · {}", w.model.label())).size(17.0).family(semibold()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{} / {}", (w.step + 1).min(w.steps.len()), w.steps.len())).color(pal().muted));
                    });
                });
                let current = w.steps.get(w.step).copied();
                let outlined = current == Some(Element::Button(Btn::Touchpad));
                ui.label(match current {
                    Some(e) if outlined => RichText::new(format!("Click the 4 corners of the {} ({} of 4)", e.label(kind), w.corners.len() + 1)).color(pal().accent).family(semibold()),
                    Some(e) => RichText::new(format!("Click the middle of {} on the picture", e.label(kind))).color(pal().accent).family(semibold()),
                    None => RichText::new("All done. Save to use these spots.").color(pal().teal).family(semibold()),
                });

                let area_h = (max.y - 140.0).min(width * tex.size_vec2().y / tex.size_vec2().x).max(200.0);
                let (area, resp) = ui.allocate_exact_size(vec2(width, area_h), Sense::click());
                let p = ui.painter_at(area);
                p.rect_filled(area, Rounding::same(10.0), pal().extreme);
                let img = fit(area.shrink(10.0), tex.size_vec2());
                p.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                let to_screen = |q: [f32; 2]| img.min + vec2(q[0] * img.width(), q[1] * img.height());
                for (i, e) in w.steps.iter().enumerate() {
                    if let Some(m) = w.marks.get(&pictures::element_key(*e)) {
                        let is_cur = i == w.step;
                        let stroke = Stroke::new(if is_cur { 2.5_f32 } else { 1.5_f32 }, if is_cur { pal().accent } else { pal().teal.gamma_multiply(0.7) });
                        match &m.poly {
                            Some(poly) => {
                                p.add(egui::Shape::closed_line(poly.iter().map(|q| to_screen(*q)).collect(), stroke));
                            }
                            None => {
                                let (c, r) = spot(img, m);
                                p.circle_stroke(c, r, stroke);
                            }
                        }
                    }
                }
                for q in &w.corners {
                    p.circle_filled(to_screen(*q), 4.0, pal().accent);
                }
                if w.corners.len() > 1 {
                    p.add(egui::Shape::line(w.corners.iter().map(|q| to_screen(*q)).collect(), Stroke::new(1.5_f32, pal().accent)));
                }
                if let (Some(e), Some(hover)) = (current, resp.hover_pos()) {
                    if img.contains(hover) {
                        if !outlined {
                            p.circle_stroke(hover, (w.size * img.width()).max(3.0), Stroke::new(1.5_f32, pal().accent.gamma_multiply(0.8)));
                        }
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                        if resp.clicked() {
                            let q = [(hover.x - img.left()) / img.width(), (hover.y - img.top()) / img.height()];
                            if outlined {
                                w.corners.push(q);
                                if w.corners.len() == 4 {
                                    let poly = std::mem::take(&mut w.corners);
                                    let cx = poly.iter().map(|p| p[0]).sum::<f32>() / 4.0;
                                    let cy = poly.iter().map(|p| p[1]).sum::<f32>() / 4.0;
                                    w.marks.insert(pictures::element_key(e), Mark { x: cx, y: cy, r: w.size, poly: Some(poly) });
                                    w.step += 1;
                                }
                            } else {
                                w.marks.insert(pictures::element_key(e), Mark { x: q[0], y: q[1], r: w.size, poly: None });
                                w.step += 1;
                            }
                        }
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Glow size").color(pal().muted));
                    let r = ui.add(egui::Slider::new(&mut w.size, 0.01..=0.12).show_value(false));
                    if r.changed() {
                        if let Some(e) = w.steps.get(w.step.min(w.steps.len().saturating_sub(1))) {
                            if let Some(m) = w.marks.get_mut(&pictures::element_key(*e)) {
                                m.r = w.size;
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(primary_button(if done_all { "Save" } else { "Save now" })).clicked() {
                            save = true;
                        }
                        if !done_all && ui.add(ghost_button("Skip")).on_hover_text("This picture doesn't show it").clicked() {
                            if let Some(e) = current {
                                w.marks.remove(&pictures::element_key(e));
                            }
                            w.corners.clear();
                            w.step += 1;
                        }
                        if w.step > 0 && ui.add(ghost_button("Back")).clicked() {
                            w.step -= 1;
                            w.corners.clear();
                        }
                        if ui.add(ghost_button("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if save {
            let mut all = pictures::load();
            if let Some(p) = all.models.get_mut(&w.model) {
                p.marks = w.marks.clone();
                p.version += 1;
            }
            match pictures::save(&all) {
                Ok(()) => self.notify(format!("Saved button spots for {}", w.model.label()), false),
                Err(e) => self.notify(format!("Could not save: {e}"), true),
            }
            invalidate(ctx);
        } else if !close {
            self.mark = Some(w);
        }
    }
}

/// Settings-card state.
pub struct PicUi {
    pub link_for: Option<PictureModel>,
    pub link: String,
    pub busy: bool,
    pub download: Arc<std::sync::Mutex<Option<(PictureModel, Result<Vec<u8>, String>)>>>,
}

impl Default for PicUi {
    fn default() -> Self {
        Self { link_for: None, link: String::new(), busy: false, download: Arc::default() }
    }
}
