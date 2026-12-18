//! Controller overlay: a borderless, transparent, always-on-top window (its own process, `--overlay`)
//! that shows the controller and lights up presses. Drag to move, drag an edge to resize; when locked it
//! is click-through. The Overlay tab in the main app edits its settings; the overlay follows them live.

use super::App;
use super::controller::{self, PaintOpts};
use super::theme::*;
use crate::engine::{self, Status};
use crate::mapping::PadSnapshot;
use crate::model::*;
use crate::storage;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2, ViewportCommand, vec2};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Geometry {
    pos: [f32; 2],
    size: [f32; 2],
    reset_token: u32,
}

fn geometry_path() -> std::path::PathBuf {
    storage::root().join("overlay.json")
}

fn load_geometry() -> Option<Geometry> {
    std::fs::read(geometry_path()).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

fn save_geometry(g: &Geometry) {
    if let Ok(data) = serde_json::to_vec_pretty(g) {
        let _ = std::fs::create_dir_all(storage::root());
        let _ = std::fs::write(geometry_path(), data);
    }
}

const DEFAULT_SIZE: [f32; 2] = [420.0, 270.0];

/// The overlay's press colour: its own fixed choice, or the app's input light-up colour.
fn overlay_glow(g: GlowColour, app_glow: Color32) -> Color32 {
    g.rgb().map_or(app_glow, |[r, g, b]| Color32::from_rgb(r, g, b))
}

fn bg_colour(b: OverlayBackground) -> Color32 {
    match b {
        OverlayBackground::Transparent => Color32::TRANSPARENT,
        OverlayBackground::Dark => Color32::from_rgba_unmultiplied(0x0F, 0x11, 0x17, 230),
        OverlayBackground::Green => Color32::from_rgb(0x00, 0xFF, 0x00),
        OverlayBackground::Magenta => Color32::from_rgb(0xFF, 0x00, 0xFF),
    }
}

struct OverlayApp {
    gilrs: Option<gilrs::Gilrs>,
    direct: crate::hidpad::DirectPads,
    config: Config,
    config_mtime: Option<SystemTime>,
    last_poll: Instant,
    geometry: Geometry,
    geometry_changed: Option<Instant>,
    applied: Option<(bool, bool)>,
    parent: Option<u32>,
    /// Focus state last frame, and whether the window was already focused when the current press began.
    was_focused: bool,
    press_was_focused: bool,
}

impl OverlayApp {
    fn reload_config(&mut self) {
        let path = storage::root().join("config.json");
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if mtime != self.config_mtime {
            self.config_mtime = mtime;
            self.config = storage::load_config();
        }
    }
}

impl eframe::App for OverlayApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.last_poll.elapsed() > Duration::from_millis(400) {
            self.last_poll = Instant::now();
            self.reload_config();
            if !self.config.overlay.enabled || self.parent.is_some_and(|p| !crate::platform::process_alive(p)) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        let o = self.config.overlay;

        // Apply window behaviour when it changes.
        if self.applied != Some((o.always_on_top, o.locked)) {
            self.applied = Some((o.always_on_top, o.locked));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if o.always_on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(o.locked));
        }
        if o.reset_token != self.geometry.reset_token {
            self.geometry = Geometry { pos: [120.0, 120.0], size: DEFAULT_SIZE, reset_token: o.reset_token };
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(120.0, 120.0)));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::from(DEFAULT_SIZE)));
            save_geometry(&self.geometry);
        }

        // Track where the user puts it; save once it settles.
        let (outer, inner) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
        if let (Some(outer), Some(inner)) = (outer, inner) {
            let now = Geometry { pos: [outer.min.x, outer.min.y], size: [inner.width(), inner.height()], reset_token: self.geometry.reset_token };
            if now != self.geometry {
                self.geometry = now;
                self.geometry_changed = Some(Instant::now());
            }
        }
        if self.geometry_changed.is_some_and(|t| t.elapsed() > Duration::from_millis(600)) {
            self.geometry_changed = None;
            save_geometry(&self.geometry);
        }

        let listed = self.gilrs.as_mut().and_then(|g| engine::read_first_pad(g, &self.config));
        // Always asked, so it knows which controllers Windows lists and leaves those alone.
        let direct = engine::read_first_direct(self.gilrs.as_ref(), &self.direct, &self.config);
        let (snap, detected, detected_edge) = listed
            .or(direct)
            .unwrap_or((PadSnapshot::default(), self.config.last_kind, self.config.last_edge));
        let kind = o.model.kind(detected);
        let edge = o.model.edge(detected_edge);
        // The overlay runs in its own process, so it works out the app's glow from the saved settings.
        let app_glow = super::theme::Palette::build(self.config.theme, self.config.accent, self.config.input_glow).glow;
        let glow = overlay_glow(o.glow, app_glow);

        egui::CentralPanel::default().frame(egui::Frame::none().fill(bg_colour(o.background))).show(ctx, |ui| {
            let rect = ui.max_rect();
            ui.set_opacity(o.opacity.clamp(0.1, 1.0));
            if o.kbm {
                // Its own watcher, so keys Padloom rebinds (and hides from other apps) still light up.
                crate::kbm::observe();
                super::kbm_overlay::paint(ui, rect.shrink(6.0), o.kbm_size, crate::kbm::pressed, glow);
            } else {
                controller::paint(ui, rect.shrink(6.0), None, &snap, kind, &PaintOpts { target: None, move_sticks: o.move_sticks, glow, slot: "overlay", edge, cutout: o.remove_picture_bg });
            }

            // Only a focused overlay moves: the first click selects it, then drag to move or resize.
            // A stray click while playing never shifts it.
            let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
            if ctx.input(|i| i.pointer.any_pressed()) {
                self.press_was_focused = self.was_focused;
            }
            self.was_focused = focused;
            if !o.locked && focused {
                // Move by dragging anywhere; resize from an 8 px edge band.
                let resp = ui.interact(rect, ui.id().with("drag"), egui::Sense::click_and_drag());
                let edge = 8.0;
                let dir = ctx.pointer_hover_pos().and_then(|p| {
                    let (l, r, t, b) = (p.x - rect.left() < edge, rect.right() - p.x < edge, p.y - rect.top() < edge, rect.bottom() - p.y < edge);
                    use egui::viewport::ResizeDirection as D;
                    match (l, r, t, b) {
                        (true, _, true, _) => Some(D::NorthWest),
                        (_, true, true, _) => Some(D::NorthEast),
                        (true, _, _, true) => Some(D::SouthWest),
                        (_, true, _, true) => Some(D::SouthEast),
                        (true, ..) => Some(D::West),
                        (_, true, ..) => Some(D::East),
                        (_, _, true, _) => Some(D::North),
                        (_, _, _, true) => Some(D::South),
                        _ => None,
                    }
                });
                if let Some(d) = dir {
                    use egui::viewport::ResizeDirection as D;
                    ctx.set_cursor_icon(match d {
                        D::North | D::South => egui::CursorIcon::ResizeVertical,
                        D::East | D::West => egui::CursorIcon::ResizeHorizontal,
                        D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
                        _ => egui::CursorIcon::ResizeNeSw,
                    });
                } else if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
                if resp.drag_started() && self.press_was_focused {
                    match dir {
                        Some(d) => ctx.send_viewport_cmd(ViewportCommand::BeginResize(d)),
                        None => ctx.send_viewport_cmd(ViewportCommand::StartDrag),
                    }
                }
                // A faint frame while the pointer is over an unlocked overlay, so its edges can be found.
                if resp.hovered() || dir.is_some() {
                    ui.painter().rect_stroke(rect.shrink(1.0), Rounding::same(8.0), Stroke::new(1.0_f32, Color32::from_white_alpha(70)));
                }
            }
        });
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

