//! The Designer tab, and drawing a design over a controller picture.

use super::controller::{self, PaintOpts};
use super::theme::*;
use super::App;
use crate::design::{self, Layer, LayerKind, PadDesign, TextPaint};
use crate::mapping::PadSnapshot;
use crate::model::Config;
use crate::pictures::PictureModel;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, RichText, Rounding, Stroke, Vec2};
use std::collections::HashMap;

fn col(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn turned(v: Vec2, deg: f32) -> Vec2 {
    let t = design::turn([v.x, v.y], deg);
    vec2(t[0], t[1])
}

/// Where a layer's centre is on a picture drawn at `img`.
fn centre(l: &Layer, img: Rect) -> Pos2 {
    pos2(img.left() + l.pos[0] * img.width(), img.top() + l.pos[1] * img.height())
}

fn galley(ui: &egui::Ui, l: &Layer, img: Rect) -> std::sync::Arc<egui::Galley> {
    let px = (l.size[1] * img.height()).clamp(3.0, 400.0);
    let family = if !l.font.is_empty() {
        design_font(ui.ctx(), &l.font)
    } else if l.bold {
        semibold()
    } else {
        egui::FontFamily::Proportional
    };
    let font = egui::FontId::new(px, family);
    if l.colours.is_empty() || l.paint != TextPaint::Letters {
        return ui.fonts(|f| f.layout_no_wrap(l.text.clone(), font, col(l.colour)));
    }
    // A colour a letter, in turn; spaces don't use one up.
    let colours = l.all_colours();
    let mut job = egui::text::LayoutJob::default();
    let mut next = 0;
    for ch in l.text.chars() {
        job.append(ch.encode_utf8(&mut [0; 4]), 0.0, egui::TextFormat { font_id: font.clone(), color: col(colours[next % colours.len()]), ..Default::default() });
        next += !ch.is_whitespace() as usize;
    }
    ui.fonts(|f| f.layout_job(job))
}

/// A corner of a letter's shape: where it is, where in the font picture, and how far along the colours.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Corner {
    pos: Pos2,
    uv: Pos2,
    t: f32,
}

/// The part of a shape with `t` at least `edge` (or at most, with `keep_above` false).
fn clip(shape: &[Corner], edge: f32, keep_above: bool) -> Vec<Corner> {
    let inside = |c: &Corner| if keep_above { c.t >= edge } else { c.t <= edge };
    let mut out = Vec::with_capacity(shape.len() + 2);
    for (i, a) in shape.iter().enumerate() {
        let b = &shape[(i + 1) % shape.len()];
        if inside(a) {
            out.push(*a);
        }
        if inside(a) != inside(b) {
            let f = (edge - a.t) / (b.t - a.t);
            out.push(Corner { pos: a.pos + (b.pos - a.pos) * f, uv: a.uv + (b.uv - a.uv) * f, t: edge });
        }
    }
    out
}

/// Cuts a triangle where one colour meets the next, so each piece lies wholly in one stretch.
/// Each piece comes with the number of the stretch it is in.
fn split(tri: [Corner; 3], cuts: &[f32]) -> Vec<(usize, Vec<Corner>)> {
    let mut out = Vec::new();
    for part in 0..=cuts.len() {
        let mut shape = tri.to_vec();
        if part > 0 {
            shape = clip(&shape, cuts[part - 1], true);
        }
        if part < cuts.len() {
            shape = clip(&shape, cuts[part], false);
        }
        if shape.len() >= 3 {
            out.push((part, shape));
        }
    }
    out
}

/// Colours laid-out text with a layer's colours, running across the whole of it at its angle.
fn paint_bands(g: &mut egui::Galley, l: &Layer) {
    let colours = l.all_colours();
    let a = l.paint_angle.to_radians();
    let dir = vec2(a.cos(), a.sin());
    // From one end of the text to the other, along that direction.
    let b = g.mesh_bounds;
    let reach = [b.left_top(), b.right_top(), b.left_bottom(), b.right_bottom()].map(|p| p.to_vec2().dot(dir));
    let (lo, hi) = (reach.iter().copied().fold(f32::INFINITY, f32::min), reach.iter().copied().fold(f32::NEG_INFINITY, f32::max));
    let span = (hi - lo).max(0.001);
    let cuts = design::colour_cuts(colours.len(), l.paint_soft);
    for row in &mut g.rows {
        let old = std::mem::take(&mut row.visuals.mesh);
        let mut mesh = egui::Mesh::with_texture(old.texture_id);
        for tri in old.indices.chunks_exact(3) {
            let tri = [0, 1, 2].map(|k| {
                let v = old.vertices[tri[k] as usize];
                Corner { pos: v.pos, uv: v.uv, t: (v.pos.to_vec2().dot(dir) - lo) / span }
            });
            for (part, shape) in split(tri, &cuts) {
                let first = mesh.vertices.len() as u32;
                for c in &shape {
                    // Hard edges: the whole piece is its band's colour. Blended: each corner its own.
                    let t = if l.paint_soft { c.t } else { (part as f32 + 0.5) / colours.len() as f32 };
                    mesh.vertices.push(egui::epaint::Vertex { pos: c.pos, uv: c.uv, color: col(design::colour_at(&colours, t, l.paint_soft)) });
                }
                for k in 1..shape.len() as u32 - 1 {
                    mesh.indices.extend([first, first + k, first + k + 1]);
                }
            }
        }
        row.visuals.glyph_vertex_range = 0..mesh.vertices.len();
        row.visuals.glyph_index_start = 0;
        row.visuals.mesh = mesh;
    }
}

