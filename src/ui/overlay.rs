//! Controller overlay: a borderless, transparent, always-on-top window (its own process, `--overlay`)
//! that shows the controller (or a keyboard and mouse) and lights up presses. It can be dragged and
//! resized only while Padloom is in front on the Overlay tab; with anything else in front it shows and
//! lets clicks through, and with Padloom in front on another tab it stays out of the way.
//! The Overlay tab in the main app edits its settings; the overlay follows them live.

use super::App;
use super::controller::{self, PaintOpts};
use super::theme::*;
use crate::engine::{self, Status};
use crate::mapping::PadSnapshot;
use crate::model::*;
use crate::storage;
use eframe::egui::{self, Color32, Rounding, Stroke, Vec2, ViewportCommand, vec2};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime};

/// Where one overlay sits on screen.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Place {
    pos: [f32; 2],
    size: [f32; 2],
}

/// The controller overlay and the keyboard & mouse overlay each remember their own place, so
/// switching between them puts each back where you left it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
struct Geometry {
    controller: Place,
    kbm: Place,
    reset_token: u32,
    /// Where the single overlay sat before each kind had its own place.
    pos: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
}

const DEFAULT_SIZE: [f32; 2] = [420.0, 270.0];
const DEFAULT_KBM_SIZE: [f32; 2] = [760.0, 230.0];

impl Default for Geometry {
    fn default() -> Self {
        Self { controller: Place { pos: [120.0, 120.0], size: DEFAULT_SIZE }, kbm: Place { pos: [120.0, 420.0], size: DEFAULT_KBM_SIZE }, reset_token: 0, pos: None, size: None }
    }
}

impl Geometry {
    fn fresh(reset_token: u32) -> Self {
        Self { reset_token, ..Self::default() }
    }

    fn place(&mut self, kbm: bool) -> &mut Place {
        if kbm { &mut self.kbm } else { &mut self.controller }
    }
}

fn geometry_path() -> std::path::PathBuf {
    storage::root().join("overlay.json")
}

/// The size to shrink the window to so it hugs its picture, if it is noticeably bigger.
fn hug(window: Vec2, tight: Vec2) -> Option<Vec2> {
    let tight = Vec2::new(tight.x.ceil().max(120.0), tight.y.ceil().max(80.0));
    (window.x - tight.x > 1.5 || window.y - tight.y > 1.5).then(|| tight.min(window))
}

fn usable(p: &Place) -> bool {
    p.size[0] >= 120.0 && p.size[1] >= 80.0
}

/// The saved places, or the defaults when there are none or "Reset position" was pressed since.
fn load_geometry(reset_token: u32) -> Geometry {
    let saved: Option<Geometry> = std::fs::read(geometry_path()).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let Some(mut g) = saved.filter(|g| g.reset_token == reset_token) else { return Geometry::fresh(reset_token) };
    // An older file holds one place: the controller overlay keeps it.
    if let (Some(pos), Some(size)) = (g.pos.take(), g.size.take()) {
        g.controller = Place { pos, size };
    }
    let fresh = Geometry::fresh(reset_token);
    if !usable(&g.controller) {
        g.controller = fresh.controller;
    }
    if !usable(&g.kbm) {
        g.kbm = fresh.kbm;
    }
    g
}

fn save_geometry(g: &Geometry) {
    if let Ok(data) = serde_json::to_vec_pretty(g) {
        let _ = std::fs::create_dir_all(storage::root());
        let _ = std::fs::write(geometry_path(), data);
    }
}

/// The main window tells the overlay which tab it is on through a window property, which the
/// overlay process can read straight off the window.
const TAB_PROP: &str = "PadloomTab";
const TAB_OTHER: isize = 1;
const TAB_OVERLAY: isize = 2;

/// Called by the main app every frame.
pub fn publish_tab(hwnd: isize, on_overlay_tab: bool) {
    if hwnd != 0 {
        let name = crate::platform::wide(TAB_PROP);
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetPropW(hwnd as _, name.as_ptr(), (if on_overlay_tab { TAB_OVERLAY } else { TAB_OTHER }) as _) };
    }
}

/// What the overlay does with the mouse, decided by which window is in front.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// Padloom is in front on the Overlay tab: the overlay can be dragged and resized.
    Edit,
    /// Padloom is in front on another tab: the overlay is out of the way.
    Hidden,
    /// Anything else is in front: the overlay shows and clicks go through it.
    Shown,
}

