mod controller;
mod designer;
mod editor;
mod guide;
mod intro;
mod scripts_page;
mod execution_page;
mod script_library;
mod kbm_page;
mod battery_page;
mod battery_dock;
mod discord_page;
mod kbm_overlay;
mod game_macros;
mod macros;
mod overlay;
mod picture;
mod setup;
mod chrome;
mod theme;
mod transfer;

pub use overlay::run_overlay;
pub use battery_dock::run as run_battery_dock;

use crate::engine::{Shared, Status};
use crate::model::*;
use crate::updater::{self, SharedUpdate, UpdateState};
use crate::{icon, platform, storage, tray};
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, Vec2, vec2};
use editor::Capture;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use theme::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Controller,
    Kbm,
    Battery,
    Discord,
    Designer,
    Profiles,
    Macros,
    Scripts,
    Execution,
    GameMacros,
    Overlay,
    AutoSwitch,
    Settings,
}

/// Width of the navigation column; the title bar matches it.
const SIDEBAR_W: f32 = 224.0;

pub struct App {
    shared: Arc<Shared>,
    hwnd: Arc<AtomicIsize>,
    tray: Option<tray::Tray>,
    tray_error: Option<String>,
    /// Driver install progress, and the last checked (ViGEmBus, HidHide) installed state.
    drivers: crate::drivers::Shared,
    driver_status: Option<(bool, bool)>,
    logo: egui::TextureHandle,
    page: Page,
    edit: Profile,
    edit_set: usize,
    /// The set the Keyboard & mouse page is on: it keeps its own, apart from the controller's.
    kbm_set: usize,
    selected: Element,
    selected_pad: usize,
    cap: Capture,
    dirty_since: Option<Instant>,
    first_frame: bool,
    start_hidden: bool,
    /// Until this instant, keep the window hidden at startup (eframe re-shows it after the first paint).
    hide_until: Option<Instant>,
    tray_retry: Option<Instant>,
    tray_tries: u32,
    new_name: String,
    rename: Option<(String, String)>,
    toast: Option<(String, Instant, bool)>,
    snapshot: Option<SnapshotJob>,
    kind: ControllerKind,
    update: SharedUpdate,
    /// Why the last try at installing an update failed, for the popup to say.
    update_error: Arc<std::sync::Mutex<Option<String>>>,
    /// A version the user carried on without, after it failed to install.
    update_skipped: Option<String>,
    learning: Option<(Btn, Vec<u32>, Instant)>,
    /// The settings popup for `selected` is open.
    editor_open: bool,
    /// When the page last changed, for the fade-in.
    page_changed: Option<Instant>,
    /// When the start-up intro began; `intro_done` once it has played or was skipped.
    intro_start: Option<Instant>,
    intro_done: bool,
    mac: macros::MacroUi,
    setup: Option<setup::SetupWizard>,
    game_sel: usize,
    overlay_proc: overlay::OverlayProc,
    battery_dock: battery_dock::DockProc,
    /// Devices already warned about for a low battery, until they are charged again.
    battery_warned: Vec<String>,
    export_dlg: Option<transfer::ExportDialog>,
    edge: bool,
    import_checked: Option<Instant>,
}

pub struct SnapshotJob {
    path: std::path::PathBuf,
    page: Page,
    selected: Element,
    frame: u32,
    setup: bool,
    export: bool,
    /// Controller page without the settings popup.
    closed: bool,
    /// Turn on turbo and the advanced stick settings so they show.
    snapshot_extras: bool,
}

impl SnapshotJob {
    pub fn new(path: std::path::PathBuf, view: &str) -> Self {
        let (page, selected) = match view {
            "profiles" => (Page::Profiles, Element::Button(Btn::A)),
            "auto" => (Page::AutoSwitch, Element::Button(Btn::A)),
            "settings" => (Page::Settings, Element::Button(Btn::A)),
            "macros" => (Page::Macros, Element::Button(Btn::A)),
            "games" => (Page::GameMacros, Element::Button(Btn::A)),
            "overlay" => (Page::Overlay, Element::Button(Btn::A)),
            "scripts" => (Page::Scripts, Element::Button(Btn::A)),
            "designer" => (Page::Designer, Element::Button(Btn::A)),
            "execution" | "emulation" => (Page::Execution, Element::Button(Btn::A)),
            "kbm" => (Page::Kbm, Element::Button(Btn::A)),
            "battery" => (Page::Battery, Element::Button(Btn::A)),
            "discord" => (Page::Discord, Element::Button(Btn::A)),
            "overlay-kbm" | "overlay-kbm-small" | "overlay-kbm-gaming" => (Page::Overlay, Element::Button(Btn::A)),
            "setup" => (Page::Controller, Element::Button(Btn::A)),
            "export" => (Page::Profiles, Element::Button(Btn::A)),
            "stick" | "stick-full" => (Page::Controller, Element::Stick(Side::Left)),
            "button" | "button-full" => (Page::Controller, Element::Button(Btn::A)),
            "trigger" => (Page::Controller, Element::Trigger(Side::Right)),
            _ => (Page::Controller, Element::Button(Btn::A)),
        };
        Self { path, page, selected, frame: 0, setup: view == "setup", export: view == "export", closed: view == "controller", snapshot_extras: view.ends_with("-full") }
    }
}

