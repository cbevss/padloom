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
}

/// The picture index, re-read when the file changes (checked at most once a second).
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
    let pics = match &cur {
        Some(c) if c.stamp == stamp => c.pics.clone(),
        _ => Arc::new(pictures::load()),
    };
    ctx.data_mut(|d| d.insert_temp(id, Cache { pics: pics.clone(), stamp, checked: now }));
    pics
}

/// Forces the next [`cached`] call to re-read the index (after this process changed it).
pub fn invalidate(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Cache>(egui::Id::new("pictures_cache")));
}

fn texture(ctx: &egui::Context, model: PictureModel, pic: &Picture) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("picture_tex", model, pic.version, pic.file.clone()));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let tex = image::open(pictures::path_of(pic)).ok().map(|img| {
        let img = img.to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        ctx.load_texture(format!("picture-{}-{}", model.slug(), pic.version), ci, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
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
    let px = image::open(pictures::path_of(pic)).ok().map(|i| Arc::new(i.to_rgba8()));
    ctx.data_mut(|d| d.insert_temp(id, px.clone()));
    px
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
        let alpha = pictures::button_mask(&img, m.x * w as f32, m.y * h as f32, m.r * w as f32)?;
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

/// Draws the user's picture for this controller, if there is one. Returns false to fall back to
/// the built-in drawing.
pub fn paint(ui: &egui::Ui, rect: Rect, set: Option<&Set>, snap: &PadSnapshot, model: PictureModel, opts: &PaintOpts) -> bool {
    let pics = cached(ui.ctx());
    let Some(pic) = pics.models.get(&model) else { return false };
    let Some(tex) = texture(ui.ctx(), model, pic) else { return false };
    let img = fit(rect, tex.size_vec2());
    let p = ui.painter_at(rect.expand(24.0));
    p.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    for e in pictures::markable(model) {
        let Some(m) = pic.marks.get(&pictures::element_key(e)) else { continue };
        let (c, r) = spot(img, m);
        let a = element_active(set, snap, e);
        if let Element::Stick(s) = e {
            if opts.move_sticks {
                let [sx, sy] = snap.sticks[s.idx()];
                if sx.abs() > 0.05 || sy.abs() > 0.05 {
                    let dot = c + vec2(sx, -sy) * r * 0.55;
                    p.circle_filled(dot, (r * 0.28).max(3.0), opts.glow.gamma_multiply(0.85));
                }
            }
        }
        let level = super::controller::flash(ui.ctx(), opts.slot, e, a);
        if level > 0.0 {
            let key = pictures::element_key(e);
            match mask(ui.ctx(), model, pic, &key, m) {
                Some((area, tex)) => {
                    let dst = Rect::from_min_size(img.min + vec2(area.min.x * img.width(), area.min.y * img.height()), vec2(area.width() * img.width(), area.height() * img.height()));
                    p.image(tex.id(), dst, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), opts.glow.gamma_multiply(0.85 * level));
                }
                None => {
                    p.circle_filled(c, r, opts.glow.gamma_multiply(0.85 * level));
                }
            }
        }
        if opts.target == Some(e) {
            let t = ui.input(|i| i.time) as f32;
            let pulse = 0.5 + 0.5 * (t * 4.0).sin();
            p.circle_stroke(c, r + 3.0 + pulse * 3.0, Stroke::new(2.0_f32, TEAL));
            ui.ctx().request_repaint();
        }
    }
    true
}

/// Mark buttons walkthrough state.
pub struct MarkWizard {
    pub model: PictureModel,
    pub steps: Vec<Element>,
    pub step: usize,
    pub marks: std::collections::BTreeMap<String, Mark>,
    pub size: f32,
}

impl MarkWizard {
    pub fn new(model: PictureModel, existing: &Picture) -> Self {
        let size = existing.marks.values().next().map(|m| m.r).unwrap_or(0.035);
        Self { model, steps: pictures::markable(model), step: 0, marks: existing.marks.clone(), size }
    }
}

impl App {
    pub(super) fn pictures_card(&mut self, ui: &mut egui::Ui) {
        let pics = cached(ui.ctx());
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Controller pictures");
            ui.label(RichText::new("Use your own picture for any controller, in the Controller tab and the overlay. Import a PNG, JPEG or WebP from a file or a link, then mark the buttons so presses light up.").size(12.0).color(MUTED));
            ui.add_space(4.0);
            toggle_row(ui, "Remove solid background", "Makes a plain backdrop around the controller transparent when importing", &mut self.pic_ui.remove_bg);
            ui.add_space(6.0);
            for model in PictureModel::ALL {
                let pic = pics.models.get(&model);
                ui.separator();
                ui.horizontal(|ui| {
                    // Thumbnail
                    let (r, _) = ui.allocate_exact_size(vec2(64.0, 40.0), Sense::hover());
                    ui.painter().rect_filled(r, Rounding::same(6.0), CARD_HI);
                    if let Some(tex) = pic.and_then(|p| texture(ui.ctx(), model, p)) {
                        ui.painter().image(tex.id(), fit(r.shrink(3.0), tex.size_vec2()), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(model.label()).family(semibold()));
                        let status = match pic {
                            None => "Built-in drawing".to_string(),
                            Some(p) => {
                                let total = pictures::markable(model).len();
                                let done = pictures::markable(model).iter().filter(|e| p.marks.contains_key(&pictures::element_key(**e))).count();
                                if done == 0 { "Your picture · buttons not marked yet".to_string() } else { format!("Your picture · {done} of {total} buttons marked") }
                            }
                        };
                        ui.label(RichText::new(status).size(12.0).color(if pic.is_some() { TEAL } else { FAINT }));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pic.is_some() {
                            if ui.add(egui::Button::new(RichText::new("Use built-in").color(DANGER)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, BORDER))).clicked() {
                                let mut all = (*pics).clone();
                                match pictures::remove(&mut all, model) {
                                    Ok(()) => self.notify(format!("{} uses the built-in drawing again", model.label()), false),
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
                            ui.label(RichText::new("Downloading…").size(12.0).color(MUTED));
                        });
                    }
                }
            }
        });
        self.poll_link_import(ui.ctx());
    }

    fn import_picture(&mut self, ctx: &egui::Context, model: PictureModel, bytes: &[u8]) {
        let result = pictures::process(bytes, self.pic_ui.remove_bg).and_then(|im| {
            let mut all = pictures::load();
            pictures::store(&mut all, model, &im.rgba, false)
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
        let Some(tex) = texture(ctx, w.model, &pic) else { return };
        let kind = w.model.kind();
        let mut close = false;
        let mut save = false;

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("mark_scrim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
        });
        egui::Area::new(egui::Id::new("mark_dialog")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            egui::Frame::none().fill(CARD).stroke(Stroke::new(1.0_f32, BORDER)).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(20.0)).show(ui, |ui| {
                let max = (screen.size() - vec2(120.0, 150.0)).max(vec2(320.0, 240.0));
                let width = max.x.min(900.0);
                ui.set_width(width);
                let done_all = w.step >= w.steps.len();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Mark buttons · {}", w.model.label())).size(17.0).family(semibold()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{} / {}", (w.step + 1).min(w.steps.len()), w.steps.len())).color(MUTED));
                    });
                });
                let current = w.steps.get(w.step).copied();
                ui.label(match current {
                    Some(e) => RichText::new(format!("Click the middle of {} on the picture", e.label(kind))).color(ACCENT).family(semibold()),
                    None => RichText::new("All done. Save to use these spots.").color(TEAL).family(semibold()),
                });

                let area_h = (max.y - 140.0).min(width * tex.size_vec2().y / tex.size_vec2().x).max(200.0);
                let (area, resp) = ui.allocate_exact_size(vec2(width, area_h), Sense::click());
                let p = ui.painter_at(area);
                p.rect_filled(area, Rounding::same(10.0), Color32::from_rgb(0x0C, 0x0E, 0x13));
                let img = fit(area.shrink(10.0), tex.size_vec2());
                p.image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                for (i, e) in w.steps.iter().enumerate() {
                    if let Some(m) = w.marks.get(&pictures::element_key(*e)) {
                        let (c, r) = spot(img, m);
                        let is_cur = i == w.step;
                        p.circle_stroke(c, r, Stroke::new(if is_cur { 2.5_f32 } else { 1.5_f32 }, if is_cur { ACCENT } else { TEAL.gamma_multiply(0.7) }));
                    }
                }
                if let (Some(e), Some(hover)) = (current, resp.hover_pos()) {
                    if img.contains(hover) {
                        p.circle_stroke(hover, (w.size * img.width()).max(3.0), Stroke::new(1.5_f32, ACCENT.gamma_multiply(0.8)));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                        if resp.clicked() {
                            let m = Mark { x: (hover.x - img.left()) / img.width(), y: (hover.y - img.top()) / img.height(), r: w.size };
                            w.marks.insert(pictures::element_key(e), m);
                            w.step += 1;
                        }
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Glow size").color(MUTED));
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
                            w.step += 1;
                        }
                        if w.step > 0 && ui.add(ghost_button("Back")).clicked() {
                            w.step -= 1;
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
    pub remove_bg: bool,
    pub link_for: Option<PictureModel>,
    pub link: String,
    pub busy: bool,
    pub download: Arc<std::sync::Mutex<Option<(PictureModel, Result<Vec<u8>, String>)>>>,
}

impl Default for PicUi {
    fn default() -> Self {
        Self { remove_bg: true, link_for: None, link: String::new(), busy: false, download: Arc::default() }
    }
}