/// The window in front and the process it belongs to.
fn foreground() -> (isize, u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        if !hwnd.is_null() {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        (hwnd as isize, pid)
    }
}

fn tab_of(hwnd: isize) -> isize {
    if hwnd == 0 {
        return 0;
    }
    let name = crate::platform::wide(TAB_PROP);
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetPropW(hwnd as _, name.as_ptr()) as isize }
}

/// Pure rule for the overlay's mode. `front` is who is in front; `was` is the mode last frame.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Front {
    Padloom,
    Overlay,
    Other,
}

fn mode_for(front: Front, on_overlay_tab: bool, was: Mode) -> Mode {
    match front {
        Front::Padloom if on_overlay_tab => Mode::Edit,
        Front::Padloom => Mode::Hidden,
        // Clicking the overlay to drag it puts the overlay itself in front: keep editing.
        Front::Overlay if on_overlay_tab && was == Mode::Edit => Mode::Edit,
        _ => Mode::Shown,
    }
}

/// Automatic switching: which overlay to change to, if any. `pad` and `keys` say whether a real
/// controller and the real keyboard or mouse are in use (inputs Padloom makes itself never count),
/// `showing_kbm` is what is up now and `since` how long ago it last changed.
fn auto_choice(pad: bool, keys: bool, showing_kbm: bool, since: Duration) -> Option<bool> {
    // Both at once says nothing, and a short pause after a change stops it flickering.
    if pad == keys || since < Duration::from_millis(600) {
        return None;
    }
    (keys != showing_kbm).then_some(keys)
}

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
    /// Which overlay the window is currently placed for (keyboard & mouse or controller).
    placed_kbm: bool,
    /// The window is being moved to another place: don't record where it is until then.
    settling: Option<Instant>,
    mode: Mode,
    /// Padloom's main window, once seen in front.
    main_hwnd: isize,
    /// With automatic switching on: which overlay the device in use last asked for, and when.
    auto_kbm: Option<bool>,
    auto_at: Instant,
}