fn unique_name(existing: &[String], base: &str) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "Profile" } else { base };
    if !existing.iter().any(|n| n.eq_ignore_ascii_case(base)) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !existing.iter().any(|e| e.eq_ignore_ascii_case(n))).unwrap_or_default()
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shared: Arc<Shared>, start_hidden: bool) -> Self {
        Self::build(cc, shared, start_hidden, None)
    }

    pub fn new_snapshot(cc: &eframe::CreationContext<'_>, shared: Arc<Shared>, job: SnapshotJob) -> Self {
        let mut app = Self::build(cc, shared, false, Some(job));
        if let Ok(v) = std::env::var("PADLOOM_SNAPSHOT_UPDATE") {
            if let Ok(mut st) = app.update.lock() {
                *st = UpdateState::Available(updater::UpdateInfo { version: v, exe_url: String::new(), sha_url: String::new(), page_url: "https://github.com/cbevss/padloom/releases".into() });
            }
        }
        if let Some(j) = &app.snapshot {
            app.page = j.page;
            app.selected = j.selected;
            app.editor_open = j.page == Page::Controller && !j.setup && !j.closed;
            if j.snapshot_extras {
                let set = &mut app.edit.sets[0];
                let mut b = set.buttons.get(&Btn::A).cloned().unwrap_or_default();
                b.turbo = true;
                b.turbo_start = true;
                set.buttons.insert(Btn::A, b);
                set.sticks[0].adv.enabled = true;
                set.sticks[0].mode = StickMode::Mouse;
            }
            if j.setup {
                let kind = app.shared.config().last_kind;
                app.setup = Some(setup::SetupWizard::new(kind, Vec::new()));
            }
            if j.export {
                app.export_dlg = Some(transfer::ExportDialog::new(&app.edit.name.clone()));
            }
        }
        app
    }

    fn build(cc: &eframe::CreationContext<'_>, shared: Arc<Shared>, start_hidden: bool, snapshot: Option<SnapshotJob>) -> Self {
        theme::apply(&cc.egui_ctx);
        let hwnd_val = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        let hwnd = Arc::new(AtomicIsize::new(hwnd_val));
        let (tray, tray_error) = if snapshot.is_some() {
            (None, None)
        } else {
            match tray::create(shared.clone(), hwnd.clone(), cc.egui_ctx.clone()) {
                Ok(t) => (Some(t), None),
                Err(e) => (None, Some(e)),
            }
        };
        // Rendered large and mipmapped so it stays sharp when drawn small on any display scale.
        let logo_px = 256;
        let img = egui::ColorImage::from_rgba_unmultiplied([logo_px, logo_px], &icon::render(logo_px as u32));
        let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let logo = cc.egui_ctx.load_texture("logo", img, opts);
        let cfg = shared.config();
        let edit = shared.profiles.lock().ok().and_then(|m| m.get(&cfg.active_profile).map(|p| (**p).clone())).unwrap_or_default();
        let update: SharedUpdate = Arc::new(std::sync::Mutex::new(UpdateState::Idle));
        if snapshot.is_none() && cfg.check_updates {
            updater::spawn_checker(update.clone(), cc.egui_ctx.clone());
        }
        let kind = cfg.last_kind;
        Self {
            kind,
            update,
            update_error: Default::default(),
            update_skipped: None,
            learning: None,
            editor_open: false,
            page_changed: None,
            intro_start: None,
            intro_done: false,
            mac: macros::MacroUi::default(),
            setup: None,
            game_sel: 0,
            overlay_proc: overlay::OverlayProc::default(),
            battery_dock: battery_dock::DockProc::default(),
            battery_warned: Vec::new(),
            export_dlg: None,
            edge: false,
            import_checked: None,
            shared,
            hwnd,
            tray,
            tray_error,
            drivers: Default::default(),
            driver_status: None,
            logo,
            page: Page::Controller,
            edit,
            edit_set: 0,
            kbm_set: 0,
            selected: Element::Button(Btn::A),
            selected_pad: 0,
            cap: Capture::default(),
            dirty_since: None,
            first_frame: true,
            start_hidden,
            hide_until: None,
            tray_retry: None,
            tray_tries: 0,
            new_name: String::new(),
            rename: None,
            toast: None,
            snapshot,
        }
    }

    fn snapshot_step(&mut self, ctx: &egui::Context) {
        let Some(job) = self.snapshot.as_mut() else { return };
        job.frame += 1;
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = image {
            let [w, h] = img.size;
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            let out = ico::IconImage::from_rgba_data(w as u32, h as u32, rgba);
            if let Ok(f) = std::fs::File::create(&job.path) {
                let _ = out.write_png(f);
            }
            std::process::exit(0);
        }
        if job.frame == 12 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        if job.frame > 200 {
            std::process::exit(2);
        }
        ctx.request_repaint();
    }

    fn profile_names(&self) -> Vec<String> {
        self.shared.profiles.lock().map(|m| m.keys().cloned().collect()).unwrap_or_default()
    }

    fn notify(&mut self, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), Instant::now(), error));
    }

    fn commit_profile(&mut self) {
        self.edit.normalize();
        self.shared.put_profile(self.edit.clone());
        self.dirty_since = Some(Instant::now());
    }

    fn flush_save(&mut self, force: bool) {
        if let Some(t) = self.dirty_since {
            if force || t.elapsed() > Duration::from_millis(600) {
                self.dirty_since = None;
                if let Err(e) = storage::save_profile(&self.edit) {
                    self.notify(format!("Could not save profile: {e}"), true);
                }
            }
        }
    }

    fn switch_profile(&mut self, cfg: &mut Config, name: &str) {
        self.flush_save(true);
        if let Some(p) = self.shared.profiles.lock().ok().and_then(|m| m.get(name).map(|p| (**p).clone())) {
            self.edit = p;
            cfg.active_profile = name.to_string();
            self.edit_set = 0;
            self.kbm_set = 0;
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        egui::SidePanel::left("nav").exact_width(SIDEBAR_W).resizable(false).frame(egui::Frame::none().fill(pal().sidebar).inner_margin(egui::Margin::symmetric(14.0, 18.0))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(30.0)));
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(1.0);
                    // Two-tone name like the intro: "Pad" in the text colour, "loom" in violet.
                    let mut name = egui::text::LayoutJob::default();
                    for (part, colour) in [("Pad", pal().text), ("loom", BRAND_VIOLET)] {
                        name.append(part, 0.0, egui::TextFormat { font_id: egui::FontId::new(17.0, semibold()), color: colour, ..Default::default() });
                    }
                    ui.label(name);
                    ui.label(RichText::new("Controller mapper").size(11.5).color(pal().faint));
                });
            });
            if pal().festive {
                let r = ui.cursor();
                festive_lights(ui.painter(), egui::Rect::from_min_size(egui::pos2(r.left() + 4.0, r.top() + 4.0), vec2(ui.available_width() - 8.0, 16.0)));
            }
            ui.add_space(26.0);
            // Footer: its own panel sized to its contents, laid out top-down. It takes its room first, so
            // the update card is always on screen; the pages above share what is left. Everything in it must fit the
            // sidebar's width; anything wider would stretch the whole column and clip the edge.
            egui::TopBottomPanel::bottom("nav_footer").frame(egui::Frame::none()).show_separator_line(false).resizable(false).show_inside(ui, |ui| {
                ui.set_max_width(ui.available_width());
                card().inner_margin(egui::Margin::same(12.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mapping").family(semibold()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            toggle(ui, &mut cfg.enabled);
                        });
                    });
                    ui.add_space(2.0);
                    let (dot, text) = match status.pads.first() {
                        Some(p) if status.pads.len() > 1 => (pal().teal, format!("{} (+{})", crate::pictures::PictureModel::from_kind(p.kind, p.edge).label(), status.pads.len() - 1)),
                        Some(p) => (pal().teal, crate::pictures::PictureModel::from_kind(p.kind, p.edge).label().to_string()),
                        None => (pal().faint, "No controller".to_string()),
                    };
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, dot);
                        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(pal().muted)).truncate());
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Profile").size(12.0).color(pal().faint));
                        ui.add(egui::Label::new(RichText::new(&status.effective_profile).size(12.0)).truncate());
                    });
                    if let Some(m) = &status.auto_matched {
                        ui.add(egui::Label::new(RichText::new(format!("Auto-switched to {m}")).size(11.0).color(pal().teal)).truncate());
                    }
                    if let Some(e) = &status.error {
                        ui.add(egui::Label::new(RichText::new(e).size(11.0).color(pal().danger)).wrap());
                    }
                });
            });

            // The highlight slides to the selected page; it's painted under the items afterwards.
            let highlight = ui.painter().add(egui::Shape::Noop);
            let mut target = None;
            let pages = [(Page::Controller, "Controller"), (Page::Kbm, "Keyboard & mouse"), (Page::Battery, "Battery"), (Page::Discord, "Discord"), (Page::Designer, "Designer"), (Page::Profiles, "Profiles"), (Page::Macros, "Macros"), (Page::Scripts, "Scripts"), (Page::Execution, "Execution"), (Page::GameMacros, "Game macros"), (Page::Overlay, "Overlay"), (Page::AutoSwitch, "Auto-switch"), (Page::Settings, "Settings")];
            // Rows close up when the window is short, so every page stays in reach.
            let row_h = ((ui.available_height() + ui.spacing().item_spacing.y) / pages.len() as f32 - ui.spacing().item_spacing.y).floor().clamp(22.0, 36.0);
            for (page, label) in pages {
                let sel = self.page == page;
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), egui::Sense::click());
                let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && !sel, 0.12);
                let p = ui.painter();
                if hover > 0.0 {
                    p.rect_filled(rect, Rounding::same(8.0), pal().card.gamma_multiply(hover));
                }
                if sel {
                    target = Some(rect);
                }
                let ink = if sel { pal().text } else { lerp_color(pal().muted, pal().text, hover) };
                nav_icon(p, rect.left_center() + vec2(18.0, 0.0), page, if sel { pal().accent } else { ink });
                p.text(rect.left_center() + vec2(38.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::new(13.5, if sel { semibold() } else { egui::FontFamily::Proportional }), ink);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !sel {
                    self.page = page;
                    self.page_changed = Some(Instant::now());
                }
            }
            if let Some(r) = target {
                let y = ui.ctx().animate_value_with_time(egui::Id::new("nav-highlight"), r.top(), 0.18);
                let hl = egui::Rect::from_min_size(egui::pos2(r.left(), y), r.size());
                let bar = egui::Rect::from_center_size(hl.left_center() + vec2(1.5, 0.0), vec2(3.0, 16.0));
                ui.painter().set(
                    highlight,
                    egui::Shape::Vec(vec![
                        egui::Shape::rect_filled(hl, Rounding::same(8.0), pal().card_hi),
                        egui::Shape::rect_filled(bar, Rounding::same(2.0), pal().accent),
                    ]),
                );
            }

        });
    }

    /// Plays the start-up intro once. Not when starting hidden in the tray; snapshots render one
    /// frame of it only when PADLOOM_INTRO_T (seconds) is set.
    fn intro_ui(&mut self, ctx: &egui::Context) {
        if self.intro_done {
            return;
        }
        let fixed = std::env::var("PADLOOM_INTRO_T").ok().and_then(|v| v.parse::<f32>().ok());
        if self.start_hidden || (self.snapshot.is_some() && fixed.is_none()) {
            self.intro_done = true;
            return;
        }
        let start = *self.intro_start.get_or_insert_with(Instant::now);
        let t = fixed.unwrap_or_else(|| start.elapsed().as_secs_f32());
        let logo = egui::pos2(14.0 + 4.0 + 15.0, chrome::TITLE_H + 18.0 + 16.0);
        if (fixed.is_none() && intro::skipped(ctx)) || !intro::paint(ctx, t, logo, 30.0) {
            self.intro_done = true;
        }
    }

    /// Fades a newly opened page in from the background over a short moment.
    fn page_fade(&mut self, ctx: &egui::Context) {
        let Some(t) = self.page_changed else { return };
        let k = (t.elapsed().as_secs_f32() / 0.16).min(1.0);
        if k >= 1.0 {
            self.page_changed = None;
            return;
        }
        let ease = 1.0 - (1.0 - k).powi(3);
        let screen = ctx.screen_rect();
        let area = egui::Rect::from_min_max(egui::pos2(screen.left() + SIDEBAR_W, screen.top() + chrome::TITLE_H), screen.max);
        let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new("page-fade"));
        ctx.layer_painter(layer).rect_filled(area, 0.0, pal().bg.gamma_multiply(1.0 - ease));
        ctx.request_repaint();
    }

    /// A new version takes over the window: a popup that can't be closed, with nothing behind it
    /// answering until the update is installed. The title bar stays free, to minimise or quit.
    fn update_popup(&mut self, ctx: &egui::Context) {
        let upd = self.update.lock().map(|s| s.clone()).unwrap_or_default();
        if !matches!(upd, UpdateState::Available(_) | UpdateState::Installing(_)) {
            return;
        }
        let error = self.update_error.lock().ok().and_then(|e| e.clone());
        // After a failed try there is a way on, so a PC that can't reach GitHub isn't locked out.
        if let UpdateState::Available(info) = &upd {
            if self.update_skipped.as_deref() == Some(info.version.as_str()) {
                return;
            }
        }
        let screen = ctx.screen_rect();
        let behind = egui::Rect::from_min_max(egui::pos2(screen.left(), screen.top() + chrome::TITLE_H), screen.max);
        // Everything behind: dimmed, and every click, drag, scroll and hover stops here.
        egui::Area::new(egui::Id::new("update-block")).order(egui::Order::Foreground).fixed_pos(behind.min).show(ctx, |ui| {
            ui.allocate_rect(behind, egui::Sense::click_and_drag());
            ui.painter().rect_filled(behind, 0.0, egui::Color32::from_black_alpha(190));
        });
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        let mut start = None;
        let mut skip = false;
        egui::Area::new(egui::Id::new("update-popup")).order(egui::Order::Tooltip).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, chrome::TITLE_H / 2.0)).show(ctx, |ui| {
            card().stroke(Stroke::new(1.0_f32, pal().accent)).inner_margin(egui::Margin::same(26.0)).show(ui, |ui| {
                ui.set_width(340.0);
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    match &upd {
                        UpdateState::Available(info) => {
                            ui.label(RichText::new("Update Padloom").size(20.0).family(semibold()).color(pal().text));
                            ui.label(RichText::new(format!("Version {} is ready. You have {}.", info.version, updater::current_version())).color(pal().muted));
                            ui.label(RichText::new("Padloom restarts by itself when it is done. Your profiles and settings are kept.").size(12.0).color(pal().faint));
                            if let Some(e) = &error {
                                ui.add(egui::Label::new(RichText::new(format!("The update didn't go through: {e}")).size(12.0).color(pal().danger)).wrap());
                            }
                            ui.add_space(6.0);
                            if ui.add_sized([ui.available_width(), 38.0], primary_button(if error.is_some() { "Try again" } else { "Update now" })).clicked() {
                                start = Some(info.clone());
                            }
                            if !info.page_url.is_empty() {
                                let link = ui.add(egui::Label::new(RichText::new("What's new").size(12.0).color(pal().muted)).sense(egui::Sense::click()));
                                if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    platform::open_url(&info.page_url);
                                }
                            }
                            if error.is_some() {
                                let link = ui.add(egui::Label::new(RichText::new("Carry on without updating for now").size(12.0).color(pal().faint)).sense(egui::Sense::click()));
                                if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    skip = true;
                                }
                            }
                        }
                        UpdateState::Installing(msg) => {
                            ui.label(RichText::new("Updating Padloom").size(20.0).family(semibold()).color(pal().text));
                            ui.add_space(4.0);
                            ui.spinner();
                            ui.add(egui::Label::new(RichText::new(msg).color(pal().muted)).wrap());
                        }
                        _ => {}
                    }
                });
            });
        });
        if let Some(info) = start {
            self.start_install(info);
        } else if let (true, UpdateState::Available(info)) = (skip, &upd) {
            self.update_skipped = Some(info.version.clone());
        }
    }

    fn start_install(&mut self, info: updater::UpdateInfo) {
        self.flush_save(true);
        let state = self.update.clone();
        let shared = self.shared.clone();
        let failed = self.update_error.clone();
        if let Ok(mut s) = failed.lock() {
            *s = None;
        }
        if let Ok(mut s) = state.lock() {
            *s = UpdateState::Installing(format!("Downloading {}…", info.version));
        }
        std::thread::spawn(move || {
            // Whatever was on offer may be old by now: install the newest there is.
            let info = updater::latest_of(info);
            if let Ok(mut s) = state.lock() {
                *s = UpdateState::Installing(format!("Downloading {}…", info.version));
            }
            match updater::install(&info).and_then(|exe| updater::relaunch(&exe)) {
                Ok(()) => crate::shutdown_and_exit(&shared),
                // Back to the popup, with what went wrong, to try again.
                Err(e) => {
                    if let Ok(mut s) = state.lock() {
                        *s = UpdateState::Available(info);
                    }
                    if let Ok(mut s) = failed.lock() {
                        *s = Some(e);
                    }
                }
            }
        });
    }

    fn header(&mut self, ui: &mut egui::Ui, title: &str, cfg: &mut Config) {
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let names = self.profile_names();
                let mut pick = None;
                egui::ComboBox::from_id_salt("active_profile").width(190.0).selected_text(RichText::new(&cfg.active_profile).family(semibold())).show_ui(ui, |ui| {
                    for n in &names {
                        if ui.selectable_label(*n == cfg.active_profile, n).clicked() {
                            pick = Some(n.clone());
                        }
                    }
                });
                ui.label(RichText::new("Profile").color(pal().muted));
                if let Some(n) = pick {
                    self.switch_profile(cfg, &n);
                }
            });
        });
        ui.add_space(6.0);
    }

    fn controller_page(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        let pad = status.pads.get(self.selected_pad).or(status.pads.first()).cloned();
        let snap = pad.as_ref().map(|p| p.snap);
        let live_set = pad.as_ref().map(|p| p.set);
        let mut changed = false;

        let mut open = self.editor_open;
        if open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
        let screen = ctx.screen_rect();
        let win = egui::Window::new(RichText::new(self.selected.label(self.kind)).size(18.0).family(semibold()))
            .id(egui::Id::new("button-popup"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(vec2(560.0, (screen.height() - 120.0).min(640.0)))
            .max_height(screen.height() - 60.0)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(egui::Frame::window(&ctx.style()).fill(pal().sidebar).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(18.0)));
        let shown = if !self.editor_open { None } else { win.show(ctx, |ui| {
            ui.horizontal(|ui| {
                let live = snap.as_ref().map(|s| controller::element_active(Some(&self.edit.sets[self.edit_set]), s, self.selected)).unwrap_or(0.0) >= 1.0;
                let (dot, txt) = if live { (pal().teal, "Pressed") } else { (pal().faint, "Not pressed") };
                ui.label(RichText::new("●").color(dot));
                ui.label(RichText::new(txt).size(12.0).color(pal().muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Element::Button(b) = self.selected {
                        ui.menu_button(RichText::new("Copy to…").color(pal().muted), |ui| {
                            let set = &mut self.edit.sets[self.edit_set];
                            let src = set.buttons.get(&b).cloned();
                            for other in Btn::ALL.into_iter().filter(|o| *o != b) {
                                if ui.button(self.kind.label(other)).clicked() {
                                    match &src {
                                        Some(bind) => {
                                            set.buttons.insert(other, bind.clone());
                                        }
                                        None => {
                                            set.buttons.remove(&other);
                                        }
                                    }
                                    changed = true;
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                    if ui.add(ghost_button("Clear")).on_hover_text("Remove this mapping").clicked() {
                        let set = &mut self.edit.sets[self.edit_set];
                        match self.selected {
                            Element::Button(b) => {
                                set.buttons.remove(&b);
                            }
                            Element::Trigger(s) => set.triggers[s.idx()] = TriggerCfg::default(),
                            Element::Stick(s) => set.sticks[s.idx()] = StickCfg::default(),
                        }
                        changed = true;
                    }
                });
            });
            ui.label(RichText::new(format!("Set {} · {}", self.edit_set + 1, self.edit.name)).size(12.0).color(pal().faint));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                ui.spacing_mut().slider_width = (ui.available_width() - 110.0).max(80.0);
                let set = &mut self.edit.sets[self.edit_set];
                let id = egui::Id::new(("ed", self.edit_set, format!("{:?}", self.selected)));
                if let Element::Button(b) = self.selected {
                    if b.needs_learning() {
                        let learned = cfg.extra_codes.get(b.key()).copied();
                        let learning_this = self.learning.as_ref().is_some_and(|(lb, _, _)| *lb == b);
                        egui::Frame::none().fill(pal().card).stroke(Stroke::new(1.0_f32, if learned.is_some() { pal().border } else { pal().accent })).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::same(10.0)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            match (learning_this, learned) {
                                (true, _) => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(RichText::new(format!("Press {} on your controller…", self.kind.label(b))).color(pal().teal));
                                    });
                                    if ui.add(ghost_button("Cancel")).clicked() {
                                        self.learning = None;
                                    }
                                }
                                (false, None) => {
                                    ui.label(RichText::new("Padloom needs to learn this button once for your controller.").size(12.0).color(pal().muted));
                                    if ui.add(primary_button("Learn button")).clicked() {
                                        let base = pad.as_ref().map(|p| p.extra_pressed.clone()).unwrap_or_default();
                                        self.learning = Some((b, base, Instant::now()));
                                    }
                                }
                                (false, Some(code)) => {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(format!("Learned (code {code})")).size(12.0).color(pal().faint));
                                        if ui.small_button("Re-learn").clicked() {
                                            let base = pad.as_ref().map(|p| p.extra_pressed.clone()).unwrap_or_default();
                                            self.learning = Some((b, base, Instant::now()));
                                        }
                                    });
                                }
                            }
                        });
                        ui.add_space(8.0);
                    }
                }
                match self.selected {
                    Element::Button(b) => {
                        let mut bind = set.buttons.get(&b).cloned().unwrap_or_default();
                        if editor::binding_editor(ui, &mut self.cap, &mut bind, id) {
                            if bind.is_empty() && !bind.toggle && !bind.turbo {
                                set.buttons.remove(&b);
                            } else {
                                set.buttons.insert(b, bind);
                            }
                            changed = true;
                        }
                    }
                    Element::Trigger(s) => changed |= editor::trigger_editor(ui, &mut self.cap, &mut set.triggers[s.idx()], snap.as_ref(), s, id),
                    Element::Stick(s) => {
                        changed |= editor::stick_editor(ui, &mut self.cap, &mut set.sticks[s.idx()], snap.as_ref(), s, id);
                        // Pressing the stick in (L3/R3) is a button of its own; edit it here too so turbo is easy to find.
                        let b = if s == Side::Left { Btn::LStick } else { Btn::RStick };
                        ui.add_space(10.0);
                        section_title(ui, &format!("Press the stick in ({})", self.kind.label(b)));
                        let mut bind = set.buttons.get(&b).cloned().unwrap_or_default();
                        if editor::binding_editor(ui, &mut self.cap, &mut bind, id.with("click")) {
                            if bind.is_empty() && !bind.toggle && !bind.turbo {
                                set.buttons.remove(&b);
                            } else {
                                set.buttons.insert(b, bind);
                            }
                            changed = true;
                        }
                    }
                }
                ui.add_space(20.0);
            });
        }) };
        let _ = shown;
        self.editor_open = open;

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Controller", cfg);
            let shown = self.edit.shown_sets();
            self.edit_set = self.edit_set.min(shown - 1);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for i in 0..shown {
                    let sel = self.edit_set == i;
                    let used = {
                        let s = &self.edit.sets[i];
                        !s.buttons.is_empty() || s.sticks.iter().any(|x| x.mode != StickMode::Off) || s.triggers.iter().any(|t| !t.binding.is_empty())
                    };
                    let rename_id = egui::Id::new("set-rename");
                    if ui.data(|d| d.get_temp::<usize>(rename_id)) == Some(i) {
                        // Renaming in place: Enter or clicking away saves.
                        let name = &mut self.edit.sets[i].name;
                        let r = ui.add(egui::TextEdit::singleline(name).hint_text(format!("Set {}", i + 1)).desired_width(110.0));
                        changed |= r.changed();
                        if !r.has_focus() && ui.data(|d| d.get_temp::<bool>(rename_id.with("focused")).unwrap_or(false)) {
                            ui.data_mut(|d| {
                                d.remove::<usize>(rename_id);
                                d.remove::<bool>(rename_id.with("focused"));
                            });
                        } else if !r.has_focus() {
                            r.request_focus();
                            ui.data_mut(|d| d.insert_temp(rename_id.with("focused"), true));
                        }
                        continue;
                    }
                    let label = if self.edit.sets[i].name.is_empty() { format!("{}", i + 1) } else { format!("{}  {}", i + 1, self.edit.sets[i].name) };
                    let text = RichText::new(label).family(semibold()).color(if sel { pal().text } else if used { pal().muted } else { pal().faint });
                    let btn = egui::Button::new(text)
                        .min_size(vec2(32.0, 28.0))
                        .fill(if sel { pal().accent_dim } else { Color32::TRANSPARENT })
                        .stroke(if sel { Stroke::new(1.0_f32, pal().accent) } else { Stroke::new(1.0_f32, pal().border) })
                        .rounding(Rounding::same(7.0));
                    let r = ui.add(btn);
                    if live_set == Some(i) {
                        ui.painter().circle_filled(r.rect.right_top() + vec2(-5.0, 5.0), 3.5, pal().teal);
                    }
                    let r = r.on_hover_text("Click to switch to this set. Double-click or right-click to rename it.");
                    if r.double_clicked() {
                        ui.data_mut(|d| d.insert_temp(rename_id, i));
                    } else if r.clicked() {
                        self.edit_set = i;
                        self.shared.switch_set.store(i as u8, std::sync::atomic::Ordering::Release);
                    }
                    r.context_menu(|ui| {
                        if ui.button("Rename").clicked() {
                            ui.data_mut(|d| d.insert_temp(rename_id, i));
                            ui.close_menu();
                        }
                        // Only the last can go, so the numbers of the others stay as they are.
                        if i + 1 == shown && shown > 1 && ui.button(RichText::new("Remove").color(pal().danger)).on_hover_text("Deletes this set and everything bound in it").clicked() {
                            self.edit.remove_last_set();
                            self.edit_set = self.edit_set.min(shown - 2);
                            self.shared.switch_set.store(self.edit_set as u8, std::sync::atomic::Ordering::Release);
                            changed = true;
                            ui.close_menu();
                        }
                    });
                }
                changed |= self.add_set_button(ui, false);
                self.row_gear(ui, cfg, false);
                ui.add_space(8.0);
                ui.menu_button(RichText::new("Copy set to…").color(pal().muted), |ui| {
                    for i in (0..shown).filter(|i| *i != self.edit_set) {
                        if ui.button(format!("Set {}", i + 1)).clicked() {
                            let mut copy = self.edit.sets[self.edit_set].clone();
                            copy.name = self.edit.sets[i].name.clone();
                            self.edit.sets[i] = copy;
                            changed = true;
                            ui.close_menu();
                        }
                    }
                });
                if ui.add(ghost_button("Set up buttons")).on_hover_text("Press each button once so Padloom reads every one, even ones Windows doesn't name").clicked() {
                    let pressed = status.pads.get(self.selected_pad).map(|p| p.raw_pressed.clone()).unwrap_or_default();
                    self.setup = Some(setup::SetupWizard::new(self.kind, pressed));
                }
                if status.pads.len() > 1 {
                    egui::ComboBox::from_id_salt("pad").selected_text(format!("Pad {}", self.selected_pad + 1)).show_ui(ui, |ui| {
                        for (i, p) in status.pads.iter().enumerate() {
                            ui.selectable_value(&mut self.selected_pad, i, format!("{}: {}", i + 1, p.name));
                        }
                    });
                }
            });
            ui.add_space(4.0);
            if let Some(ls) = live_set {
                if ls != self.edit_set {
                    ui.label(RichText::new(format!("Controller is currently on set {}", ls + 1)).size(12.0).color(pal().teal));
                }
            }

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let target = self.setup_card(ui, status, cfg);
                // The stage matches the pictures' own backdrop so they sit seamlessly in it.
                let stage = if pal().light { pal().card } else { Color32::from_rgb(17, 17, 20) };
                card().fill(stage).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    controller::show(ui, &self.edit.sets[self.edit_set], snap.as_ref(), target, self.kind, self.edge);
                    if let Some(e) = ui.ctx().data_mut(|d| {
                        let id = egui::Id::new("picture-picked");
                        let v = d.get_temp::<Element>(id);
                        d.remove::<Element>(id);
                        v
                    }) {
                        if !self.editor_open {
                            self.selected = e;
                            self.editor_open = true;
                        }
                    }
                    let hint = if snap.is_some() { "Click a button here or in the list to change what it does." } else { "Click a button here or in the list to change what it does. Connect a controller to see presses light up." };
                    ui.vertical_centered(|ui| ui.label(RichText::new(hint).size(12.0).color(pal().faint)));
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "All mappings in this set");
                    ui.add_space(4.0);
                    let set = &self.edit.sets[self.edit_set];
                    let mut elems: Vec<Element> = vec![Element::Stick(Side::Left), Element::Stick(Side::Right), Element::Trigger(Side::Left), Element::Trigger(Side::Right)];
                    let kind = self.kind;
                    elems.extend(Btn::ALL.iter().filter(|b| **b != Btn::Touchpad || kind.has_touchpad() || set.button(**b).is_some()).map(|b| Element::Button(*b)));
                    let col_w = (ui.available_width() - 12.0) / 2.0;
                    egui::Grid::new("overview").num_columns(2).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                        for (i, e) in elems.iter().enumerate() {
                            let summary = editor::element_summary(set, *e);
                            let sel = self.selected == *e;
                            let live = snap.as_ref().map(|s| controller::element_active(Some(set), s, *e)).unwrap_or(0.0) >= 1.0;
                            let glow = ui.ctx().animate_bool_with_time(egui::Id::new(("row-live", format!("{e:?}"))), live, 0.18);
                            let (rect, resp) = ui.allocate_exact_size(vec2(col_w, 30.0), egui::Sense::click());
                            let p = ui.painter();
                            if sel || resp.hovered() {
                                p.rect_filled(rect, Rounding::same(7.0), if sel { pal().card_hi } else { pal().chip });
                            }
                            if glow > 0.0 {
                                p.rect_filled(rect, Rounding::same(7.0), { let g = pal().glow; Color32::from_rgba_unmultiplied(g.r(), g.g(), g.b(), (glow * 70.0) as u8) });
                                p.rect_stroke(rect, Rounding::same(7.0), Stroke::new(1.0_f32, { let g = pal().glow; Color32::from_rgba_unmultiplied(g.r(), g.g(), g.b(), (glow * 220.0) as u8) }));
                            }
                            if sel {
                                p.rect_filled(egui::Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(3.0, 16.0)), Rounding::same(2.0), pal().accent);
                            }
                            p.text(rect.left_center() + vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, e.label(kind), egui::FontId::new(13.0, if live || sel { semibold() } else { egui::FontFamily::Proportional }), pal().text);
                            let mapped = summary != "—";
                            let galley = p.layout_no_wrap(summary, egui::FontId::proportional(12.5), if mapped { pal().teal } else { pal().faint });
                            let gp = egui::pos2(rect.left() + 140.0, rect.center().y - galley.size().y / 2.0);
                            p.with_clip_rect(rect.shrink(2.0)).galley(gp, galley, pal().text);
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                self.selected = *e;
                                self.editor_open = true;
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                });
            });
        });

        if changed {
            self.commit_profile();
        }
    }

    fn profiles_page(&mut self, ctx: &egui::Context, cfg: &mut Config, _status: &Status) {
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Profiles", cfg);
            let names = self.profile_names();
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "New profile");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text("Profile name").desired_width(240.0));
                    let create = |app: &mut App, cfg: &mut Config| {
                        let name = unique_name(&names, &app.new_name);
                        let mut p = Profile::default();
                        p.name = name.clone();
                        app.flush_save(true);
                        if let Err(e) = storage::save_profile(&p) {
                            app.notify(format!("Could not save: {e}"), true);
                        }
                        app.shared.put_profile(p);
                        app.switch_profile(cfg, &name);
                        app.new_name.clear();
                        app.notify(format!("Created {name}"), false);
                    };
                    if ui.add(primary_button("Create")).clicked() {
                        create(self, cfg);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(ghost_button("Open profiles folder")).clicked() {
                            let dir = storage::profiles_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            platform::open_folder(&dir);
                        }
                        if ui.add(ghost_button("Import")).on_hover_text("Import a .padloom or AntiMicroX .amgp profile").clicked() {
                            self.import_dialog(cfg);
                        }
                    });
                });
                ui.label(RichText::new("Export as .padloom to keep everything, or as .amgp to open the layout in AntiMicroX. Import takes either.").size(12.0).color(pal().faint));
            });
            ui.add_space(12.0);

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for name in &names {
                    let active = *name == cfg.active_profile;
                    let frame = card().stroke(Stroke::new(1.0_f32, if active { pal().accent } else { pal().border }));
                    frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let renaming = self.rename.as_ref().is_some_and(|(old, _)| old == name);
                            if renaming {
                                let mut commit = false;
                                if let Some((_, buf)) = self.rename.as_mut() {
                                    let r = ui.add(egui::TextEdit::singleline(buf).desired_width(240.0));
                                    r.request_focus();
                                    commit = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                }
                                if ui.add(primary_button("Save")).clicked() || commit {
                                    let (old, new) = self.rename.take().unwrap_or_default();
                                    self.rename_profile(cfg, &old, &new, &names);
                                }
                                if ui.button("Cancel").clicked() {
                                    self.rename = None;
                                }
                            } else {
                                ui.label(RichText::new(name).size(15.0).family(semibold()));
                                if active {
                                    ui.label(RichText::new("ACTIVE").size(10.0).color(pal().accent).family(semibold()));
                                }
                                let rules = cfg.rules.iter().filter(|r| &r.profile == name).count();
                                if rules > 0 {
                                    ui.label(RichText::new(format!("{rules} auto rule{}", if rules == 1 { "" } else { "s" })).size(12.0).color(pal().teal));
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if names.len() > 1 && ui.add(egui::Button::new(RichText::new("Delete").color(pal().danger)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, pal().border))).clicked() {
                                    self.delete_profile(cfg, name);
                                }
                                if ui.add(ghost_button("Export")).on_hover_text("Save this profile to a file").clicked() {
                                    self.export_dlg = Some(transfer::ExportDialog::new(name));
                                }
                                if ui.add(ghost_button("Duplicate")).clicked() {
                                    let src = if active { Some(self.edit.clone()) } else { self.shared.profiles.lock().ok().and_then(|m| m.get(name).map(|p| (**p).clone())) };
                                    if let Some(mut p) = src {
                                        p.name = unique_name(&names, &format!("{name} copy"));
                                        let _ = storage::save_profile(&p);
                                        self.notify(format!("Created {}", p.name), false);
                                        self.shared.put_profile(p);
                                    }
                                }
                                if ui.add(ghost_button("Rename")).clicked() {
                                    self.rename = Some((name.clone(), name.clone()));
                                }
                                if !active && ui.add(primary_button("Activate")).clicked() {
                                    self.switch_profile(cfg, name);
                                }
                            });
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        });
    }

    fn rename_profile(&mut self, cfg: &mut Config, old: &str, new: &str, names: &[String]) {
        let new = new.trim();
        if new.is_empty() || new == old {
            return;
        }
        if names.iter().any(|n| n.eq_ignore_ascii_case(new) && !n.eq_ignore_ascii_case(old)) {
            self.notify("A profile with that name already exists", true);
            return;
        }
        self.flush_save(true);
        let Some(mut p) = self.shared.profiles.lock().ok().and_then(|m| m.get(old).map(|p| (**p).clone())) else { return };
        p.name = new.to_string();
        if let Err(e) = storage::save_profile(&p) {
            self.notify(format!("Could not save: {e}"), true);
            return;
        }
        let _ = storage::delete_profile(old);
        self.shared.remove_profile(old);
        self.shared.put_profile(p.clone());
        for r in cfg.rules.iter_mut().filter(|r| r.profile == old) {
            r.profile = new.to_string();
        }
        if cfg.active_profile == old {
            cfg.active_profile = new.to_string();
            self.edit = p;
        }
    }

    fn delete_profile(&mut self, cfg: &mut Config, name: &str) {
        if let Err(e) = storage::delete_profile(name) {
            self.notify(format!("Could not delete: {e}"), true);
            return;
        }
        self.shared.remove_profile(name);
        if cfg.active_profile == name {
            self.dirty_since = None;
            if let Some(first) = self.profile_names().first().cloned() {
                self.switch_profile(cfg, &first);
            }
        }
        self.notify(format!("Deleted {name}"), false);
    }

    fn auto_page(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Auto-switch", cfg);
            let names = self.profile_names();
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                toggle_row(ui, "Switch profiles automatically", "Use a profile while a matching app is in the foreground, otherwise the active profile", &mut cfg.auto_switch);
            });
            ui.add_space(12.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Rules");
                let mut remove = None;
                if cfg.rules.is_empty() {
                    ui.label(RichText::new("No rules yet. Add one below or pick a recently used app.").color(pal().faint));
                }
                for (i, r) in cfg.rules.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut r.exe).hint_text("game.exe").desired_width(240.0));
                        ui.label(RichText::new("uses").color(pal().faint));
                        let missing = !names.contains(&r.profile);
                        let label = if missing { RichText::new(format!("{} (missing)", r.profile)).color(pal().danger) } else { RichText::new(&r.profile) };
                        egui::ComboBox::from_id_salt(("rule", i)).width(200.0).selected_text(label).show_ui(ui, |ui| {
                            for n in &names {
                                ui.selectable_value(&mut r.profile, n.clone(), n);
                            }
                        });
                        if ui.add(egui::Button::new(RichText::new("×").color(pal().muted)).frame(false)).on_hover_text("Remove rule").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    cfg.rules.remove(i);
                }
                if ui.add(ghost_button("+ Add rule")).clicked() {
                    cfg.rules.push(AutoRule { exe: String::new(), profile: cfg.active_profile.clone() });
                }
            });
            ui.add_space(12.0);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Recently focused apps");
                ui.label(RichText::new("Click one to create a rule for it with the active profile.").size(12.0).color(pal().faint));
                ui.horizontal_wrapped(|ui| {
                    for exe in &status.recent_exes {
                        let exists = cfg.rules.iter().any(|r| r.exe.eq_ignore_ascii_case(exe));
                        let b = egui::Button::new(RichText::new(exe).color(if exists { pal().faint } else { pal().text })).rounding(Rounding::same(14.0));
                        if ui.add_enabled(!exists, b).clicked() {
                            cfg.rules.push(AutoRule { exe: exe.clone(), profile: cfg.active_profile.clone() });
                        }
                    }
                    if status.recent_exes.is_empty() {
                        ui.label(RichText::new("Switch to another app and come back.").color(pal().faint));
                    }
                });
            });
        });
    }

    fn settings_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let mut profile_changed = false;
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Settings", cfg);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Appearance");
                    let hint = |ui: &mut egui::Ui, label: &str, text: &str| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(label);
                            ui.label(RichText::new(text).size(12.0).color(pal().muted));
                        });
                    };
                    ui.horizontal(|ui| {
                        hint(ui, "Theme", "Graphite or black, or light");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // Right-to-left row: list in reverse so it reads Default, Dark, Light.
                            let opts: Vec<(ThemeMode, &str)> = ThemeMode::ALL.iter().rev().map(|m| (*m, m.label())).collect();
                            segmented(ui, &mut cfg.theme, &opts);
                        });
                    });
                    ui.add_space(4.0);
                    hint(ui, "Accent colour", "Buttons, toggles, selection and highlights");
                    let accents: Vec<Swatch<AccentColour>> = AccentColour::ALL
                        .iter()
                        .map(|a| {
                            let [r, g, b] = a.rgb(pal().light);
                            Swatch { value: *a, colour: Color32::from_rgb(r, g, b), name: a.label(), follows: false }
                        })
                        .collect();
                    swatches(ui, &mut cfg.accent, &accents);
                    ui.add_space(4.0);
                    hint(ui, "Input light-up colour", "What pressed buttons glow in on the Controller tab");
                    let glows: Vec<Swatch<InputGlow>> = InputGlow::all()
                        .into_iter()
                        .map(|g| {
                            let colour = match g {
                                InputGlow::MatchAccent => pal().accent,
                                InputGlow::Colour(c) => {
                                    let [r, g, b] = c.rgb(false);
                                    Color32::from_rgb(r, g, b)
                                }
                                InputGlow::White => Color32::WHITE,
                            };
                            Swatch { value: g, colour, name: g.label(), follows: g == InputGlow::MatchAccent }
                        })
                        .collect();
                    swatches(ui, &mut cfg.input_glow, &glows);
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "App");
                    let before = cfg.launch_at_startup;
                    toggle_row(ui, "Launch at sign-in", "Starts with Windows, straight into the tray", &mut cfg.launch_at_startup);
                    if before != cfg.launch_at_startup {
                        if let Err(e) = platform::set_launch_at_startup(cfg.launch_at_startup) {
                            cfg.launch_at_startup = before;
                            self.notify(e, true);
                        }
                    }
                    toggle_row(ui, "Start in tray", "Opening Padloom puts it in the tray instead of showing the window", &mut cfg.start_minimized);
                    toggle_row(ui, "Minimize to tray", "The minimize button hides Padloom to the tray instead of the taskbar", &mut cfg.minimize_to_tray);
                    toggle_row(ui, "Close to tray", "The close button hides the window and mapping keeps running", &mut cfg.close_to_tray);
                    if let Some(e) = &self.tray_error {
                        ui.label(RichText::new(format!("Tray icon unavailable: {e}")).size(12.0).color(pal().danger));
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Input");
                    toggle_row(
                        ui,
                        "Only in games",
                        "Rebinds, macro hotkeys and scripts only work while a game is the window in front. Tab out and everything goes back to normal",
                        &mut cfg.only_in_game,
                    );
                    toggle_row(
                        ui,
                        "Turn off Padloom dead zone",
                        "Sticks are read raw: no Padloom dead zone or filtering, only the controller's own",
                        &mut cfg.raw_sticks,
                    );
                    toggle_row(
                        ui,
                        "Virtual controller",
                        "Games see a virtual controller. Unbound buttons pass through, and turbo on an unbound button repeats that button",
                        &mut cfg.virtual_pad,
                    );
                    if cfg.virtual_pad {
                        toggle_row(
                            ui,
                            "PlayStation controllers as PS4",
                            "DualSense and DualShock 4 show up as a virtual PS4 controller, so games show PlayStation buttons. Others show up as Xbox",
                            &mut cfg.virtual_ps4,
                        );
                        let progress = self.drivers.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if self.driver_status.is_none() || progress == crate::drivers::Progress::Done {
                            self.driver_status = Some(crate::drivers::status());
                            if progress == crate::drivers::Progress::Done {
                                *self.drivers.lock().unwrap_or_else(|e| e.into_inner()) = crate::drivers::Progress::Idle;
                                // Retry the driver now that it's installed.
                                self.shared.set_config(cfg.clone());
                            }
                        }
                        let (vigem, hidhide) = self.driver_status.unwrap_or_default();
                        let (text, colour) = match (&self.shared.status().virt, vigem) {
                            (_, false) => ("The drivers aren't installed yet.", pal().danger),
                            (crate::engine::VirtState::NoDriver, true) => ("ViGEmBus is installed but not running. Restart your PC, then try again.", pal().danger),
                            (crate::engine::VirtState::On(0), _) => ("Ready. Connect a controller.", pal().muted),
                            (crate::engine::VirtState::On(_), _) if !hidhide => ("Running. Install HidHide too so games don't see your controller twice.", pal().muted),
                            (crate::engine::VirtState::On(_), _) => match &self.shared.status().hide {
                                crate::hidhide::HideState::Hidden(n) if *n > 0 => ("Running. Your real controller is hidden from games (replug it once if a game still sees it).", pal().muted),
                                crate::hidhide::HideState::Failed(_) => ("Running, but your real controller couldn't be hidden.", pal().danger),
                                crate::hidhide::HideState::Working => ("Running. Hiding your real controller…", pal().muted),
                                _ => ("Running.", pal().muted),
                            },
                            (crate::engine::VirtState::Off, _) => ("Starting…", pal().muted),
                        };
                        ui.label(RichText::new(text).size(12.0).color(colour));
                        if let crate::hidhide::HideState::Failed(e) = &self.shared.status().hide {
                            ui.label(RichText::new(e).size(12.0).color(pal().faint));
                        }
                        ui.horizontal(|ui| {
                            match &progress {
                                crate::drivers::Progress::Working(m) => {
                                    ui.spinner();
                                    ui.label(RichText::new(m).size(12.0).color(pal().muted));
                                }
                                _ if vigem && hidhide => {
                                    ui.label(RichText::new("ViGEmBus and HidHide are installed.").size(12.0).color(pal().faint));
                                }
                                _ => {
                                    let missing = match (vigem, hidhide) {
                                        (false, false) => "Install drivers",
                                        (false, true) => "Install ViGEmBus",
                                        _ => "Install HidHide",
                                    };
                                    if ui.button(missing).on_hover_text("Downloads the official installers from GitHub and runs them. Windows asks once for admin permission.").clicked() {
                                        crate::drivers::install(self.drivers.clone(), ui.ctx().clone());
                                    }
                                    if let crate::drivers::Progress::Failed(e) = &progress {
                                        ui.label(RichText::new(e).size(12.0).color(pal().danger));
                                    }
                                }
                            }
                        });
                    }
                    {
                        let st = self.shared.status();
                        let (vigem, hidhide) = *self.driver_status.get_or_insert_with(crate::drivers::status);
                        let progress = guide::Progress {
                            vigem,
                            hidhide,
                            running: cfg.virtual_pad && matches!(st.virt, crate::engine::VirtState::On(n) if n > 0),
                            hidden: matches!(st.hide, crate::hidhide::HideState::Hidden(n) if n > 0),
                            ps4_output: cfg.virtual_ps4,
                            game: crate::platform::running_game(),
                        };
                        ui.add_space(4.0);
                        guide::virtual_guide(ui, st.pads.first().map(|p| p.kind), &progress);
                    }
                    ui.horizontal(|ui| {
                        ui.label("Polling rate");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            segmented(ui, &mut cfg.poll_hz, &[(1000, "1000 Hz"), (500, "500 Hz"), (250, "250 Hz"), (125, "125 Hz")]);
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(format!("Wheel repeat ({})", self.edit.name));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            profile_changed |= ui.add(egui::Slider::new(&mut self.edit.wheel_rate, 1.0..=60.0).suffix(" notches/s").max_decimals(0)).changed();
                        });
                    });
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "PlayStation vibration and triggers");
                    let row = |ui: &mut egui::Ui, label: &str, text: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(label);
                                ui.label(RichText::new(text).size(12.0).color(pal().muted));
                            });
                            // Right-to-left rows: options are listed in reverse so they read in order.
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| add(ui));
                        });
                    };
                    let h = &mut cfg.haptics;
                    row(ui, "Vibration intensity", "Vibration from games using the virtual controller", &mut |ui| {
                        segmented(ui, &mut h.vibration, &[(Level::Strong, "Strong"), (Level::Medium, "Medium"), (Level::Weak, "Weak"), (Level::Off, "Off")]);
                        if ui.add_enabled(h.vibration != Level::Off, ghost_button("Test")).clicked() {
                            self.shared.test_vibration.store(true, Ordering::Relaxed);
                        }
                    });
                    for (i, name) in ["L2 effect", "R2 effect"].into_iter().enumerate() {
                        let text = match h.triggers[i] {
                            TriggerFx::Off => "Left to the game",
                            TriggerFx::Resistance => "Steady push back",
                            TriggerFx::Click => "Firm, then gives way like a gun trigger",
                            TriggerFx::Buzz => "Shakes while you pull it",
                            TriggerFx::Game => "Shakes along with the game's vibration",
                        };
                        row(ui, name, text, &mut |ui| {
                            segmented(
                                ui,
                                &mut h.triggers[i],
                                &[(TriggerFx::Game, "Game"), (TriggerFx::Buzz, "Buzz"), (TriggerFx::Click, "Click"), (TriggerFx::Resistance, "Resistance"), (TriggerFx::Off, "Off")],
                            );
                        });
                    }
                    if h.triggers != [TriggerFx::Off; 2] {
                        row(ui, "Trigger intensity", "How strong the L2 and R2 effects are", &mut |ui| {
                            segmented(ui, &mut h.trigger_level, &[(Level::Strong, "Strong"), (Level::Medium, "Medium"), (Level::Weak, "Weak")]);
                        });
                    }
                    let note = if cfg.virtual_pad {
                        "Works over USB. Trigger effects need a DualSense. They come from Padloom: games can't send their own through the virtual controller."
                    } else {
                        "Works over USB. Trigger effects need a DualSense. Turn on Virtual controller above to get vibration from games here; with it off, games that support your controller handle it themselves."
                    };
                    ui.label(RichText::new(note).size(12.0).color(pal().faint));
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Macros");
                    let mut limit_passes = cfg.macro_max_passes > 0;
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label("Limit repeats");
                            ui.label(RichText::new("Most passes a repeated section makes before moving on").size(12.0).color(pal().muted));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if toggle(ui, &mut limit_passes).changed() {
                                cfg.macro_max_passes = if limit_passes { 10_000 } else { 0 };
                            }
                            if limit_passes {
                                ui.add(egui::DragValue::new(&mut cfg.macro_max_passes).range(1..=1_000_000).suffix(" passes"));
                            } else {
                                ui.label(RichText::new("No limit").color(pal().muted));
                            }
                        });
                    });
                    let mut limit_time = cfg.macro_max_secs > 0;
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label("Limit run time");
                            ui.label(RichText::new("A macro stops itself after this long").size(12.0).color(pal().muted));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if toggle(ui, &mut limit_time).changed() {
                                cfg.macro_max_secs = if limit_time { 600 } else { 0 };
                            }
                            if limit_time {
                                let mut mins = (cfg.macro_max_secs as f32 / 60.0).max(0.1);
                                if ui.add(egui::DragValue::new(&mut mins).range(0.1..=1440.0).speed(0.5).max_decimals(1).suffix(" min")).changed() {
                                    cfg.macro_max_secs = ((mins * 60.0).round() as u32).max(6);
                                }
                            } else {
                                ui.label(RichText::new("No limit").color(pal().muted));
                            }
                        });
                    });
                    if cfg.macro_max_passes == 0 || cfg.macro_max_secs == 0 {
                        ui.label(RichText::new("Without a limit, a repeating macro runs until you press its trigger again, click Stop all in Macros, or turn Mapping off. Held keys are always released when it stops.").size(12.0).color(pal().face_y));
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Hardware that isn't recognised");
                    ui.label(RichText::new("If Padloom doesn't know your keyboard, mouse or controller, send a report. It opens on Padloom's GitHub page in your browser, already filled in with what your devices say they are (maker and model numbers, never serial numbers). You only type what the device is and press Submit. You need a GitHub account.").size(12.0).color(pal().muted));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for (label, kind) in [("Report a keyboard", crate::report::Kind::Keyboard), ("Report a mouse", crate::report::Kind::Mouse), ("Report a controller", crate::report::Kind::Controller)] {
                            if ui.add(ghost_button(label)).clicked() {
                                crate::report::open(kind);
                            }
                        }
                    });
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Updates");
                    let was = cfg.check_updates;
                    toggle_row(ui, "Check for updates automatically", "Looks for a new release on GitHub at start and every 15 minutes", &mut cfg.check_updates);
                    if cfg.check_updates && !was {
                        updater::spawn_checker(self.update.clone(), ctx.clone());
                    }
                    let state = self.update.lock().map(|s| s.clone()).unwrap_or_default();
                    ui.horizontal(|ui| {
                        let busy = matches!(state, UpdateState::Checking | UpdateState::Installing(_));
                        if ui.add_enabled(!busy, egui::Button::new("Check now")).clicked() {
                            let st = self.update.clone();
                            let c = ctx.clone();
                            std::thread::spawn(move || {
                                updater::run_check(&st);
                                c.request_repaint();
                            });
                        }
                        let (text, color) = match &state {
                            UpdateState::Idle => (format!("Version {}", updater::current_version()), pal().faint),
                            UpdateState::Checking => ("Checking…".to_string(), pal().muted),
                            UpdateState::UpToDate => (format!("You're on the latest version ({})", updater::current_version()), pal().teal),
                            UpdateState::Available(i) => (format!("Version {} is available.", i.version), pal().accent),
                            UpdateState::Installing(m) => (m.clone(), pal().muted),
                            UpdateState::Failed(e) => (e.clone(), pal().danger),
                        };
                        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(color)).wrap());
                    });
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(56.0)));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(format!("{} {}", crate::APP_NAME, env!("CARGO_PKG_VERSION"))).size(16.0).family(semibold()));
                            ui.label(RichText::new("Maps game controllers to keyboard and mouse.").color(pal().muted));
                            ui.label(RichText::new(storage::root().display().to_string()).size(12.0).color(pal().faint).monospace());
                        });
                    });
                });
            });
        });
        if profile_changed {
            self.commit_profile();
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, t, err)) = self.toast.clone() else { return };
        if t.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::new("toast")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::none()
                .fill(pal().raised)
                .stroke(Stroke::new(1.0_f32, if err { pal().danger } else { pal().border }))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::symmetric(16.0, 10.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(msg).color(if err { pal().danger } else { pal().text }));
                });
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let hwnd = self.hwnd.load(Ordering::Relaxed);
        if hwnd == 0 {
            self.hwnd.store(platform::find_main_window(), Ordering::Relaxed);
        }
        if self.first_frame {
            self.first_frame = false;
            platform::style_window(self.hwnd.load(Ordering::Relaxed), [0x2C, 0x2E, 0x32]);
            if self.start_hidden {
                self.hide_until = Some(Instant::now() + Duration::from_millis(1500));
            }
        }
        // At sign-in the taskbar may not exist yet, so tray creation can fail: retry for about a minute.
        if self.tray.is_none() && self.snapshot.is_none() && self.tray_tries < 30 && self.tray_retry.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.tray_tries += 1;
            self.tray_retry = Some(Instant::now());
            match tray::create(self.shared.clone(), self.hwnd.clone(), ctx.clone()) {
                Ok(t) => {
                    self.tray = Some(t);
                    self.tray_error = None;
                    if self.start_hidden && self.tray_tries > 1 {
                        self.hide_until = Some(Instant::now() + Duration::from_millis(800));
                    }
                }
                Err(e) => self.tray_error = Some(e),
            }
        }
        if let Some(until) = self.hide_until {
            if self.tray.is_none() && self.tray_tries >= 30 {
                // No tray icon to come back from: never leave the window unreachable.
                self.hide_until = None;
            } else if Instant::now() >= until {
                self.hide_until = None;
            } else if self.tray.is_some() {
                platform::hide_window(self.hwnd.load(Ordering::Relaxed));
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        let mut cfg = self.shared.config();
        let before = cfg.clone();

        if cfg.minimize_to_tray && self.tray.is_some() && ctx.input(|i| i.viewport().minimized) == Some(true) {
            self.flush_save(true);
            self.flush_macros(true);
            platform::hide_window(self.hwnd.load(Ordering::Relaxed));
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            if cfg.close_to_tray && self.tray.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.flush_save(true);
                self.flush_macros(true);
                platform::hide_window(self.hwnd.load(Ordering::Relaxed));
            } else {
                self.flush_save(true);
                crate::shutdown_and_exit(&self.shared);
            }
        }

        if cfg.active_profile != self.edit.name {
            let name = cfg.active_profile.clone();
            self.switch_profile(&mut cfg, &name);
        }

        self.cap.poll();
        self.cap.macro_names = self.shared.macros.lock().map(|m| m.iter().map(|x| x.name.clone()).collect()).unwrap_or_default();
        self.macros_tick();
        let status = self.shared.status();
        if self.selected_pad >= status.pads.len().max(1) {
            self.selected_pad = 0;
        }
        let live_pad = status.pads.get(self.selected_pad);
        if let Some(p) = live_pad {
            if p.kind != cfg.last_kind {
                cfg.last_kind = p.kind;
            }
            if p.edge != cfg.last_edge {
                cfg.last_edge = p.edge;
            }
            // A controller with a picture of its own, by its name or, when it is the only one
            // connected, by the name the battery reading gives it.
            let own = |n: &str| crate::pictures::PictureModel::named(n).is_some();
            let name = if own(&p.name) {
                p.name.clone()
            } else if status.pads.len() == 1 {
                crate::battery::connected_names().iter().find(|(_, n)| own(n)).map(|(_, n)| n.clone()).unwrap_or_default()
            } else {
                String::new()
            };
            if name != cfg.last_pad_name {
                cfg.last_pad_name = name;
            }
        }
        crate::pictures::PictureModel::set_pad_name(&cfg.last_pad_name);
        self.kind = cfg.last_kind;
        self.edge = cfg.last_edge && self.kind == ControllerKind::PlayStation;

        if let Some((b, base, started)) = self.learning.clone() {
            let pressed = live_pad.map(|p| p.extra_pressed.clone()).unwrap_or_default();
            if let Some(code) = pressed.iter().find(|c| !base.contains(c)) {
                cfg.extra_codes.retain(|k, v| k == b.key() || v != code);
                cfg.extra_codes.insert(b.key().to_string(), *code);
                self.learning = None;
                self.notify(format!("Learned {}", self.kind.label(b)), false);
            } else if started.elapsed() > Duration::from_secs(15) {
                self.learning = None;
                self.notify("Nothing was pressed. If the button still isn't detected, Windows may not report it for this controller.", true);
            }
        }

        theme::sync(ctx, cfg.theme, cfg.accent, cfg.input_glow);
        crate::design::set_active(cfg.design_on.then_some(&cfg.design));
        cfg.learn_games(&status.games);
        crate::mice::set_design(cfg.mouse_design);
        crate::keyboards::set_look(cfg.keyboard_look);
        crate::keyboards::set_choice(&cfg.keyboard_pic);
        self.title_bar(ctx);
        self.sidebar(ctx, &mut cfg, &status);
        self.page_fade(ctx);
        match self.page {
            Page::Controller => self.controller_page(ctx, &mut cfg, &status),
            Page::Kbm => self.kbm_page(ctx, &mut cfg),
            Page::Battery => self.battery_page(ctx, &mut cfg),
            Page::Discord => self.discord_page(ctx, &mut cfg, &status),
            Page::Designer => self.designer_page(ctx, &mut cfg),
            Page::Profiles => self.profiles_page(ctx, &mut cfg, &status),
            Page::Macros => self.macros_page(ctx, &mut cfg),
            Page::Scripts => self.scripts_page(ctx, &mut cfg),
            Page::Execution => self.execution_page(ctx, &mut cfg),
            Page::GameMacros => self.game_macros_page(ctx, &mut cfg),
            Page::Overlay => self.overlay_page(ctx, &mut cfg, &status),
            Page::AutoSwitch => self.auto_page(ctx, &mut cfg, &status),
            Page::Settings => self.settings_page(ctx, &mut cfg),
        }
        self.export_dialog_ui(ctx, &cfg, &status);
        self.intro_ui(ctx);
        self.update_popup(ctx);
        self.edge_resize(ctx);
        self.poll_pending_import(&mut cfg);
        self.toast_ui(ctx);

        overlay::publish_tab(self.hwnd.load(Ordering::Relaxed), self.page == Page::Overlay);
        if !self.overlay_proc.supervise(cfg.overlay.enabled && self.snapshot.is_none()) {
            cfg.overlay.enabled = false;
        }
        self.battery_tick(&mut cfg);
        self.discord_tick(&cfg, &status);
        let switched: Vec<String> = self.shared.switch_notes.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default();
        if let Some(last) = switched.last() {
            self.notify(last.clone(), false);
        }
        if cfg != before {
            if let Err(e) = storage::save_config(&cfg) {
                self.notify(format!("Could not save settings: {e}"), true);
            }
            self.shared.set_config(cfg.clone());
        }
        if let Some(t) = self.tray.as_mut() {
            t.sync_enabled(cfg.enabled);
        }
        self.flush_save(false);
        self.flush_macros(false);

        let fast = self.cap.active() || self.mac.recorder.is_some() || self.mac.test_at.is_some() || self.learning.is_some() || !status.pads.is_empty();
        ctx.request_repaint_after(Duration::from_millis(if fast { 16 } else { 250 }));
        self.snapshot_step(ctx);
    }
}