/// Entry point for `Padloom.exe --overlay`.
pub fn run_overlay(parent: Option<u32>) -> eframe::Result<()> {
    let config = storage::load_config();
    let geometry = load_geometry().filter(|g| g.reset_token == config.overlay.reset_token && g.size[0] >= 120.0 && g.size[1] >= 80.0).unwrap_or(Geometry {
        pos: [120.0, 120.0],
        size: DEFAULT_SIZE,
        reset_token: config.overlay.reset_token,
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Padloom Overlay")
        // Only the main window gets a taskbar button; OBS Window Capture still finds the overlay by title.
        .with_taskbar(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_min_inner_size([120.0, 80.0])
        .with_inner_size(geometry.size)
        .with_position(geometry.pos)
        .with_icon(egui::IconData { rgba: crate::icon::render(64), width: 64, height: 64 });
    if config.overlay.always_on_top {
        viewport = viewport.with_always_on_top();
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "Padloom Overlay",
        options,
        Box::new(move |cc| {
            super::theme::apply(&cc.egui_ctx);
            Ok(Box::new(OverlayApp {
                gilrs: gilrs::Gilrs::new().ok(),
                direct: crate::hidpad::DirectPads::start(),
                config,
                config_mtime: None,
                last_poll: Instant::now(),
                geometry,
                geometry_changed: None,
                applied: None,
                parent,
                was_focused: false,
                press_was_focused: false,
            }))
        }),
    )
}

/// Overlay process handle owned by the main app.
#[derive(Default)]
pub struct OverlayProc {
    child: Option<std::process::Child>,
}

impl OverlayProc {
    /// Starts or stops the overlay process to match the setting. Returns false if the overlay window was
    /// closed by the user (so the setting can be switched off).
    pub fn supervise(&mut self, want: bool) -> bool {
        if let Some(c) = self.child.as_mut() {
            if let Ok(Some(_)) = c.try_wait() {
                self.child = None;
                if want {
                    return false;
                }
            }
        }
        if want && self.child.is_none() {
            if let Ok(exe) = std::env::current_exe() {
                self.child = std::process::Command::new(exe).arg("--overlay").arg(std::process::id().to_string()).spawn().ok();
            }
        }
        if !want {
            // The overlay closes itself within ~0.4 s of seeing the setting off; this is the fallback.
            if let Some(c) = self.child.as_mut() {
                if let Ok(Some(_)) = c.try_wait() {
                    self.child = None;
                }
            }
        }
        true
    }

}

impl App {
    pub(super) fn overlay_page(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Overlay", cfg);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let o = &mut cfg.overlay;
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, "Show overlay", "A floating controller (or keyboard and mouse) that lights up as you press. Capture it in OBS with Window Capture: \"Padloom Overlay\".", &mut o.enabled);
                    ui.horizontal(|ui| {
                        ui.label("Shows");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            segmented(ui, &mut o.kbm, &[(true, "Keyboard & mouse"), (false, "Controller")]);
                        });
                    });
                    if o.kbm {
                        ui.horizontal(|ui| {
                            ui.label("Keyboard size");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                segmented(ui, &mut o.kbm_size, &[(KbmSize::Small, "Small"), (KbmSize::Gaming, "Gaming"), (KbmSize::Full, "Full")]);
                            });
                        });
                    }
                    if !o.kbm {
                    ui.horizontal(|ui| {
                        ui.label("Controller");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("overlay-model").width(220.0).selected_text(o.model.label()).show_ui(ui, |ui| {
                                for m in OverlayModel::ALL {
                                    ui.selectable_value(&mut o.model, m, m.label());
                                }
                            });
                        });
                    });
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Window");
                    toggle_row(ui, "Always on top", "Stays above games in borderless or windowed mode. No window can draw over exclusive fullscreen.", &mut o.always_on_top);
                    toggle_row(ui, "Lock in place", "Locked overlays let clicks pass through to the game. Unlock to move or resize.", &mut o.locked);
                    ui.label(RichText::new("When unlocked: click the overlay once to select it, then drag it anywhere on screen or drag an edge or corner to resize. Clicks on it while it isn't selected never move it.").size(12.0).color(pal().muted));
                    if ui.add(ghost_button("Reset position and size")).clicked() {
                        o.reset_token = o.reset_token.wrapping_add(1);
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Look");
                    ui.horizontal(|ui| {
                        ui.label("Background");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            segmented(ui, &mut o.background, &[(OverlayBackground::Magenta, "Magenta"), (OverlayBackground::Green, "Green screen"), (OverlayBackground::Dark, "Dark"), (OverlayBackground::Transparent, "Transparent")]);
                        });
                    });
                    ui.label("Press colour");
                    let app_glow = pal().glow;
                    let options: Vec<Swatch<GlowColour>> = GlowColour::ALL
                        .iter()
                        .map(|g| Swatch { value: *g, colour: overlay_glow(*g, app_glow), name: g.label(), follows: *g == GlowColour::MatchApp })
                        .collect();
                    swatches(ui, &mut o.glow, &options);
                    ui.horizontal(|ui| {
                        ui.label("Opacity");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::Slider::new(&mut o.opacity, 0.2..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                        });
                    });
                    if !o.kbm {
                        toggle_row(ui, "Move sticks", "Thumbstick caps follow your sticks", &mut o.move_sticks);
                        toggle_row(ui, "Remove picture background", "With your own controller picture, show only the controller, not the backdrop it came on", &mut o.remove_picture_bg);
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Preview");
                    let pad = status.pads.get(self.selected_pad).or(status.pads.first());
                    let snap = pad.map(|p| p.snap).unwrap_or_default();
                    let kind = o.model.kind(self.kind);
                    let edge = o.model.edge(self.edge);
                    let w = ui.available_width().min(520.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), w * 0.62), egui::Sense::hover());
                    let preview = egui::Rect::from_center_size(rect.center(), vec2(w, w * 0.62));
                    ui.painter().rect_filled(preview, Rounding::same(10.0), if o.background == OverlayBackground::Transparent { pal().inset } else { bg_colour(o.background) });
                    let glow = overlay_glow(o.glow, pal().glow);
                    if o.kbm {
                        crate::kbm::observe();
                        super::kbm_overlay::paint(ui, preview.shrink(8.0), o.kbm_size, crate::kbm::pressed, glow);
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
                    } else {
                        controller::paint(ui, preview.shrink(8.0), None, &snap, kind, &PaintOpts { target: None, move_sticks: o.move_sticks, glow, slot: "preview", edge, cutout: o.remove_picture_bg });
                    }
                });
            });
        });
    }
}