impl OverlayApp {
    fn reload_config(&mut self) {
        let path = storage::root().join("config.json");
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if mtime != self.config_mtime {
            self.config_mtime = mtime;
            self.config = storage::load_config();
            // The overlay is its own process: it has to be told the mouse design setting too.
            crate::mice::set_look(self.config.keyboard_look);
            crate::keyboards::set_look(self.config.keyboard_look);
            crate::keyboards::set_choice(&self.config.keyboard_pic);
            crate::design::set_active(self.config.design_on.then_some(&self.config.design));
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

        // Who is in front decides whether the overlay can be moved, shows click-through, or hides.
        let (fg, fg_pid) = foreground();
        let front = if crate::siege::hand::named(fg) {
            // Over the game, for the mouse's sake: it is still the game that is played.
            Front::Other
        } else if self.parent == Some(fg_pid) {
            if tab_of(fg) != 0 {
                self.main_hwnd = fg;
            }
            Front::Padloom
        } else if fg_pid == std::process::id() {
            Front::Overlay
        } else {
            Front::Other
        };
        self.mode = mode_for(front, tab_of(self.main_hwnd) == TAB_OVERLAY, self.mode);
        let passthrough = self.mode != Mode::Edit;

        let mut listed = self.gilrs.as_mut().and_then(|g| engine::read_first_pad(g, &self.config));
        // Always asked, so it knows which controllers Windows lists and leaves those alone.
        let direct = engine::read_first_direct(self.gilrs.as_ref(), &self.direct, &self.config);
        if let (Some(g), Some((shown, ..))) = (self.gilrs.as_ref(), listed.as_mut()) {
            engine::fill_virtual_ps4(g, &self.config, direct.as_ref().map(|d| &d.0), shown);
        }
        // Automatic switching: show whichever is being used. While Padloom is in front on the Overlay
        // tab the choice made there is shown instead, so each overlay can be put in its place.
        if o.auto_switch && self.mode != Mode::Edit {
            crate::kbm::observe();
            let pad = self.gilrs.as_ref().is_some_and(|g| engine::real_pad_in_use(g, &self.config)) || direct.as_ref().is_some_and(|(s, ..)| engine::in_use(s));
            if let Some(kbm) = auto_choice(pad, crate::kbm::any_pressed(), self.auto_kbm.unwrap_or(o.kbm), self.auto_at.elapsed()) {
                self.auto_kbm = Some(kbm);
                self.auto_at = Instant::now();
            }
        } else {
            self.auto_kbm = None;
        }
        let kbm = self.auto_kbm.unwrap_or(o.kbm);

        // Apply window behaviour when it changes.
        if self.applied != Some((o.always_on_top, passthrough)) {
            self.applied = Some((o.always_on_top, passthrough));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if o.always_on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(passthrough));
        }
        let mut move_to = None;
        if o.reset_token != self.geometry.reset_token {
            self.geometry = Geometry::fresh(o.reset_token);
            move_to = Some(*self.geometry.place(kbm));
            save_geometry(&self.geometry);
        }
        // Switching between controller and keyboard & mouse: each goes back to its own place.
        if kbm != self.placed_kbm {
            self.placed_kbm = kbm;
            move_to = Some(*self.geometry.place(kbm));
            save_geometry(&self.geometry);
        }
        if let Some(place) = move_to {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(place.pos[0], place.pos[1])));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::from(place.size)));
            self.settling = Some(Instant::now());
            self.geometry_changed = None;
        }
        self.settling = self.settling.filter(|t| t.elapsed() < Duration::from_millis(500));

        // Track where the user puts it; save once it settles.
        let (outer, inner) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
        if let (Some(outer), Some(inner), None) = (outer, inner, self.settling) {
            let now = Place { pos: [outer.min.x, outer.min.y], size: [inner.width(), inner.height()] };
            let kbm = self.placed_kbm;
            if now != *self.geometry.place(kbm) && usable(&now) {
                *self.geometry.place(kbm) = now;
                self.geometry_changed = Some(Instant::now());
            }
        }
        // While it can be moved, the frame hugs the keyboard and mouse: once a resize has come to
        // rest, the window gives up whatever space is left over beside or above them.
        if kbm && self.mode == Mode::Edit && self.settling.is_none() && self.geometry_changed.is_none() && !crate::platform::key_is_down(0x01) {
            if let Some(inner) = inner {
                let tight = super::kbm_overlay::fit(inner.size() - Vec2::splat(12.0), o.kbm_size) + Vec2::splat(12.0);
                if let Some(size) = hug(inner.size(), tight) {
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                    self.settling = Some(Instant::now());
                }
            }
        }
        if self.geometry_changed.is_some_and(|t| t.elapsed() > Duration::from_millis(600)) {
            self.geometry_changed = None;
            save_geometry(&self.geometry);
        }

        let (snap, detected, detected_edge) = listed
            .or(direct)
            .unwrap_or((PadSnapshot::default(), self.config.last_kind, self.config.last_edge));
        let kind = o.model.kind(detected);
        let edge = o.model.edge(detected_edge);
        crate::pictures::PictureModel::set_pad_name(&self.config.last_pad_name);
        // The overlay runs in its own process, so it works out the app's glow from the saved settings.
        let app_glow = super::theme::Palette::build(self.config.theme, self.config.accent, self.config.input_glow).glow;
        let glow = overlay_glow(o.glow, app_glow);

        let fill = if self.mode == Mode::Hidden { Color32::TRANSPARENT } else { bg_colour(o.background) };
        egui::CentralPanel::default().frame(egui::Frame::none().fill(fill)).show(ctx, |ui| {
            let rect = ui.max_rect();
            if self.mode == Mode::Hidden {
                return;
            }
            ui.set_opacity(o.opacity.clamp(0.1, 1.0));
            if kbm {
                // Its own watcher, so keys Padloom rebinds (and hides from other apps) still light up.
                crate::kbm::observe();
                super::kbm_overlay::paint(ui, rect.shrink(6.0), o.kbm_size, crate::kbm::pressed, glow);
            } else {
                controller::paint(ui, rect.shrink(6.0), None, &snap, kind, &PaintOpts { target: None, move_sticks: o.move_sticks, glow, slot: "overlay", edge, cutout: o.remove_picture_bg });
            }

            if self.mode == Mode::Edit {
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
                if resp.drag_started() {
                    match dir {
                        Some(d) => ctx.send_viewport_cmd(ViewportCommand::BeginResize(d)),
                        None => ctx.send_viewport_cmd(ViewportCommand::StartDrag),
                    }
                }
                // A frame while it can be moved, so its edges can be found; brighter under the pointer.
                let alpha = if resp.hovered() || dir.is_some() { 110 } else { 50 };
                ui.painter().rect_stroke(rect.shrink(1.0), Rounding::same(8.0), Stroke::new(1.0_f32, Color32::from_white_alpha(alpha)));
            }
        });
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