/// Half the width and height a layer takes up on a picture drawn at `img`, before it is turned.
fn half_extent(ui: &egui::Ui, l: &Layer, img: Rect) -> Vec2 {
    match l.kind {
        LayerKind::Text => (galley(ui, l, img).size() / 2.0).max(vec2(6.0, 6.0)),
        _ => (vec2(l.size[0], l.size[1]) * img.height() / 2.0).max(vec2(1.0, 1.0)),
    }
}

/// A picture layer's file as a texture, loaded once and kept. None while it can't be read.
fn image_texture(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    type Cache = HashMap<String, Option<egui::TextureHandle>>;
    let id = egui::Id::new("design-images");
    if let Some(hit) = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).get(path).cloned()) {
        return hit;
    }
    let tex = image::open(path).ok().map(|img| {
        // Big enough for any overlay, small enough to stay light.
        let img = if img.width().max(img.height()) > 1024 { img.thumbnail(1024, 1024) } else { img }.to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        ctx.load_texture(format!("design:{path}"), egui::ColorImage::from_rgba_unmultiplied(size, &img), egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).insert(path.to_string(), tex.clone()));
    tex
}

/// A built-in skin's artwork for one controller as a texture, decoded once and kept.
pub fn skin_texture(ctx: &egui::Context, skin: &str, model: PictureModel) -> Option<egui::TextureHandle> {
    type Cache = HashMap<(String, PictureModel), Option<egui::TextureHandle>>;
    let bytes = design::skin_bytes(skin, model)?;
    let id = egui::Id::new("design-skins");
    let key = (skin.to_string(), model);
    if let Some(hit) = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).get(&key).cloned()) {
        return hit;
    }
    let tex = image::load_from_memory(bytes).ok().map(|img| {
        let img = img.to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        ctx.load_texture(format!("skin:{skin}:{model:?}"), egui::ColorImage::from_rgba_unmultiplied(size, &img), egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(id).insert(key, tex.clone()));
    tex
}

/// The outline of a rectangle with rounded corners, centred on the origin.
fn rounded_box(half: Vec2, round: f32) -> Vec<Vec2> {
    let r = round.clamp(0.0, 1.0) * half.min_elem();
    if r < 0.5 {
        return vec![vec2(-half.x, -half.y), vec2(half.x, -half.y), vec2(half.x, half.y), vec2(-half.x, half.y)];
    }
    let mut pts = Vec::with_capacity(28);
    for (corner, start) in [(vec2(half.x - r, -half.y + r), -90.0_f32), (vec2(half.x - r, half.y - r), 0.0), (vec2(-half.x + r, half.y - r), 90.0), (vec2(-half.x + r, -half.y + r), 180.0)] {
        for i in 0..=6 {
            let a = (start + i as f32 * 15.0).to_radians();
            pts.push(corner + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts
}

/// Draws a design's layers over a controller picture that fills `img`.
pub fn paint_design(ui: &egui::Ui, p: &egui::Painter, img: Rect, d: &PadDesign, model: PictureModel) {
    let h = img.height();
    // The skin first, over the whole picture; everything else goes on top of it.
    if let Some(tex) = skin_texture(ui.ctx(), &d.skin, model) {
        p.image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    for l in d.layers.iter().filter(|l| !l.hidden) {
        let c = centre(l, img);
        let fill = col(l.colour);
        let edge = Stroke::new(l.outline_w * h, col(l.outline));
        let half = half_extent(ui, l, img);
        match l.kind {
            LayerKind::Text => {
                if l.text.is_empty() {
                    continue;
                }
                let g = galley(ui, l, img);
                let at = c + turned(-g.size() / 2.0, l.rot);
                let angle = l.rot.to_radians();
                if edge.width >= 0.5 && l.outline[3] > 0 {
                    for i in 0..8 {
                        let a = i as f32 * std::f32::consts::TAU / 8.0;
                        p.add(egui::epaint::TextShape::new(at + vec2(a.cos(), a.sin()) * edge.width, g.clone(), edge.color).with_override_text_color(edge.color).with_angle(angle));
                    }
                }
                let g = if !l.colours.is_empty() && l.paint == TextPaint::Bands {
                    let mut painted = (*g).clone();
                    paint_bands(&mut painted, l);
                    std::sync::Arc::new(painted)
                } else {
                    g
                };
                p.add(egui::epaint::TextShape::new(at, g, fill).with_angle(angle));
            }
            LayerKind::Rect => {
                let pts = rounded_box(half, l.round).into_iter().map(|v| c + turned(v, l.rot)).collect();
                p.add(egui::Shape::convex_polygon(pts, fill, edge));
            }
            LayerKind::Ellipse => {
                let pts = (0..40).map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 40.0;
                    c + turned(vec2(a.cos() * half.x, a.sin() * half.y), l.rot)
                });
                p.add(egui::Shape::convex_polygon(pts.collect(), fill, edge));
            }
            LayerKind::Line => {
                let along = turned(vec2(half.x, 0.0), l.rot);
                let thick = (half.y * 2.0).max(1.0);
                if edge.width >= 0.5 && l.outline[3] > 0 {
                    p.line_segment([c - along, c + along], Stroke::new(thick + edge.width * 2.0, edge.color));
                }
                p.line_segment([c - along, c + along], Stroke::new(thick, fill));
            }
            LayerKind::Image => {
                let corners = [vec2(-half.x, -half.y), vec2(half.x, -half.y), vec2(half.x, half.y), vec2(-half.x, half.y)].map(|v| c + turned(v, l.rot));
                match image_texture(ui.ctx(), &l.image) {
                    Some(tex) => {
                        let mut mesh = egui::Mesh::with_texture(tex.id());
                        // A picture keeps its own colours; the layer's colour only sets how see-through it is.
                        let tint = Color32::from_white_alpha(l.colour[3]);
                        for (pt, uv) in corners.iter().zip([pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)]) {
                            mesh.vertices.push(egui::epaint::Vertex { pos: *pt, uv, color: tint });
                        }
                        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                        p.add(egui::Shape::mesh(mesh));
                    }
                    // Missing or unreadable: an empty frame where it would be.
                    None => {
                        p.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(1.0_f32, Color32::from_white_alpha(90))));
                    }
                }
            }
        }
    }
}