/// Small line icons for the sidebar, drawn centred on `c`.
fn nav_icon(p: &egui::Painter, c: egui::Pos2, page: Page, col: Color32) {
    let st = Stroke::new(1.5_f32, col);
    let r = |x: f32, y: f32, w: f32, h: f32| egui::Rect::from_center_size(c + vec2(x, y), vec2(w, h));
    match page {
        Page::Controller => {
            p.rect_stroke(r(0.0, 0.0, 17.0, 10.0), Rounding::same(5.0), st);
            p.circle_filled(c + vec2(-3.8, 0.0), 1.4, col);
            p.circle_filled(c + vec2(3.8, 0.0), 1.4, col);
        }
        Page::Kbm => {
            p.rect_stroke(r(0.0, 0.0, 18.0, 11.0), Rounding::same(2.5), st);
            for x in [-4.5_f32, 0.0, 4.5] {
                p.circle_filled(c + vec2(x, -2.0), 1.0, col);
            }
            p.line_segment([c + vec2(-4.0, 2.5), c + vec2(4.0, 2.5)], st);
        }
        Page::Profiles => {
            p.rect_stroke(r(1.5, -1.5, 12.0, 11.0), Rounding::same(2.5), st);
            p.line_segment([c + vec2(-6.0, -3.0), c + vec2(-6.0, 6.0)], st);
            p.line_segment([c + vec2(-6.0, 6.0), c + vec2(3.0, 6.0)], st);
        }
        Page::Macros => {
            for (i, y) in [-4.5_f32, 0.0, 4.5].into_iter().enumerate() {
                let x0 = if i == 1 { -1.0 } else { -7.0 };
                p.line_segment([c + vec2(x0, y), c + vec2(7.0, y)], st);
            }
            p.add(egui::Shape::convex_polygon(vec![c + vec2(-7.0, -2.2), c + vec2(-7.0, 2.2), c + vec2(-3.6, 0.0)], col, Stroke::NONE));
        }
        Page::Scripts => {
            p.text(c, egui::Align2::CENTER_CENTER, "{ }", egui::FontId::monospace(11.0), col);
        }
        Page::Execution => {
            // A cube: the emulated world.
            let top = [vec2(0.0, -7.5), vec2(6.5, -4.0), vec2(0.0, -0.5), vec2(-6.5, -4.0), vec2(0.0, -7.5)];
            p.add(egui::Shape::line(top.iter().map(|v| c + *v).collect(), st));
            p.add(egui::Shape::line([vec2(-6.5, -4.0), vec2(-6.5, 3.5), vec2(0.0, 7.5), vec2(6.5, 3.5), vec2(6.5, -4.0)].iter().map(|v| c + *v).collect(), st));
            p.line_segment([c + vec2(0.0, -0.5), c + vec2(0.0, 7.5)], st);
        }
        Page::GameMacros => {
            let pts = [vec2(1.5, -8.0), vec2(-4.5, 1.0), vec2(0.5, 1.0), vec2(-1.5, 8.0), vec2(4.5, -1.0), vec2(-0.5, -1.0), vec2(1.5, -8.0)];
            p.add(egui::Shape::line(pts.iter().map(|v| c + *v).collect(), st));
        }
        Page::Overlay => {
            p.rect_stroke(r(-2.0, -2.0, 11.0, 9.0), Rounding::same(2.0), st);
            p.rect_filled(r(2.5, 2.5, 11.0, 9.0), Rounding::same(2.0), col.gamma_multiply(0.35));
            p.rect_stroke(r(2.5, 2.5, 11.0, 9.0), Rounding::same(2.0), st);
        }
        Page::Designer => {
            // A brush: handle, ferrule, tip.
            p.line_segment([c + vec2(6.5, -7.0), c + vec2(-0.5, 0.0)], Stroke::new(2.4_f32, col));
            p.add(egui::Shape::convex_polygon(vec![c + vec2(-0.5, 0.0), c + vec2(-2.5, 5.0), c + vec2(-7.0, 7.0), c + vec2(-5.0, 2.5)], col.gamma_multiply(0.35), st));
        }
        Page::AutoSwitch => {
            p.line_segment([c + vec2(-7.0, -3.0), c + vec2(6.0, -3.0)], st);
            p.line_segment([c + vec2(3.0, -6.0), c + vec2(6.5, -3.0)], st);
            p.line_segment([c + vec2(7.0, 3.0), c + vec2(-6.0, 3.0)], st);
            p.line_segment([c + vec2(-3.0, 6.0), c + vec2(-6.5, 3.0)], st);
        }
        Page::Discord => {
            // A speech bubble with two eyes.
            p.rect_stroke(r(0.0, -1.0, 16.0, 11.0), Rounding::same(4.0), st);
            p.line_segment([c + vec2(-4.0, 4.5), c + vec2(-6.0, 7.5)], st);
            p.circle_filled(c + vec2(-3.0, -1.0), 1.3, col);
            p.circle_filled(c + vec2(3.0, -1.0), 1.3, col);
        }
        Page::Battery => {
            p.rect_stroke(r(-1.0, 0.0, 15.0, 9.0), Rounding::same(2.5), st);
            p.rect_filled(r(8.0, 0.0, 2.0, 4.0), Rounding::same(1.0), col);
            p.rect_filled(r(-3.0, 0.0, 7.0, 5.0), Rounding::same(1.0), col);
        }
        Page::Settings => {
            p.circle_stroke(c, 4.6, st);
            p.circle_filled(c, 1.6, col);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.6, c + d * 7.8], Stroke::new(2.0_f32, col));
            }
        }
    }
}