/// Entry point for `Padloom.exe --overlay`.
pub fn run_overlay(parent: Option<u32>) -> eframe::Result<()> {
    let config = storage::load_config();
    let mut geometry = load_geometry(config.overlay.reset_token);
    let placed_kbm = config.overlay.kbm;
    let place = *geometry.place(placed_kbm);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Padloom Overlay")
        // Only the main window gets a taskbar button; OBS Window Capture still finds the overlay by title.
        .with_taskbar(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_min_inner_size([120.0, 80.0])
        .with_inner_size(place.size)
        .with_position(place.pos)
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
                placed_kbm,
                settling: None,
                // Click-through until the first frame works out who is in front.
                mode: Mode::Shown,
                main_hwnd: 0,
                auto_kbm: None,
                auto_at: Instant::now(),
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
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            self.header(ui, "Overlay", cfg);
            page_scroll(ui, |ui| {
                let o = &mut cfg.overlay;
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, "Show overlay", "A floating controller (or keyboard and mouse) that lights up as you press. Capture it in OBS with Window Capture: \"Padloom Overlay\".", &mut o.enabled);
                    ui.horizontal(|ui| {
                        ui.label(tx("Shows"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            segmented(ui, &mut o.kbm, &[(true, "Keyboard & mouse"), (false, "Controller")]);
                        });
                    });
                    toggle_row(ui, "Switch automatically", "Shows the controller while you use it and the keyboard and mouse while you use those. A button rebound to the other device doesn't switch it.", &mut o.auto_switch);
                    if o.auto_switch {
                        ui.label(rt("While this tab is open the overlay shows the one picked above, so you can put each where you want it.").size(12.0).color(pal().muted));
                    }
                    if o.kbm || o.auto_switch {
                        ui.horizontal(|ui| {
                            ui.label(tx("Keyboard size"));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                segmented(ui, &mut o.kbm_size, &[(KbmSize::Small, "Small"), (KbmSize::Gaming, "Gaming"), (KbmSize::Full, "Compact"), (KbmSize::Complete, "Full size")]);
                            });
                        });
                    }
                    if !o.kbm || o.auto_switch {
                    ui.horizontal(|ui| {
                        ui.label(tx("Controller"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("overlay-model").width(220.0).selected_text(tx(o.model.label())).show_ui(ui, |ui| {
                                for m in OverlayModel::ALL {
                                    ui.selectable_value(&mut o.model, m, tx(m.label()));
                                }
                            });
                        });
                    });
                    }
                });
                ui.add_space(12.0);
                match_card_settings(ui, &mut cfg.match_card, &mut cfg.discord);
                ui.add_space(12.0);
                if siege_settings(ui, &mut cfg.siege) {
                    self.open_siege_settings();
                }
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let s = &mut cfg.stream;
                    toggle_row(ui, "Browser source for streaming", "The controller as a web page with a see-through background, for OBS and other streaming software. It is served from this PC only and can't be reached from anywhere else", &mut s.on);
                    if s.on {
                        let address = crate::stream::address(s.port);
                        ui.horizontal(|ui| {
                            ui.label(tx("Address"));
                            ui.add(egui::Label::new(egui::RichText::new(&address).monospace().color(pal().text)).selectable(true));
                            if ui.add(ghost_button("Copy")).clicked() {
                                ui.ctx().copy_text(address.clone());
                            }
                            if ui.add(ghost_button("Open")).on_hover_text(tx("Shows it in your web browser")).clicked() {
                                crate::platform::open_url(&address);
                            }
                        });
                        ui.label(rt("In OBS: add a Browser source, paste the address, and set it to 800 wide and 520 high. Put ?colour=ff5c6c on the end of the address to change the colour pressed buttons light up in.").size(12.0).color(pal().muted));
                        toggle_row(ui, "Show what games receive", "Draws the controller after Padloom's rebinds, as the virtual controller shows it, in place of what you physically press", &mut s.sent);
                        match crate::stream::problem() {
                            Some(e) => {
                                ui.label(rt(tf!("The page couldn't be started: {e}. Another program may be using that port.")).size(12.0).color(pal().danger));
                            }
                            None => {
                                let n = crate::stream::watchers();
                                ui.label(rt(if n == 0 { "Ready. Nothing is showing it yet.".to_string() } else { tf!("Sources showing it: {n}") }).size(12.0).color(pal().teal));
                            }
                        }
                    }
                });
                ui.add_space(10.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Window");
                    toggle_row(ui, "Always on top", "Stays above games in borderless or windowed mode. No window can draw over exclusive fullscreen.", &mut o.always_on_top);
                    ui.label(rt("While this tab is open, drag the overlay anywhere on screen or drag an edge or corner to resize it. The controller overlay and the keyboard & mouse overlay each keep their own place. With a game or anything else in front the overlay stays put and clicks go straight through it; on Padloom's other tabs it hides until you switch away from Padloom.").size(12.0).color(pal().muted));
                    if ui.add(ghost_button("Reset position and size")).clicked() {
                        o.reset_token = o.reset_token.wrapping_add(1);
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Look");
                    ui.horizontal(|ui| {
                        ui.label(tx("Background"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            segmented(ui, &mut o.background, &[(OverlayBackground::Magenta, "Magenta"), (OverlayBackground::Green, "Green screen"), (OverlayBackground::Dark, "Dark"), (OverlayBackground::Transparent, "Transparent")]);
                        });
                    });
                    ui.label(tx("Press colour"));
                    let app_glow = pal().glow;
                    let options: Vec<Swatch<GlowColour>> = GlowColour::ALL
                        .iter()
                        .map(|g| Swatch { value: *g, colour: overlay_glow(*g, app_glow), name: g.label(), follows: *g == GlowColour::MatchApp })
                        .collect();
                    swatches(ui, &mut o.glow, &options);
                    ui.horizontal(|ui| {
                        ui.label(tx("Opacity"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::Slider::new(&mut o.opacity, 0.2..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                        });
                    });
                    if !o.kbm {
                        toggle_row(ui, "Move sticks", "Thumbstick caps follow your sticks", &mut o.move_sticks);
                        toggle_row(ui, "Remove picture background", "Show only the controller, not the dark backdrop of its picture", &mut o.remove_picture_bg);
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
                    // The keyboard gets a preview as wide as the layout it shows.
                    let (w, ratio) = if o.kbm { (ui.available_width().min(860.0), (1.0 / super::kbm_overlay::aspect(o.kbm_size)).clamp(0.2, 0.62)) } else { (ui.available_width().min(520.0), 0.62) };
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), w * ratio), egui::Sense::hover());
                    let preview = egui::Rect::from_center_size(rect.center(), vec2(w, w * ratio));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_mode_follows_focus_and_tab() {
        // Padloom in front: movable on the Overlay tab, hidden on the others.
        assert_eq!(mode_for(Front::Padloom, true, Mode::Shown), Mode::Edit);
        assert_eq!(mode_for(Front::Padloom, false, Mode::Edit), Mode::Hidden);
        // Something else in front: shown and click-through, whatever tab Padloom is on.
        assert_eq!(mode_for(Front::Other, true, Mode::Edit), Mode::Shown);
        assert_eq!(mode_for(Front::Other, false, Mode::Hidden), Mode::Shown);
        // Dragging puts the overlay itself in front; that must not end the drag.
        assert_eq!(mode_for(Front::Overlay, true, Mode::Edit), Mode::Edit);
        assert_eq!(mode_for(Front::Overlay, true, Mode::Shown), Mode::Shown);
        assert_eq!(mode_for(Front::Overlay, false, Mode::Edit), Mode::Shown);
    }

    #[test]
    fn auto_switch_follows_the_device_in_use() {
        let long = Duration::from_secs(5);
        // Keys while the controller shows: switch to keyboard & mouse, and the other way round.
        assert_eq!(auto_choice(false, true, false, long), Some(true));
        assert_eq!(auto_choice(true, false, true, long), Some(false));
        // Already showing the right one, nothing in use, or both in use: stay.
        assert_eq!(auto_choice(false, true, true, long), None);
        assert_eq!(auto_choice(true, false, false, long), None);
        assert_eq!(auto_choice(false, false, true, long), None);
        assert_eq!(auto_choice(true, true, false, long), None);
        // Not again straight after a change.
        assert_eq!(auto_choice(false, true, false, Duration::from_millis(100)), None);
    }

    #[test]
    fn the_frame_hugs_the_keyboard_and_mouse() {
        // Space left over beside the mouse is given up; a window that already fits is left alone.
        assert_eq!(hug(Vec2::new(620.0, 230.0), Vec2::new(468.2, 230.0)), Some(Vec2::new(469.0, 230.0)));
        assert_eq!(hug(Vec2::new(469.0, 230.0), Vec2::new(468.2, 230.0)), None);
        assert_eq!(hug(Vec2::new(469.0, 300.0), Vec2::new(469.0, 229.5)), Some(Vec2::new(469.0, 230.0)));
        // Whatever the space, the picture fills one direction of it exactly and never spills.
        for size in [KbmSize::Small, KbmSize::Gaming, KbmSize::Full] {
            for avail in [Vec2::new(600.0, 220.0), Vec2::new(300.0, 400.0)] {
                let f = super::super::kbm_overlay::fit(avail, size);
                assert!(f.x <= avail.x + 0.01 && f.y <= avail.y + 0.01);
                assert!((f.x - avail.x).abs() < 0.01 || (f.y - avail.y).abs() < 0.01);
            }
        }
    }

    #[test]
    fn each_overlay_keeps_its_own_place() {
        let mut g = Geometry::fresh(3);
        assert_ne!(g.controller.pos, g.kbm.pos);
        *g.place(true) = Place { pos: [900.0, 40.0], size: [800.0, 240.0] };
        *g.place(false) = Place { pos: [10.0, 700.0], size: [300.0, 200.0] };
        let back: Geometry = serde_json::from_slice(&serde_json::to_vec(&g).unwrap()).unwrap();
        assert_eq!(back.kbm.pos, [900.0, 40.0]);
        assert_eq!(back.controller.pos, [10.0, 700.0]);
        // A file from before the split still loads: its one place is the controller's.
        let old: Geometry = serde_json::from_str(r#"{"pos":[55.0,66.0],"size":[400.0,250.0],"reset_token":3}"#).unwrap();
        assert_eq!(old.pos, Some([55.0, 66.0]));
        assert_eq!(old.kbm, Geometry::default().kbm);
    }
}

/// The three panels over Siege in short; all there is to set about them is with the tracker.
/// Says whether that is asked for.
fn siege_settings(ui: &mut egui::Ui, c: &mut crate::siege::cfg::Cfg) -> bool {
    let mut more = false;
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        toggle_row(ui, "Siege damage report", "In Rainbow Six Siege: who you hurt and who hurt you, from the end of each round until the next one starts. Match Replay has to be on in the game's settings.", &mut c.report.on);
        toggle_row(ui, "Siege scoreboard", "Careers, stats, bans and every round so far, while you hold its key.", &mut c.board.on);
        toggle_row(ui, "Siege tracker over the game", "Home, leaderboards, your profile and the live match, without leaving the game.", &mut c.app.on);
        ui.add_space(4.0);
        more = ui.add(ghost_button("All Siege settings")).on_hover_text(tx("Keys, places, columns, colours and more")).clicked();
    });
    more
}