/// What a drag on the canvas is doing.
#[derive(Clone, Copy)]
enum Drag {
    Move { grab: Vec2 },
    Resize { size: [f32; 2], reach: f32 },
    Rotate,
}

/// Undo and redo, and whether the change being made now has been noted already.
#[derive(Clone, Default)]
struct History {
    undo: Vec<PadDesign>,
    redo: Vec<PadDesign>,
    in_gesture: bool,
}

fn colour_row(ui: &mut egui::Ui, label: &str, c: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.color_edit_button_srgba_unmultiplied(c);
        });
    });
}

fn slider_row(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, show: impl Fn(f64) -> String + 'static) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Narrow enough to leave the label its room in the side column.
            ui.spacing_mut().slider_width = 110.0;
            ui.add(egui::Slider::new(v, range).custom_formatter(move |x, _| show(x)));
        });
    });
}

impl App {
    pub(super) fn designer_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let sel_id = egui::Id::new("design-selected");
        let hist_id = egui::Id::new("design-history");
        let drag_id = egui::Id::new("design-drag");
        let mut sel: Option<usize> = ctx.data(|d| d.get_temp(sel_id)).filter(|i| *i < cfg.design.layers.len());
        // For pictures of the page: PADLOOM_SNAPSHOT_SELECT=n has layer n selected.
        if cfg!(debug_assertions) && sel.is_none() {
            sel = std::env::var("PADLOOM_SNAPSHOT_SELECT").ok().and_then(|n| n.parse().ok()).filter(|i| *i < cfg.design.layers.len());
        }
        let mut hist: History = ctx.data(|d| d.get_temp(hist_id)).unwrap_or_default();
        let typing = ctx.wants_keyboard_input();
        let step = |cfg: &mut Config, hist: &mut History, undo: bool| {
            let (from, to) = if undo { (&mut hist.undo, &mut hist.redo) } else { (&mut hist.redo, &mut hist.undo) };
            if let Some(d) = from.pop() {
                to.push(std::mem::replace(&mut cfg.design, d));
            }
        };
        // Keyboard shortcuts, when nothing is being typed.
        if !typing {
            let (undo, redo, del, dup, nudge) = ctx.input(|i| {
                let big = if i.modifiers.shift { 0.01 } else { 0.002 };
                let n = vec2(
                    (i.key_pressed(egui::Key::ArrowRight) as i32 - i.key_pressed(egui::Key::ArrowLeft) as i32) as f32,
                    (i.key_pressed(egui::Key::ArrowDown) as i32 - i.key_pressed(egui::Key::ArrowUp) as i32) as f32,
                ) * big;
                (i.modifiers.command && i.key_pressed(egui::Key::Z), i.modifiers.command && i.key_pressed(egui::Key::Y), i.key_pressed(egui::Key::Delete), i.modifiers.command && i.key_pressed(egui::Key::D), n)
            });
            if undo {
                step(cfg, &mut hist, true);
            }
            if redo {
                step(cfg, &mut hist, false);
            }
            sel = sel.filter(|i| *i < cfg.design.layers.len());
            if let Some(i) = sel {
                if del {
                    cfg.design.layers.remove(i);
                    sel = None;
                } else if dup && cfg.design.layers.len() < design::MAX_LAYERS {
                    let mut copy = cfg.design.layers[i].clone();
                    copy.pos = [copy.pos[0] + 0.02, copy.pos[1] + 0.03];
                    cfg.design.layers.push(copy);
                    sel = Some(cfg.design.layers.len() - 1);
                } else if nudge != Vec2::ZERO {
                    let l = &mut cfg.design.layers[i];
                    l.pos = [l.pos[0] + nudge.x, l.pos[1] + nudge.y];
                }
            }
        }
        // Everything from here on is one change for undo; the steps above have been dealt with.
        let before = cfg.design.clone();

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Designer", cfg);
            ui.label(RichText::new("Pick a skin, then put your name, colours and pictures on the controller. The design shows on the Controller page and on the overlay, so it is what your viewers see.").size(12.0).color(pal().muted));
            ui.add_space(8.0);
            let side_w = 310.0;
            let canvas_w = (ui.available_width() - side_w - 14.0).max(260.0);
            let full_h = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(canvas_w);
                    // Tools.
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let room = cfg.design.layers.len() < design::MAX_LAYERS;
                        let mut add = None;
                        if ui.add_enabled(room, primary_button("+ Text")).on_hover_text("Your name, a tag, anything").clicked() {
                            add = Some(Layer { outline_w: 0.005, ..Layer::text("YourName", [0.5, 0.5], 0.07, [255, 255, 255, 255]) });
                        }
                        if ui.add_enabled(room, ghost_button("+ Rectangle")).clicked() {
                            add = Some(Layer { round: 0.3, ..Layer::shape(LayerKind::Rect, [0.5, 0.5], [0.3, 0.1], [20, 22, 30, 210]) });
                        }
                        if ui.add_enabled(room, ghost_button("+ Circle")).clicked() {
                            add = Some(Layer::shape(LayerKind::Ellipse, [0.5, 0.5], [0.12, 0.12], [235, 50, 60, 255]));
                        }
                        if ui.add_enabled(room, ghost_button("+ Line")).clicked() {
                            add = Some(Layer::shape(LayerKind::Line, [0.5, 0.5], [0.3, 0.01], [255, 255, 255, 255]));
                        }
                        if ui.add_enabled(room, ghost_button("+ Picture…")).on_hover_text("A logo or any picture: PNG, JPEG or WebP").clicked() {
                            if let Some(path) = crate::platform::open_image_dialog(self.hwnd.load(std::sync::atomic::Ordering::Relaxed)) {
                                let path = path.to_string_lossy().into_owned();
                                // As wide as it is tall in proportion, a fifth of the controller's height.
                                let ratio = image::image_dimensions(&path).map(|(w, h)| w as f32 / h.max(1) as f32).unwrap_or(1.0);
                                add = Some(Layer { image: path, ..Layer::shape(LayerKind::Image, [0.5, 0.5], [0.2 * ratio, 0.2], [255, 255, 255, 255]) });
                            }
                        }
                        if let Some(l) = add {
                            cfg.design.layers.push(l);
                            sel = Some(cfg.design.layers.len() - 1);
                            cfg.design_on = true;
                        }
                        ui.add_space(8.0);
                        if ui.add_enabled(!hist.undo.is_empty(), ghost_button("Undo")).on_hover_text("Ctrl+Z").clicked() {
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("design-step"), true));
                        }
                        if ui.add_enabled(!hist.redo.is_empty(), ghost_button("Redo")).on_hover_text("Ctrl+Y").clicked() {
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("design-step"), false));
                        }
                    });
                    ui.add_space(6.0);

                    // The canvas: the controller with the design on it.
                    card().show(ui, |ui| {
                        let w = ui.available_width();
                        let h = (w * 0.62).min(full_h - 120.0).max(220.0);
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), egui::Sense::click_and_drag());
                        // Always drawn here, on or off, so it can be worked on before it goes live.
                        design::set_active(Some(&cfg.design));
                        controller::paint(ui, rect, None, &PadSnapshot::default(), self.kind, &PaintOpts { slot: "preview", edge: self.edge, cutout: pal().light, move_sticks: false, ..Default::default() });
                        design::set_active(cfg.design_on.then_some(&cfg.design));
                        let Some(img) = super::picture::image_rect(ui.ctx(), rect, self.kind, self.edge, pal().light) else { return };
                        let p = ui.painter_at(rect);

                        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
                        let top_at = |d: &PadDesign, pt: Pos2| {
                            (0..d.layers.len()).rev().find(|i| {
                                let l = &d.layers[*i];
                                let (c, half) = (centre(l, img), half_extent(ui, l, img) + Vec2::splat(4.0));
                                !l.hidden && design::hit([c.x, c.y], [half.x, half.y], l.rot, [pt.x, pt.y])
                            })
                        };
                        // The selected layer's frame and handles.
                        let handles = sel.and_then(|i| cfg.design.layers.get(i)).map(|l| {
                            let (c, half) = (centre(l, img), half_extent(ui, l, img) + Vec2::splat(4.0));
                            let corners = [vec2(-half.x, -half.y), vec2(half.x, -half.y), vec2(half.x, half.y), vec2(-half.x, half.y)].map(|v| c + turned(v, l.rot));
                            let rotate = c + turned(vec2(0.0, -half.y - 22.0), l.rot);
                            (c, corners, rotate, c + turned(vec2(0.0, -half.y), l.rot))
                        });
                        if let Some((_, corners, rotate, top)) = &handles {
                            p.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(1.5_f32, pal().accent)));
                            p.line_segment([*top, *rotate], Stroke::new(1.5_f32, pal().accent));
                            p.circle(*rotate, 5.5, pal().card, Stroke::new(1.5_f32, pal().accent));
                            p.rect(Rect::from_center_size(corners[2], Vec2::splat(10.0)), Rounding::same(2.0), pal().card, Stroke::new(1.5_f32, pal().accent));
                        }
                        let mut drag: Option<Drag> = ui.data(|d| d.get_temp(drag_id));
                        if resp.drag_started() {
                            drag = None;
                            if let Some(pt) = pointer {
                                match &handles {
                                    Some((_, _, rotate, _)) if rotate.distance(pt) <= 10.0 => drag = Some(Drag::Rotate),
                                    Some((c, corners, ..)) if corners[2].distance(pt) <= 10.0 => {
                                        let l = &cfg.design.layers[sel.unwrap_or(0)];
                                        drag = Some(Drag::Resize { size: l.size, reach: (pt - *c).length().max(1.0) });
                                    }
                                    _ => {
                                        sel = top_at(&cfg.design, pt);
                                        if let Some(i) = sel {
                                            drag = Some(Drag::Move { grab: pt - centre(&cfg.design.layers[i], img) });
                                        }
                                    }
                                }
                            }
                        }
                        if let (true, Some(pt), Some(i), Some(mode)) = (resp.dragged(), pointer, sel, drag) {
                            let l = &mut cfg.design.layers[i];
                            let c = centre(l, img);
                            match mode {
                                Drag::Move { grab } => {
                                    let to = pt - grab;
                                    let mut pos = [(to.x - img.left()) / img.width(), (to.y - img.top()) / img.height()];
                                    // The middle is easy to find: it catches.
                                    for v in &mut pos {
                                        if (*v - 0.5).abs() < 0.008 {
                                            *v = 0.5;
                                        }
                                    }
                                    l.pos = pos;
                                }
                                Drag::Resize { size, reach } => {
                                    let local = turned(pt - c, -l.rot);
                                    match l.kind {
                                        // Letters keep their shape: farther from the middle is bigger.
                                        LayerKind::Text => l.size[1] = size[1] * (pt - c).length() / reach,
                                        LayerKind::Line => l.size[0] = 2.0 * local.x.abs() / img.height(),
                                        LayerKind::Image => {
                                            let k = (pt - c).length() / reach;
                                            l.size = [size[0] * k, size[1] * k];
                                        }
                                        _ => l.size = [2.0 * (local.x.abs() - 4.0) / img.height(), 2.0 * (local.y.abs() - 4.0) / img.height()],
                                    }
                                }
                                Drag::Rotate => {
                                    let v = pt - c;
                                    let mut deg = (v.y.atan2(v.x).to_degrees() + 90.0).rem_euclid(360.0);
                                    // Level and upright catch.
                                    for snap in [0.0_f32, 90.0, 180.0, 270.0, 360.0] {
                                        if (deg - snap).abs() < 4.0 {
                                            deg = snap % 360.0;
                                        }
                                    }
                                    l.rot = deg;
                                }
                            }
                            l.tidy();
                        }
                        if resp.drag_stopped() {
                            drag = None;
                        }
                        if resp.clicked() {
                            sel = pointer.and_then(|pt| top_at(&cfg.design, pt));
                        }
                        ui.data_mut(|d| match drag {
                            Some(m) => d.insert_temp(drag_id, m),
                            None => d.remove::<Drag>(drag_id),
                        });
                        if let Some(pt) = pointer.filter(|_| resp.hovered()) {
                            let icon = match &handles {
                                Some((_, _, rotate, _)) if rotate.distance(pt) <= 10.0 => Some(egui::CursorIcon::Crosshair),
                                Some((_, corners, ..)) if corners[2].distance(pt) <= 10.0 => Some(egui::CursorIcon::ResizeNwSe),
                                _ => top_at(&cfg.design, pt).map(|_| egui::CursorIcon::Grab),
                            };
                            if let Some(icon) = icon {
                                ui.ctx().set_cursor_icon(icon);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("Click something to select it, drag to move it. Drag the square to resize and the round handle to turn. Arrow keys nudge (Shift for bigger steps), Delete removes, Ctrl+D copies.").size(12.0).color(pal().faint));
                });
                ui.add_space(14.0);

                // Everything else, down the side.
                ui.vertical(|ui| {
                    ui.set_width(side_w);
                    egui::ScrollArea::vertical().id_salt("design-side").auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(side_w - 12.0);
                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            toggle_row(ui, "Show this design", "On the Controller page and the overlay", &mut cfg.design_on);
                        });
                        ui.add_space(10.0);

                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            section_title(ui, "Skins");
                            let model = PictureModel::from_kind(self.kind, self.edge);
                            let base = super::picture::base_texture(ui.ctx(), self.kind, self.edge, pal().light);
                            let gap = 8.0;
                            let w = ((ui.available_width() - gap) / 2.0).floor();
                            let tile = vec2(w, w * 0.78 + 22.0);
                            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                            let names: Vec<&str> = std::iter::once("").chain(design::SKINS).collect();
                            for pair in names.chunks(2) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    for &skin in pair {
                                        let on = cfg.design.skin == skin || (skin.is_empty() && design::skin_bytes(&cfg.design.skin, model).is_none());
                                        let (r, resp) = ui.allocate_exact_size(tile, egui::Sense::click());
                                        let p = ui.painter_at(r);
                                        let edge = if on { Stroke::new(2.0_f32, pal().accent) } else { Stroke::new(1.0_f32, if resp.hovered() { pal().muted } else { pal().border }) };
                                        p.rect(r, Rounding::same(9.0), pal().inset, edge);
                                        let art = Rect::from_min_max(r.min + vec2(6.0, 6.0), pos2(r.right() - 6.0, r.bottom() - 22.0));
                                        if let Some(b) = &base {
                                            let size = b.size_vec2();
                                            let k = (art.width() / size.x).min(art.height() / size.y);
                                            let at = Rect::from_center_size(art.center(), size * k);
                                            p.image(b.id(), at, whole, Color32::WHITE);
                                            if let Some(t) = skin_texture(ui.ctx(), skin, model) {
                                                p.image(t.id(), at, whole, Color32::WHITE);
                                            }
                                        }
                                        let label = if skin.is_empty() { "None" } else { skin };
                                        p.text(pos2(r.center().x, r.bottom() - 12.0), egui::Align2::CENTER_CENTER, label, egui::FontId::new(12.0, if on { semibold() } else { egui::FontFamily::Proportional }), if on { pal().text } else { pal().muted });
                                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                            cfg.design.skin = skin.to_string();
                                            if !skin.is_empty() {
                                                cfg.design_on = true;
                                            }
                                        }
                                    }
                                });
                                ui.add_space(gap - ui.spacing().item_spacing.y);
                            }
                            ui.label(RichText::new("A skin fits whichever controller is connected. Add your name on top with + Text.").size(12.0).color(pal().faint));
                        });
                        ui.add_space(10.0);

                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            section_title(ui, "My designs");
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut cfg.design.name).hint_text("Name").desired_width(150.0));
                                let name = cfg.design.name.trim().to_string();
                                if ui.add_enabled(!name.is_empty(), ghost_button("Save")).on_hover_text("Keeps this design under its name; the same name again replaces it").clicked() {
                                    match cfg.saved_designs.iter_mut().find(|d| d.name.trim() == name) {
                                        Some(d) => *d = cfg.design.clone(),
                                        None => cfg.saved_designs.push(cfg.design.clone()),
                                    }
                                }
                                if ui.add(ghost_button("Clear")).on_hover_text("Takes everything off the controller (Undo brings it back)").clicked() {
                                    cfg.design = PadDesign { name: cfg.design.name.clone(), ..Default::default() };
                                    sel = None;
                                }
                            });
                            let mut drop = None;
                            for (i, d) in cfg.saved_designs.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    if ui.add(egui::Button::new(RichText::new(&d.name).color(pal().text)).frame(false)).on_hover_text("Put this design on the controller").clicked() {
                                        cfg.design = d.clone();
                                        cfg.design_on = true;
                                        sel = None;
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.add(egui::Button::new(RichText::new("×").size(15.0).color(pal().muted)).frame(false)).on_hover_text("Delete this saved design").clicked() {
                                            drop = Some(i);
                                        }
                                    });
                                });
                            }
                            if let Some(i) = drop {
                                cfg.saved_designs.remove(i);
                            }
                            if cfg.saved_designs.is_empty() {
                                ui.label(RichText::new("Nothing saved yet.").size(12.0).color(pal().faint));
                            }
                        });
                        ui.add_space(10.0);

                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            section_title(ui, "Controller colour");
                            ui.horizontal(|ui| {
                                ui.label("Tint");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.color_edit_button_srgb(&mut cfg.design.tint);
                                });
                            });
                            slider_row(ui, "Strength", &mut cfg.design.tint_strength, 0.0..=1.0, |v| format!("{:.0}%", v * 100.0));
                            ui.label(RichText::new("Tinting works best on a light controller picture: it can colour and darken, not brighten.").size(12.0).color(pal().faint));
                        });
                        ui.add_space(10.0);

                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            section_title(ui, "Layers");
                            if cfg.design.layers.is_empty() {
                                ui.label(RichText::new("Nothing on the controller yet. Add text, a shape or a picture.").size(12.0).color(pal().faint));
                            }
                            // Listed top first, the way they sit on the controller.
                            let mut act: Option<(usize, u8)> = None;
                            for i in (0..cfg.design.layers.len()).rev() {
                                let l = &cfg.design.layers[i];
                                let on = sel == Some(i);
                                ui.horizontal(|ui| {
                                    let text = RichText::new(format!("{}  ·  {}", l.kind.label(), l.title())).color(if l.hidden { pal().faint } else if on { pal().text } else { pal().muted });
                                    let b = egui::Button::new(text).fill(if on { pal().accent_dim } else { Color32::TRANSPARENT }).rounding(Rounding::same(6.0));
                                    if ui.add(b).clicked() {
                                        sel = Some(i);
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        for (code, glyph, tip) in [(3u8, "×", "Delete"), (2, "↓", "Send backward"), (1, "↑", "Bring forward"), (0, if l.hidden { "show" } else { "hide" }, "Show or hide")] {
                                            if ui.add(egui::Button::new(RichText::new(glyph).size(if code == 0 { 11.0 } else { 14.0 }).color(pal().muted)).frame(false)).on_hover_text(tip).clicked() {
                                                act = Some((i, code));
                                            }
                                        }
                                    });
                                });
                            }
                            match act {
                                Some((i, 0)) => cfg.design.layers[i].hidden ^= true,
                                Some((i, 1)) => sel = Some(cfg.design.shift(i, true)),
                                Some((i, 2)) => sel = Some(cfg.design.shift(i, false)),
                                Some((i, _)) => {
                                    cfg.design.layers.remove(i);
                                    sel = None;
                                }
                                None => {}
                            }
                        });

                        if let Some(l) = sel.and_then(|i| cfg.design.layers.get_mut(i)) {
                            ui.add_space(10.0);
                            card().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                section_title(ui, l.kind.label());
                                match l.kind {
                                    LayerKind::Text => {
                                        ui.add(egui::TextEdit::singleline(&mut l.text).hint_text("Your name").desired_width(f32::INFINITY));
                                        ui.horizontal(|ui| {
                                            ui.label("Font");
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                let shown = if l.font.is_empty() { "Padloom".to_string() } else { l.font.chars().take(24).collect() };
                                                ui.menu_button(RichText::new(shown).color(pal().text), |ui| {
                                                    ui.set_width(250.0);
                                                    let find_id = egui::Id::new("design-font-find");
                                                    let mut find: String = ui.data(|d| d.get_temp(find_id)).unwrap_or_default();
                                                    ui.add(egui::TextEdit::singleline(&mut find).hint_text("Find a font").desired_width(f32::INFINITY));
                                                    let want = find.trim().to_lowercase();
                                                    let fonts: Vec<&str> = std::iter::once("").chain(crate::platform::installed_fonts().iter().map(|f| f.0.as_str())).filter(|n| want.is_empty() || n.to_lowercase().contains(&want)).collect();
                                                    ui.label(RichText::new(format!("{} fonts on this PC", fonts.len())).size(11.5).color(pal().faint));
                                                    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(ui, 22.0, fonts.len(), |ui, rows| {
                                                        for name in &fonts[rows] {
                                                            let label = if name.is_empty() { "Padloom" } else { name };
                                                            if ui.selectable_label(l.font == *name, label).clicked() {
                                                                l.font = name.to_string();
                                                                ui.close_menu();
                                                            }
                                                        }
                                                    });
                                                    ui.data_mut(|d| d.insert_temp(find_id, find));
                                                });
                                            });
                                        });
                                        if l.font.is_empty() {
                                            ui.checkbox(&mut l.bold, "Bold");
                                        }
                                        slider_row(ui, "Size", &mut l.size[1], 0.015..=0.4, |v| format!("{:.0}", v * 400.0));
                                    }
                                    LayerKind::Line => {
                                        slider_row(ui, "Length", &mut l.size[0], 0.01..=1.6, |v| format!("{:.0}", v * 400.0));
                                        slider_row(ui, "Thickness", &mut l.size[1], 0.004..=0.2, |v| format!("{:.0}", v * 400.0));
                                    }
                                    _ => {
                                        slider_row(ui, "Width", &mut l.size[0], 0.01..=1.8, |v| format!("{:.0}", v * 400.0));
                                        slider_row(ui, "Height", &mut l.size[1], 0.01..=1.8, |v| format!("{:.0}", v * 400.0));
                                    }
                                }
                                slider_row(ui, "Turn", &mut l.rot, 0.0..=360.0, |v| format!("{v:.0}°"));
                                slider_row(ui, "Across", &mut l.pos[0], 0.0..=1.0, |v| format!("{:.0}%", v * 100.0));
                                slider_row(ui, "Down", &mut l.pos[1], 0.0..=1.0, |v| format!("{:.0}%", v * 100.0));
                                ui.horizontal(|ui| {
                                    if ui.add(ghost_button("Centre across")).clicked() {
                                        l.pos[0] = 0.5;
                                    }
                                    if ui.add(ghost_button("Level")).on_hover_text("No turn").clicked() {
                                        l.rot = 0.0;
                                    }
                                });
                                if l.kind == LayerKind::Image {
                                    let mut alpha = l.colour[3] as f32 / 255.0;
                                    slider_row(ui, "Opacity", &mut alpha, 0.05..=1.0, |v| format!("{:.0}%", v * 100.0));
                                    l.colour[3] = (alpha * 255.0).round() as u8;
                                } else {
                                    colour_row(ui, "Colour", &mut l.colour);
                                    if l.kind == LayerKind::Text {
                                        // More colours, and how they lie on the text.
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label("More colours");
                                            let mut drop = None;
                                            for (i, c) in l.colours.iter_mut().enumerate() {
                                                if ui.color_edit_button_srgba_unmultiplied(c).on_hover_text("Right-click to remove").secondary_clicked() {
                                                    drop = Some(i);
                                                }
                                            }
                                            if let Some(i) = drop {
                                                l.colours.remove(i);
                                            }
                                            if l.colours.len() + 1 < design::MAX_COLOURS && ui.add(ghost_button("+")).on_hover_text("Add a colour").clicked() {
                                                // Something that shows up against the last one.
                                                let last = l.colours.last().copied().unwrap_or(l.colour);
                                                l.colours.push([last[1], last[2], 255 - last[0], 255]);
                                            }
                                        });
                                        if !l.colours.is_empty() {
                                            ui.horizontal(|ui| {
                                                ui.label("Style");
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    ui.selectable_value(&mut l.paint, TextPaint::Letters, "Letter by letter");
                                                    ui.selectable_value(&mut l.paint, TextPaint::Bands, "Across the text");
                                                });
                                            });
                                            if l.paint == TextPaint::Bands {
                                                slider_row(ui, "Direction", &mut l.paint_angle, 0.0..=360.0, |v| format!("{v:.0}°"));
                                                ui.horizontal(|ui| {
                                                    ui.checkbox(&mut l.paint_soft, "Blend the colours");
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        if ui.add(ghost_button("Random")).on_hover_text("A random direction").clicked() {
                                                            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
                                                            l.paint_angle = (nanos % 360) as f32;
                                                        }
                                                    });
                                                });
                                            }
                                        }
                                    }
                                    colour_row(ui, "Outline", &mut l.outline);
                                    slider_row(ui, "Outline width", &mut l.outline_w, 0.0..=0.03, |v| format!("{:.1}", v * 400.0));
                                }
                                if l.kind == LayerKind::Rect {
                                    slider_row(ui, "Round corners", &mut l.round, 0.0..=1.0, |v| format!("{:.0}%", v * 100.0));
                                }
                                l.tidy();
                            });
                        }
                        ui.add_space(20.0);
                    });
                });
            });
        });

        // Undo and Redo buttons act after the page is drawn, and are not themselves a change to undo.
        let stepped: Option<bool> = ctx.data_mut(|d| d.remove_temp(egui::Id::new("design-step")));
        if let Some(undo) = stepped {
            cfg.design = before.clone();
            step(cfg, &mut hist, undo);
            sel = None;
        } else if cfg.design != before {
            let busy = ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input();
            // A drag or a spell of typing is one step back, however many frames it took.
            if !(busy && hist.in_gesture) {
                hist.undo.push(before);
                if hist.undo.len() > 60 {
                    hist.undo.remove(0);
                }
                hist.redo.clear();
            }
            hist.in_gesture = busy;
        } else if !ctx.input(|i| i.pointer.any_down()) && !ctx.wants_keyboard_input() {
            hist.in_gesture = false;
        }
        cfg.design.tidy();
        ctx.data_mut(|d| {
            d.insert_temp(hist_id, hist);
            match sel.filter(|i| *i < cfg.design.layers.len()) {
                Some(i) => d.insert_temp(sel_id, i),
                None => d.remove::<usize>(sel_id),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_cut_cleanly_where_colours_meet() {
        let at = |x: f32, y: f32| Corner { pos: pos2(x, y), uv: pos2(x * 2.0, y * 2.0), t: x / 10.0 };
        let tri = [at(0.0, 0.0), at(10.0, 0.0), at(0.0, 10.0)];
        let area = |s: &[Corner]| (0..s.len()).map(|i| s[i].pos.x * s[(i + 1) % s.len()].pos.y - s[(i + 1) % s.len()].pos.x * s[i].pos.y).sum::<f32>().abs() / 2.0;
        // No cuts: the triangle as it was.
        assert_eq!(split(tri, &[]), vec![(0, tri.to_vec())]);
        // Cut in three: nothing lost, nothing doubled, each piece inside its own stretch.
        let pieces = split(tri, &[0.25, 0.5]);
        assert_eq!(pieces.iter().map(|p| p.0).collect::<Vec<_>>(), [0, 1, 2]);
        assert!((pieces.iter().map(|p| area(&p.1)).sum::<f32>() - 50.0).abs() < 0.01);
        for (part, shape) in &pieces {
            let (lo, hi) = ([0.0, 0.25, 0.5][*part], [0.25, 0.5, 1.0][*part]);
            assert!(shape.iter().all(|c| c.t >= lo - 1e-4 && c.t <= hi + 1e-4), "{part}");
            // The font picture follows the cut: a new corner is the same share along both.
            assert!(shape.iter().all(|c| (c.uv.x - c.pos.x * 2.0).abs() < 1e-3 && (c.uv.y - c.pos.y * 2.0).abs() < 1e-3));
        }
        // A triangle wholly in one stretch stays whole, and is given to that stretch.
        let small = [at(6.0, 0.0), at(7.0, 0.0), at(6.0, 1.0)];
        assert_eq!(split(small, &[0.25, 0.5]), vec![(2, small.to_vec())]);
    }

    #[test]
    fn rounded_boxes_stay_inside_their_box() {
        for round in [0.0, 0.3, 1.0] {
            let half = vec2(60.0, 20.0);
            let pts = rounded_box(half, round);
            assert!(pts.len() >= 4);
            assert!(pts.iter().all(|p| p.x.abs() <= half.x + 0.01 && p.y.abs() <= half.y + 0.01), "{round}");
            // It reaches every side of the box it is drawn in.
            assert!(pts.iter().any(|p| (p.x - half.x).abs() < 0.01) && pts.iter().any(|p| (p.y + half.y).abs() < 0.01), "{round}");
        }
    }
}