fn match_card_settings(ui: &mut egui::Ui, m: &mut MatchCardCfg, discord: &mut crate::model::DiscordCfg) {
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        toggle_row(ui, "Card after each match", "When a match ends, your stats come up in the corner of the screen for a few seconds. Rainbow Six Siege has a card of its own, in the Tracker tab.", &mut m.on);
        if !m.on {
            return;
        }
        setting_row(ui, "During the match", "A small strip with your stats so far: in Rocket League your goals, shots, and how many of them went in, in Siege your kills, deaths and assists as of the last round", |ui| {
            segmented(ui, &mut m.during, &[(During::Always, "Always"), (During::Moments, "After goals and rounds"), (During::Off, "Off")]);
        });
        let mut asked = discord.asks_games();
        if toggle_row(ui, "Take the stats from the game", "Rocket League, Counter-Strike 2, Dota 2 and League of Legends give them to Padloom themselves. It switches \"Take the score from the game\" for all four; the Discord tab has it for each one.", &mut asked) {
            discord.ask_games(asked);
        }
        toggle_row(ui, "Read the scoreboard in other games", "Padloom looks at the game's screen for the scoreboard, finds your name on it and reads your row. The game isn't touched, and nothing is saved or sent.", &mut m.boards);
        if m.boards {
            setting_row(ui, "Your names in games", "How Padloom knows your row. Put commas between several; your name in the Tracker tab counts too.", |ui| {
                ui.add(egui::TextEdit::singleline(&mut m.names).margin(egui::Margin::symmetric(10.0, 7.0)).desired_width(220.0).char_limit(200));
            });
            if let Some(why) = crate::scoreboard::trouble() {
                ui.add(egui::Label::new(rt(why).size(12.0).color(pal().danger)).wrap());
            }
        }
        ui.add_space(4.0);
        if ui.add(ghost_button(if crate::matches::has_last() { "Show the last one now" } else { "Show an example" })).clicked() {
            crate::matches::show_last();
        }
    });
}
