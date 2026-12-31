mod controller;
mod designer;
mod editor;
mod steps_editor;
mod guide;
mod host;
mod intro;
mod scripts_page;
mod test_page;
mod whats_new;
mod execution_page;
mod script_library;
mod kbm_page;
mod battery_page;
mod battery_dock;
pub mod burn;
mod discord_page;
mod clip_editor;
mod clip_icons;
mod clips_page;
mod tracker_board;
mod tracker_charts;
mod tracker_claim;
mod tracker_details;
mod tracker_filters;
mod tracker_home;
mod tracker_live;
mod tracker_look;
mod tracker_match;
mod tracker_met;
mod tracker_nav;
mod tracker_page;
mod tracker_peak;
mod tracker_people;
mod tracker_profile;
mod tracker_spans;
mod tracker_sums;
mod tracker_tables;
mod veil;
mod siege_settings;
mod kbm_overlay;
mod game_macros;
mod macros;
mod over;
mod overlay;
mod picture;
mod controller_options;
mod overclock;
mod chords;
mod chrome;
pub(crate) mod lettering;
mod marks;
mod theme;
mod transfer;
mod admin_page;

pub use overlay::run_overlay;

/// The keys a layout of the keyboard picture shows.
pub fn overlay_keys(size: crate::model::KbmSize) -> Vec<u16> {
    kbm_overlay::keys(size).iter().map(|k| k.vk).collect()
}
pub use battery_dock::run as run_battery_dock;
pub use host::{Host, wake};

use crate::engine::{Shared, Status};
use crate::model::*;
use crate::updater::{self, SharedUpdate, UpdateState};
use crate::{icon, platform, storage, tray};
use eframe::egui::{self, Color32, Rounding, Stroke, Vec2, vec2};
use editor::Capture;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use theme::*;

/// The parts of the Controller page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PadTab {
    /// What each button, stick and trigger does.
    Buttons,
    /// Motion aiming and the light bar, which each configuration sets for itself.
    Motion,
    /// Two buttons pressed together.
    Chords,
    /// How many times a second it is read.
    Speed,
    /// Everything else about the controller.
    Options,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Controller,
    Kbm,
    Battery,
    Test,
    Discord,
    Clips,
    Tracker,
    Designer,
    Profiles,
    Macros,
    Scripts,
    Execution,
    GameMacros,
    Overlay,
    AutoSwitch,
    Settings,
    /// Only for an account padloom.app says is an admin.
    Admin,
}

/// Width of the navigation column; the title bar matches it.
const SIDEBAR_W: f32 = 224.0;

pub struct App {
    shared: Arc<Shared>,
    hwnd: Arc<AtomicIsize>,
    tray: Option<tray::Tray>,
    /// The game's clock as last given to Discord, and when.
    game_clock: Option<(Instant, crate::screenscore::Clock)>,
    games: discord_page::Games,
    tracker: tracker_page::Ui,
    /// The application overlay: the same tracker in a window over the game.
    over: over::Ui,
    siege: siege_settings::Ui,
    admin: admin_page::Ui,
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
    /// The settings changed and aren't written down yet: the mouse was still dragging something.
    unsaved: bool,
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
    /// When the profiles were last synced with the sync folder, the folder it was, and what went wrong.
    synced: Option<(Instant, String)>,
    sync_error: Option<String>,
    learning: Option<(Btn, Vec<u32>, Instant)>,
    /// The settings popup for `selected` is open.
    editor_open: bool,
    /// When the page last changed, for the fade-in.
    page_changed: Option<Instant>,
    /// When the start-up intro began; `intro_done` once it has played or was skipped.
    intro_start: Option<Instant>,
    intro_done: bool,
    mac: macros::MacroUi,
    /// Which part of the Controller page is showing.
    pad_tab: PadTab,
    /// A backup that was picked to restore, waiting for a yes.
    restore: Option<crate::backup::Backup>,
    /// The game and kind chosen for a starter profile.
    game_pick: Option<String>,
    /// The Steam Input layouts found on this PC, while their list is open.
    steam_list: Option<Vec<crate::steamcfg::Layout>>,
    /// The game whose layout is being brought in, for the profile's name.
    steam_name: Option<String>,
    game_kind: Option<crate::games::Kind>,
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
    options: bool,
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
            "admin" => (Page::Admin, Element::Button(Btn::A)),
            "macros" => (Page::Macros, Element::Button(Btn::A)),
            "games" => (Page::GameMacros, Element::Button(Btn::A)),
            "overlay" => (Page::Overlay, Element::Button(Btn::A)),
            "scripts" => (Page::Scripts, Element::Button(Btn::A)),
            "designer" => (Page::Designer, Element::Button(Btn::A)),
            "execution" | "emulation" => (Page::Execution, Element::Button(Btn::A)),
            "kbm" => (Page::Kbm, Element::Button(Btn::A)),
            "battery" => (Page::Battery, Element::Button(Btn::A)),
            "test" => (Page::Test, Element::Button(Btn::A)),
            "discord" => (Page::Discord, Element::Button(Btn::A)),
            "clips" => (Page::Clips, Element::Button(Btn::A)),
            "tracker" => (Page::Tracker, Element::Button(Btn::A)),
            "overlay-kbm" | "overlay-kbm-small" | "overlay-kbm-gaming" => (Page::Overlay, Element::Button(Btn::A)),
            "controller-options" => (Page::Controller, Element::Button(Btn::A)),
            "export" => (Page::Profiles, Element::Button(Btn::A)),
            "stick" | "stick-full" => (Page::Controller, Element::Stick(Side::Left)),
            "button" | "button-full" => (Page::Controller, Element::Button(Btn::A)),
            "trigger" => (Page::Controller, Element::Trigger(Side::Right)),
            _ => (Page::Controller, Element::Button(Btn::A)),
        };
        Self { path, page, selected, frame: 0, options: view == "controller-options", export: view == "export", closed: view == "controller" || view == "controller-options", snapshot_extras: view.ends_with("-full") }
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
        crate::account::pose();
        if let Ok(v) = std::env::var("PADLOOM_SNAPSHOT_UPDATE") {
            if let Ok(mut st) = app.update.lock() {
                *st = UpdateState::Available(updater::UpdateInfo { version: v, exe_url: String::new(), sha_url: String::new(), page_url: "https://github.com/cbevss/padloom/releases".into() });
            }
        }
        if let Some(j) = &app.snapshot {
            app.page = j.page;
            app.selected = j.selected;
            app.editor_open = j.page == Page::Controller && !j.closed;
            if j.snapshot_extras {
                let set = &mut app.edit.sets[0];
                let mut b = set.buttons.get(&Btn::A).cloned().unwrap_or_default();
                b.turbo = true;
                b.turbo_start = true;
                set.buttons.insert(Btn::A, b);
                set.sticks[0].adv.enabled = true;
                set.sticks[0].mode = StickMode::Mouse;
            }
            if j.options {
                app.pad_tab = if std::env::var("PADLOOM_SNAPSHOT_MOTION").is_ok() { PadTab::Motion } else if std::env::var("PADLOOM_SNAPSHOT_CHORDS").is_ok() { PadTab::Chords } else if std::env::var("PADLOOM_SNAPSHOT_SPEED").is_ok() { PadTab::Speed } else { PadTab::Options };
                if app.pad_tab == PadTab::Motion {
                    // The picture shows the settings, not the edge of an empty card.
                    app.edit.sets[0].gyro.enabled = true;
                    app.edit.sets[0].light = Some([0x1F, 0xC8, 0xE0]);
                    app.edit.sets[0].light_fx.mode = crate::model::LightMode::Shift;
                    app.edit.sets[0].trigger_fx = Some([TriggerFx::Off, TriggerFx::Click]);
                }
            }
            if std::env::var("PADLOOM_SNAPSHOT_ONE_HAND").is_ok() {
                app.edit.easy = crate::model::Easy { hand: Some(Side::Left), steer: true, latch: vec![PadTarget::LeftTrigger, PadTarget::Button(Btn::B)], sticky: false };
            }
            if std::env::var("PADLOOM_SNAPSHOT_STEAM").is_ok() {
                // Made-up ones, not what this PC has.
                let l = |game: &str, controller: &'static str| crate::steamcfg::Layout { game: game.into(), controller, path: Default::default() };
                app.steam_list = Some(vec![l("Forza Horizon 5", "PS5"), l("Rocket League", "PS5"), l("Rust", "Xbox One")]);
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
        if snapshot.is_none() {
            crate::account::start(&cc.egui_ctx);
        }
        let kind = cfg.last_kind;
        Self {
            kind,
            update,
            update_error: Default::default(),
            update_skipped: None,
            synced: None,
            sync_error: None,
            learning: None,
            editor_open: false,
            page_changed: None,
            intro_start: None,
            intro_done: false,
            mac: macros::MacroUi::default(),
            pad_tab: PadTab::Buttons,
            restore: None,
            game_pick: None,
            steam_list: None,
            steam_name: None,
            game_kind: None,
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
            game_clock: None,
            games: Default::default(),
            tracker: Default::default(),
            over: Default::default(),
            siege: Default::default(),
            admin: Default::default(),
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
            unsaved: false,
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

    /// Dev aid: whether this is only a picture of itself.
    fn posing(&self) -> bool {
        self.snapshot.is_some()
    }

    fn snapshot_step(&mut self, ctx: &egui::Context) {
        let Some(job) = self.snapshot.as_mut() else { return };
        job.frame += 1;
        if let Some(wait) = std::env::var("PADLOOM_SNAPSHOT_FOR").ok().and_then(|v| v.parse().ok()) {
            static SINCE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
            if job.frame == 1 {
                crate::siege::show::set_app(true);
            }
            if SINCE.get_or_init(Instant::now).elapsed() < Duration::from_secs(wait) {
                job.frame = job.frame.min(2);
            }
        }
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

    /// The games found on this PC, looked for once, off the window's thread. None while looking.
    fn games_found(&self) -> Option<Vec<crate::games::Game>> {
        use crate::games::{Game, Kind};
        static FOUND: std::sync::OnceLock<Arc<std::sync::Mutex<Option<Vec<Game>>>>> = std::sync::OnceLock::new();
        if self.snapshot.is_some() {
            // Pictures of the app show made-up games, not what this PC has.
            return Some(vec![Game { name: "Apex Legends".into(), exe: Some("r5apex.exe".into()), kind: Kind::Shooter }, Game { name: "Forza Horizon 5".into(), exe: None, kind: Kind::Driving }]);
        }
        let found = FOUND.get_or_init(|| {
            let slot = Arc::new(std::sync::Mutex::new(None));
            let to = slot.clone();
            let _ = std::thread::Builder::new().name("padloom-games".into()).spawn(move || {
                let games = crate::games::installed();
                *to.lock().unwrap_or_else(|e| e.into_inner()) = Some(games);
            });
            slot
        });
        found.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The Profiles page's card that makes a starter profile for a game on this PC.
    fn starter_card(&mut self, ui: &mut egui::Ui, cfg: &mut Config, names: &[String]) {
        use crate::games::Kind;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Start from a game");
            let Some(games) = self.games_found() else {
                ui.label(rt("Looking for your games…").color(pal().faint));
                ui.ctx().request_repaint_after(Duration::from_millis(200));
                return;
            };
            if self.game_pick.as_ref().is_some_and(|p| !games.iter().any(|g| &g.name == p)) {
                self.game_pick = None;
            }
            let picked = games.iter().find(|g| Some(&g.name) == self.game_pick.as_ref()).cloned();
            if games.is_empty() {
                ui.add(egui::Label::new(rt("No games from Steam or the Epic Games launcher were found on this PC. You can still make a starter profile for a kind of game.").size(12.0).color(pal().faint)).wrap());
            } else {
                let found = tf!("{} found on this PC, through Steam and the Epic Games launcher", games.len());
                setting_row(ui, "Game", &found, |ui| {
                    egui::ComboBox::from_id_salt("starter-game").width(230.0).selected_text(tx(self.game_pick.clone().unwrap_or_else(|| "Pick a game".into()))).show_ui(ui, |ui| {
                        for g in &games {
                            if ui.selectable_label(Some(&g.name) == self.game_pick.as_ref(), tx(&g.name)).clicked() {
                                self.game_pick = Some(g.name.clone());
                                self.game_kind = Some(g.kind);
                            }
                        }
                    });
                });
            }
            let mut kind = self.game_kind.unwrap_or(Kind::Shooter);
            setting_row(ui, "Plays like", kind.about(), |ui| {
                segmented(ui, &mut kind, &[(Kind::Driving, Kind::Driving.label()), (Kind::Action, Kind::Action.label()), (Kind::Shooter, Kind::Shooter.label())]);
            });
            self.game_kind = Some(kind);
            let exe = picked.as_ref().and_then(|g| g.exe.clone());
            let note = match (&picked, &exe) {
                (Some(g), Some(_)) => tf!("A starting point that follows the usual keys for this kind of game: change any button your game has on another key. Padloom will switch to it by itself while {} is in front.", g.name),
                _ => "A starting point that follows the usual keys for this kind of game: change any button your game has on another key.".to_string(),
            };
            ui.add(egui::Label::new(rt(note).size(12.0).color(pal().faint)).wrap());
            ui.add_space(2.0);
            if ui.add_enabled(picked.is_some() || games.is_empty(), primary_button("Create starter profile")).clicked() {
                let base = picked.as_ref().map_or_else(|| format!("{} starter", kind.label()), |g| g.name.clone());
                let name = unique_name(names, &base);
                let p = crate::games::starter(kind, &name);
                self.flush_save(true);
                if let Err(e) = storage::save_profile(&p) {
                    self.notify(tf!("Could not save: {e}"), true);
                }
                self.shared.put_profile(p);
                self.switch_profile(cfg, &name);
                let ruled = exe.filter(|e| !cfg.rules.iter().any(|r| r.exe.eq_ignore_ascii_case(e))).map(|exe| cfg.rules.push(AutoRule { exe, profile: name.clone() })).is_some();
                self.notify(if ruled { tf!("Created {name}, with a rule that switches to it in the game") } else { tf!("Created {name}") }, false);
            }
        });
    }

    /// The controller layouts Steam uses on this PC, under the buttons that make a profile.
    fn steam_layouts(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        let Some(list) = self.steam_list.clone() else { return };
        ui.add_space(6.0);
        egui::Frame::none().fill(pal().inset).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(14.0, 10.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(rt("Your Steam controller layouts").size(14.0).family(semibold()));
            if list.is_empty() {
                ui.add(egui::Label::new(rt("None with keys or mouse buttons were found. Steam keeps a layout here once you change a game's controller settings or pick one from the community. A layout saved as a .vdf file comes in with Import.").size(12.0).color(pal().faint)).wrap());
                return;
            }
            ui.add(egui::Label::new(rt("Each becomes a new profile. Turn Steam Input off for the game afterwards, or both will press the keys. Layouts that only pass the controller's own buttons on aren't listed.").size(12.0).color(pal().faint)).wrap());
            let mut take = None;
            egui::ScrollArea::vertical().id_salt("steam-layouts").max_height(260.0).min_scrolled_height(260.0).show(ui, |ui| {
                for l in &list {
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.0);
                        ui.label(egui::RichText::new(&l.game).color(pal().text));
                        ui.label(egui::RichText::new(l.controller).size(12.0).color(pal().muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(ghost_button("Import")).clicked() {
                                take = Some(l.clone());
                            }
                        });
                    });
                }
            });
            if let Some(l) = take {
                self.steam_name = Some(l.game);
                self.import_path(cfg, &l.path);
                self.steam_name = None;
                self.steam_list = None;
            }
        });
    }

    /// The Profiles page's card of profiles other people have shared.
    fn gallery_card(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        use crate::gallery::{self, State};
        let state = if self.snapshot.is_some() { State::NotAsked } else { gallery::state() };
        let mut add: Option<gallery::Entry> = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Shared profiles");
            let ask = |ui: &mut egui::Ui, label: &str| {
                if ui.add(ghost_button(label)).clicked() {
                    let ctx = ui.ctx().clone();
                    gallery::fetch(move || ctx.request_repaint());
                }
            };
            match &state {
                State::NotAsked => setting_row(ui, "Profiles other people have made", "The list is kept on Padloom's GitHub page and is fetched when you ask. Nothing about you or this PC is sent", |ui| ask(ui, "Show them")),
                State::Fetching => {
                    ui.label(rt("Fetching the list…").color(pal().faint));
                }
                State::Failed(why) => setting_row(ui, "The list isn't here", why, |ui| ask(ui, "Try again")),
                State::Got(list) if list.is_empty() => setting_row(ui, "Nothing has been shared yet", "Be the first: Export a profile and choose Offer to the gallery", |ui| ask(ui, "Look again")),
                State::Got(list) => {
                    setting_row(ui, &format!("{} shared", list.len()), "To add yours, Export a profile and choose Offer to the gallery", |ui| ask(ui, "Look again"));
                    for e in list {
                        ui.add_space(4.0);
                        let by = match (e.game.is_empty(), e.author.is_empty()) {
                            (false, false) => tf!("{} · for {}, by {}", e.name, e.game, e.author),
                            (false, true) => tf!("{} · for {}", e.name, e.game),
                            (true, false) => tf!("{} · by {}", e.name, e.author),
                            (true, true) => e.name.clone(),
                        };
                        setting_row(ui, &by, &e.about, |ui| {
                            if ui.add(primary_button("Add")).on_hover_text(tx("Adds it to your profiles and switches to it")).clicked() {
                                add = Some(e.clone());
                            }
                        });
                    }
                }
            }
        });
        if let Some(text) = add.and_then(|e| crate::bundle::from_code(&e.code)) {
            self.import_padloom_text(cfg, &text);
        }
    }

    /// Writes everything that is only in memory to its file, so a backup holds what is on screen.
    fn save_everything(&mut self, cfg: &Config) {
        self.dirty_since.get_or_insert_with(Instant::now);
        self.flush_save(true);
        let _ = storage::save_config(cfg);
        if let Ok(m) = self.shared.macros.lock() {
            let _ = storage::save_macros(&m);
        }
    }

    /// Keeps the profiles level with the sync folder: at once when the folder changes, then every
    /// 20 seconds. A profile changed on another PC replaces this one, the one being edited included.
    fn sync_tick(&mut self, cfg: &mut Config) {
        if self.snapshot.is_some() {
            return;
        }
        let due = match &self.synced {
            Some((at, folder)) => *folder != cfg.sync_folder || at.elapsed() > Duration::from_secs(20),
            None => true,
        };
        if !due {
            return;
        }
        storage::set_sync(&cfg.sync_folder);
        self.synced = Some((Instant::now(), cfg.sync_folder.clone()));
        if cfg.sync_folder.is_empty() {
            self.sync_error = None;
            return;
        }
        // What is being edited goes to its file first, so it is compared as it is now.
        self.flush_save(true);
        match storage::sync_profiles() {
            Ok(got) => {
                self.sync_error = None;
                let n = got.arrived.len();
                for p in got.arrived {
                    if p.name == cfg.active_profile {
                        self.edit = p.clone();
                    }
                    self.shared.put_profile(p);
                }
                for name in &got.gone {
                    // The profile in use stays until another is chosen.
                    if *name != cfg.active_profile {
                        self.shared.remove_profile(name);
                    }
                }
                if n > 0 || !got.gone.is_empty() {
                    self.notify(tf!("Synced: {n} profiles updated from the folder"), false);
                }
            }
            Err(e) => self.sync_error = Some(e),
        }
    }

    /// Writes the settings down if they changed. What changes them counts at once, but while the
    /// mouse is dragging a slider or a colour the disk is left alone until it lets go.
    fn save_settings(&mut self) {
        if !std::mem::take(&mut self.unsaved) || self.snapshot.is_some() {
            return;
        }
        if let Err(e) = storage::save_config(&self.shared.config()) {
            self.notify(tf!("Could not save settings: {e}"), true);
        }
    }

    fn flush_save(&mut self, force: bool) {
        if force {
            self.siege.leave(false);
            self.save_settings();
        }
        if let Some(t) = self.dirty_since {
            if force || t.elapsed() > Duration::from_millis(600) {
                self.dirty_since = None;
                if let Err(e) = storage::save_profile(&self.edit) {
                    self.notify(tf!("Could not save profile: {e}"), true);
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
        egui::SidePanel::left("nav").exact_width(SIDEBAR_W).resizable(false).frame(egui::Frame::none().fill(pal().sidebar).inner_margin(egui::Margin { left: 14.0, right: 14.0, top: 14.0, bottom: 16.0 })).show(ctx, |ui| {
            // The app's name and version are on the top bar; the side bar is all pages.
            if pal().festive {
                let r = ui.cursor();
                festive_lights(ui.painter(), egui::Rect::from_min_size(egui::pos2(r.left() + 4.0, r.top() - 8.0), vec2(ui.available_width() - 8.0, 16.0)));
                ui.add_space(10.0);
            }
            // Footer: its own panel sized to its contents, laid out top-down. It takes its room first, so
            // the update card is always on screen; the pages above share what is left. Everything in it must fit the
            // sidebar's width; anything wider would stretch the whole column and clip the edge.
            egui::TopBottomPanel::bottom("nav_footer").frame(egui::Frame::none()).show_separator_line(false).resizable(false).show_inside(ui, |ui| {
                ui.set_max_width(ui.available_width());
                ui.add_space(8.0);
                card().inner_margin(egui::Margin::same(0.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let (dot, text) = match status.pads.first() {
                        Some(p) if status.pads.len() > 1 => (pal().teal, format!("{} (+{})", crate::pictures::PictureModel::from_kind(p.kind, p.edge).label(), status.pads.len() - 1)),
                        Some(p) => (pal().teal, crate::pictures::PictureModel::from_kind(p.kind, p.edge).label().to_string()),
                        None => (pal().faint, "No controller".to_string()),
                    };
                    // The controller, with a light that is lit while one is connected.
                    egui::Frame::none().inner_margin(egui::Margin { left: 12.0, right: 12.0, top: 11.0, bottom: 9.0 }).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 6.0, dot.gamma_multiply(0.22));
                            ui.painter().circle_filled(r.center(), 3.5, dot);
                            ui.add(egui::Label::new(rt(text).size(12.5).family(semibold()).color(pal().text)).truncate());
                        });
                        if let Some(m) = &status.auto_matched {
                            ui.add_space(3.0);
                            ui.add(egui::Label::new(rt(tf!("Auto-switched to {m}")).size(11.0).color(pal().teal)).truncate());
                        }
                        if let Some(e) = &status.error {
                            ui.add_space(3.0);
                            ui.add(egui::Label::new(rt(e).size(11.0).color(pal().danger)).wrap());
                        }
                    });
                    let line = ui.cursor();
                    ui.painter().hline(line.left()..=line.left() + ui.available_width(), line.top(), Stroke::new(1.0_f32, pal().border));
                    // The one switch for everything Padloom maps.
                    egui::Frame::none().inner_margin(egui::Margin { left: 12.0, right: 12.0, top: 8.0, bottom: 9.0 }).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // The switch beside it says whether it is on.
                            ui.label(rt("Mapping").size(12.5).family(semibold()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                toggle(ui, &mut cfg.enabled);
                            });
                        });
                    });
                });
            });

            // The pages, in sections that slide open and shut. A section's name is a button like the
            // pages are; which ones are shut is remembered.
            // The Siege tracker is there once Siege is: installed, running, or a player already given.
            let siege = self.page == Page::Tracker || !cfg.tracker.username.is_empty() || tracker_page::siege_installed() || status.games.iter().any(|(_, name)| name.to_lowercase().contains("rainbow six"));
            let mut sections: Vec<(&str, &[(Page, &str)])> = vec![
                ("Devices", &[(Page::Controller, "Controller"), (Page::Kbm, "Keyboard & mouse"), (Page::Battery, "Battery"), (Page::Test, "Test")]),
                ("Automation", &[(Page::Profiles, "Profiles"), (Page::AutoSwitch, "Auto-switch"), (Page::Macros, "Macros"), (Page::GameMacros, "Game macros"), (Page::Scripts, "Scripts"), (Page::Execution, "Execution")]),
                ("Appearance", &[(Page::Designer, "Designer"), (Page::Overlay, "Overlay")]),
                ("Sharing", &[(Page::Discord, "Discord"), (Page::Clips, "Clips")]),
                ("Padloom", if crate::account::is_admin() { &[(Page::Settings, "Settings"), (Page::Admin, "Admin")] } else { &[(Page::Settings, "Settings")] }),
            ];
            if siege {
                sections.insert(4, ("Rainbow Six Siege", &[(Page::Tracker, "Tracker")]));
            }
            let mut target = None;
            let mut highlight = None;
            let nav = egui::ScrollArea::vertical().id_salt("nav-pages").auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            // The highlight slides to the selected page; it's painted under the items afterwards.
            highlight = Some(ui.painter().add(egui::Shape::Noop));
            // Rows keep their room whatever the window's height: a list too long for it scrolls,
            // and sections shut to make it shorter.
            const ROW_H: f32 = 36.0;
            const GAP: f32 = 4.0;
            for (n, (name, pages)) in sections.into_iter().enumerate() {
                if n > 0 {
                    ui.add_space(6.0);
                }
                let shut = cfg.nav_shut.iter().any(|s| s == name);
                let holds = pages.iter().any(|(p, _)| *p == self.page);
                let (head, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
                let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                let open = ui.ctx().animate_bool_with_time(egui::Id::new(("nav-open", name)), !shut, 0.2);
                let open = open * open * (3.0 - 2.0 * open);
                {
                    let p = ui.painter();
                    if hover > 0.0 {
                        p.rect_filled(head, Rounding::same(8.0), pal().card.gamma_multiply(hover));
                    }
                    // A shut section that holds the page in view says so with the accent.
                    // The section holding the page in view is named in the text colour; the rest are quiet.
                    let ink = if holds { pal().text } else { lerp_color(pal().faint, pal().text, hover) };
                    let mut title = egui::text::LayoutJob::default();
                    title.append(tr(name), 0.0, egui::TextFormat { font_id: egui::FontId::new(12.0, semibold()), color: ink, ..Default::default() });
                    let title = p.layout_job(title);
                    p.galley(egui::pos2(head.left() + 6.0, head.center().y - title.size().y / 2.0), title, ink);
                    // The logo in grey, which turns once round as the section opens, and back as it shuts.
                    // It is the logo's two linked rings, drawn here so they stay sharp this small.
                    let c = head.right_center() - vec2(14.0, 0.0);
                    let arm = egui::emath::Rot2::from_angle(open * std::f32::consts::TAU) * vec2(2.9, 0.0);
                    let grey = Stroke::new(1.6_f32, lerp_color(pal().faint, pal().muted, (open + hover).min(1.0)));
                    p.circle_stroke(c - arm, 4.3, grey);
                    p.circle_stroke(c + arm, 4.3, grey);
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    if shut {
                        cfg.nav_shut.retain(|s| s != name);
                    } else {
                        cfg.nav_shut.push(name.to_string());
                    }
                }
                if open <= 0.0 {
                    continue;
                }
                // The pages slide down from under the section's name, and back up under it.
                let full = pages.len() as f32 * (ROW_H + GAP);
                let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), full * open - GAP.min(full * open)), egui::Sense::hover());
                let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(space.min - vec2(0.0, full * (1.0 - open)), vec2(space.width(), full))));
                rows.set_clip_rect(space.intersect(ui.clip_rect()));
                rows.spacing_mut().item_spacing.y = GAP;
                // A guide line runs down the left of a section's pages, which hang off it.
                ui.painter().with_clip_rect(space).vline(space.left() + 8.0, space.top() + 4.0..=space.bottom() - 4.0, Stroke::new(1.0_f32, pal().border.gamma_multiply(open)));
                let ui = &mut rows;
            for &(page, label) in pages {
                let row_h = ROW_H;
                let sel = self.page == page;
                let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), if open >= 1.0 { egui::Sense::click() } else { egui::Sense::hover() });
                let rect = egui::Rect::from_min_max(row.min + vec2(18.0, 0.0), row.max);
                let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && !sel, 0.12);
                let p = ui.painter();
                if hover > 0.0 {
                    p.rect_filled(rect, Rounding::same(10.0), pal().card.gamma_multiply(hover));
                }
                if sel {
                    // While its section slides, the highlight slides with the page's name.
                    target = Some((page, rect, space, open));
                }
                if sel && open >= 1.0 {
                    // The page just opened is brought into view if the list has scrolled past it.
                    if self.page_changed.is_some() {
                        ui.scroll_to_rect(row, None);
                    }
                }
                let ink = if sel { pal().text } else { lerp_color(pal().muted, pal().text, hover) }.gamma_multiply(open);
                nav_icon(p, rect.left_center() + vec2(18.0, 0.0), page, if sel { pal().accent.gamma_multiply(open) } else { ink });
                p.text(rect.left_center() + vec2(36.0, 0.0), egui::Align2::LEFT_CENTER, tr(label), egui::FontId::new(15.5, theme::display()), ink);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !sel {
                    self.page = page;
                    self.page_changed = Some(Instant::now());
                }
            }
            }
            });
            if let (Some((shown, r, space, open)), Some(highlight)) = (target, highlight) {
                // The highlight glides only when another page is picked: how far it still has to
                // go eases to nothing. When the list itself moves, as a section above opens or
                // shuts, it stays exactly on its page's name.
                let id = egui::Id::new("nav-highlight");
                let now = ui.input(|i| i.time);
                let (of, last, mut from, mut since): (Option<Page>, f32, f32, f64) = ui.data(|d| d.get_temp(id)).unwrap_or((None, r.top(), 0.0, 0.0));
                // `shown` is the page this rectangle belongs to. On the frame of a click on a page
                // further down, that is still the page left behind, so going by the page now in
                // view would start the glide from where it already is.
                if of != Some(shown) {
                    (from, since) = (if of.is_some() { last - r.top() } else { 0.0 }, now);
                }
                let t = (((now - since) / 0.18) as f32).clamp(0.0, 1.0);
                let y = r.top() + from * (1.0 - t * t * (3.0 - 2.0 * t));
                if t < 1.0 {
                    ui.ctx().request_repaint();
                }
                ui.data_mut(|d| d.insert_temp(id, (Some(shown), y, from, since)));
                let whole = egui::Rect::from_min_size(egui::pos2(r.left(), y), r.size());
                // Inside a section that is sliding, only the part of it that shows.
                let hl = if open < 1.0 { whole.intersect(egui::Rect::from_x_y_ranges(whole.x_range(), space.y_range())) } else { whole };
                let bar = egui::Rect::from_center_size(whole.left_center() + vec2(1.5, 0.0), vec2(3.0, 16.0)).intersect(hl);
                // Only where it is inside the list: scrolled out of it, it must not show over the footer.
                let shapes = if nav.inner_rect.contains_rect(hl) && hl.is_positive() { vec![
                        // Raised off the side bar: a shadow under it, a lit edge round it.
                        egui::Shape::rect_filled(hl.translate(vec2(0.0, 2.0)).expand(1.0), Rounding::same(11.0), Color32::from_black_alpha((if pal().light { 18.0 } else { 70.0 } * open) as u8)),
                        egui::Shape::rect_filled(hl, Rounding::same(10.0), pal().card_hi.gamma_multiply(open)),
                        egui::Shape::rect_stroke(hl, Rounding::same(10.0), Stroke::new(1.0_f32, pal().border.gamma_multiply(open))),
                        egui::Shape::rect_filled(bar.translate(vec2(-1.5, 0.0)), Rounding::same(2.0), pal().accent.gamma_multiply(open)),
                    ] } else { Vec::new() };
                ui.painter().set(highlight, egui::Shape::Vec(shapes));
            }
            theme::edge_fades(ui, &nav, pal().sidebar);

        });
    }

    /// The guided start, over the app, until it is finished or skipped: a welcome with the
    /// language, connecting a controller, a starter profile for a game, and where things are.
    fn welcome_ui(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        // A test picture shows the step it is asked for and no other.
        let posed = std::env::var("PADLOOM_SNAPSHOT_WELCOME").ok().and_then(|v| v.parse::<usize>().ok()).filter(|_| self.snapshot.is_some());
        if (cfg.welcomed || self.snapshot.is_some()) && posed.is_none() {
            return;
        }
        const STEPS: usize = 4;
        let id = egui::Id::new("welcome-step");
        let mut step = posed.unwrap_or_else(|| ctx.data(|d| d.get_temp::<usize>(id)).unwrap_or(0)).min(STEPS - 1);
        let screen = ctx.screen_rect();
        // The app behind is dimmed and can't be clicked through.
        egui::Area::new(egui::Id::new("welcome-shade")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_rect(screen, egui::Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(if pal().light { 110 } else { 170 }));
        });
        let names = self.profile_names();
        let mut done = false;
        let frame = egui::Frame::none().fill(pal().bg).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(26.0));
        egui::Window::new("welcome").title_bar(false).resizable(false).collapsible(false).frame(frame).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).fixed_size(vec2(560.0, 0.0)).show(ctx, |ui| {
            ui.set_width(560.0);
            // Where you are: a bar per step, filled up to this one.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for i in 0..STEPS {
                    let (r, _) = ui.allocate_exact_size(vec2(34.0, 4.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 2.0, if i <= step { pal().accent } else { pal().card_hi });
                }
            });
            ui.add_space(14.0);
            let (title, about) = match step {
                0 => ("Welcome to Padloom", "Padloom turns your controller into a keyboard and mouse, so you can play games and use apps that were never made for one. A few steps and you are playing."),
                1 => ("Connect your controller", "Plug it in with a cable or pair it over Bluetooth. Xbox, PlayStation and Switch controllers are found by themselves, and most others too."),
                2 => ("Start from a game", "Pick a game you have and Padloom makes a profile with the usual keys for that kind of game. You can change every button afterwards."),
                _ => ("You are set", "That is all it takes. Here is where to find things when you want more."),
            };
            ui.label(rt(title).size(24.0).family(theme::display()).color(pal().text));
            ui.add_space(4.0);
            ui.add(egui::Label::new(rt(about).size(13.5).color(pal().muted)).wrap());
            ui.add_space(14.0);
            match step {
                0 => {
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        setting_row(ui, "Language", "The language Padloom is shown in", |ui| {
                            egui::ComboBox::from_id_salt("welcome-language").width(180.0).selected_text(tr(cfg.language.name())).show_ui(ui, |ui| {
                                for lang in crate::lang::Lang::ALL {
                                    ui.selectable_value(&mut cfg.language, lang, tr(lang.name()));
                                }
                            });
                        });
                    });
                }
                1 => {
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let found = status.pads.first();
                            let (dot, _) = ui.allocate_exact_size(vec2(14.0, 20.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 5.0, if found.is_some() { pal().teal } else { pal().faint });
                            match found {
                                Some(p) => ui.label(rt(tf!("Found: {}", p.name)).color(pal().text)),
                                None => ui.label(rt("Waiting for a controller… You can also carry on and connect one later.").color(pal().muted)),
                            };
                        });
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(300));
                }
                2 => self.starter_card(ui, cfg, &names),
                _ => {
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (place, what) in [
                            ("Controller", "Click any button in the picture to change what it does"),
                            ("Profiles", "A set of bindings per game; make more or bring in a shared one"),
                            ("Auto-switch", "The right profile comes on by itself when its game is in front"),
                            ("Settings", "Language, theme, and this guided start again"),
                        ] {
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(vec2(110.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.set_min_width(110.0);
                                    ui.label(rt(place).family(semibold()).color(pal().text));
                                });
                                ui.add(egui::Label::new(rt(what).color(pal().muted)).wrap());
                            });
                        }
                    });
                }
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if step + 1 < STEPS && ui.add(egui::Button::new(rt("Skip the guided start").size(12.0).color(pal().faint)).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    done = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if step + 1 < STEPS {
                        if ui.add(primary_button("Next")).clicked() {
                            step += 1;
                        }
                    } else if ui.add(primary_button("Start using Padloom")).clicked() {
                        done = true;
                        self.page = Page::Controller;
                    }
                    if step > 0 && ui.add(ghost_button("Back")).clicked() {
                        step -= 1;
                    }
                });
            });
        });
        ctx.data_mut(|d| d.insert_temp(id, step));
        if done {
            cfg.welcomed = true;
        }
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
        if (fixed.is_none() && intro::skipped(ctx)) || !intro::paint(ctx, t, chrome::LOGO, chrome::LOGO_SIZE) {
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
                            ui.label(rt("Update Padloom").size(22.0).family(theme::display()).color(pal().text));
                            ui.label(rt(tf!("Version {} is ready. You have {}.", info.version, updater::current_version())).color(pal().muted));
                            ui.label(rt("Padloom restarts by itself when it is done. Your profiles and settings are kept.").size(12.0).color(pal().faint));
                            if let Some(e) = &error {
                                ui.add(egui::Label::new(rt(tf!("The update didn't go through: {e}")).size(12.0).color(pal().danger)).wrap());
                            }
                            ui.add_space(6.0);
                            if ui.add_sized([ui.available_width(), 38.0], primary_button(if error.is_some() { "Try again" } else { "Update now" })).clicked() {
                                start = Some(info.clone());
                            }
                            if !info.page_url.is_empty() {
                                let link = ui.add(egui::Label::new(rt("What's new").size(12.0).color(pal().muted)).sense(egui::Sense::click()));
                                if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    platform::open_url(&info.page_url);
                                }
                            }
                            if error.is_some() {
                                let link = ui.add(egui::Label::new(rt("Carry on without updating for now").size(12.0).color(pal().faint)).sense(egui::Sense::click()));
                                if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    skip = true;
                                }
                            }
                        }
                        UpdateState::Installing(msg) => {
                            ui.label(rt("Updating Padloom").size(22.0).family(theme::display()).color(pal().text));
                            ui.add_space(4.0);
                            ui.spinner();
                            ui.add(egui::Label::new(rt(msg).color(pal().muted)).wrap());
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
            *s = UpdateState::Installing(tf!("Downloading {}…", info.version));
        }
        std::thread::spawn(move || {
            // Whatever was on offer may be old by now: install the newest there is.
            let info = updater::latest_of(info);
            if let Ok(mut s) = state.lock() {
                *s = UpdateState::Installing(tf!("Downloading {}…", info.version));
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
        // Just the page's name: profiles are chosen on their own page.
        let _ = cfg;
        ui.heading(rt(title));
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
        let win = egui::Window::new(rt(self.selected.label(self.kind)).size(20.0).family(theme::display()))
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
                ui.label(rt("●").color(dot));
                ui.label(rt(txt).size(12.0).color(pal().muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Element::Button(b) = self.selected {
                        ui.menu_button(rt("Copy to…").color(pal().muted), |ui| {
                            let set = &mut self.edit.sets[self.edit_set];
                            let src = set.buttons.get(&b).cloned();
                            for other in Btn::ALL.into_iter().filter(|o| *o != b) {
                                if ui.button(tx(self.kind.label(other))).clicked() {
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
                    if ui.add(ghost_button("Clear")).on_hover_text(tx("Remove this mapping")).clicked() {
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
            ui.label(rt(tf!("Set {} · {}", self.edit_set + 1, self.edit.name)).size(12.0).color(pal().faint));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                ui.spacing_mut().slider_width = (ui.available_width() - 110.0).max(80.0);
                let set = &mut self.edit.sets[self.edit_set];
                let id = egui::Id::new(("ed", self.edit_set, format!("{:?}", self.selected)));
                if let Element::Button(b) = self.selected {
                    // A PlayStation controller's touchpad and mute buttons are at known places
                    // (codes 13 and 14), so there is nothing to learn unless it was taught otherwise.
                    let known = matches!(self.kind, ControllerKind::PlayStation | ControllerKind::PlayStation4) && crate::hidpad::default_code(b).is_some();
                    if b.needs_learning() && !(known && !cfg.extra_codes.contains_key(b.key()) && self.learning.is_none()) {
                        let learned = cfg.extra_codes.get(b.key()).copied();
                        let learning_this = self.learning.as_ref().is_some_and(|(lb, _, _)| *lb == b);
                        egui::Frame::none().fill(pal().card).stroke(Stroke::new(1.0_f32, if learned.is_some() { pal().border } else { pal().accent })).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::same(10.0)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            match (learning_this, learned) {
                                (true, _) => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(rt(tf!("Press {} on your controller…", self.kind.label(b))).color(pal().teal));
                                    });
                                    if ui.add(ghost_button("Cancel")).clicked() {
                                        self.learning = None;
                                    }
                                }
                                (false, None) => {
                                    ui.label(rt("Padloom needs to learn this button once for your controller.").size(12.0).color(pal().muted));
                                    if ui.add(primary_button("Learn button")).clicked() {
                                        let base = pad.as_ref().map(|p| p.extra_pressed.clone()).unwrap_or_default();
                                        self.learning = Some((b, base, Instant::now()));
                                    }
                                }
                                (false, Some(code)) => {
                                    ui.horizontal(|ui| {
                                        ui.label(rt(tf!("Learned (code {code})")).size(12.0).color(pal().faint));
                                        if ui.small_button(tx("Re-learn")).clicked() {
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
                            if bind.is_blank() {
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
                        section_title(ui, &tf!("Press the stick in ({})", self.kind.label(b)));
                        let mut bind = set.buttons.get(&b).cloned().unwrap_or_default();
                        if editor::binding_editor(ui, &mut self.cap, &mut bind, id.with("click")) {
                            if bind.is_blank() {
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

        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(rt("Controller"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    segmented(ui, &mut self.pad_tab, &[(PadTab::Options, "Options"), (PadTab::Speed, "Overclocking"), (PadTab::Motion, "Motion & feel"), (PadTab::Chords, "Chords"), (PadTab::Buttons, "Buttons")]);
                });
            });
            ui.add_space(6.0);
            let shown = self.edit.shown_sets();
            self.edit_set = self.edit_set.min(shown - 1);
            // Configurations belong to the buttons; the options are the same in all of them.
            if !matches!(self.pad_tab, PadTab::Options | PadTab::Speed) {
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
                        let r = ui.add(egui::TextEdit::singleline(name).hint_text(tf!("Configuration {}", i + 1)).desired_width(130.0));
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
                    let label = crate::model::set_title(&self.edit.sets[i].name, i);
                    let text = rt(label).family(semibold()).color(if sel { pal().text } else if used { pal().muted } else { pal().faint });
                    let btn = egui::Button::new(tx(text))
                        .min_size(vec2(32.0, CTL_H))
                        .fill(if sel { pal().accent_dim } else { Color32::TRANSPARENT })
                        .stroke(if sel { Stroke::new(1.0_f32, pal().accent) } else { Stroke::new(1.0_f32, pal().border) })
                        .rounding(Rounding::same(7.0));
                    let r = ui.add(btn);
                    if live_set == Some(i) {
                        ui.painter().circle_filled(r.rect.right_top() + vec2(-5.0, 5.0), 3.5, pal().teal);
                    }
                    let r = r.on_hover_text(tx("Click to switch to this configuration. Double-click or right-click to rename it."));
                    if r.double_clicked() {
                        ui.data_mut(|d| d.insert_temp(rename_id, i));
                    } else if r.clicked() {
                        self.edit_set = i;
                        self.shared.switch_set.store(i as u8, std::sync::atomic::Ordering::Release);
                    }
                    r.context_menu(|ui| {
                        if ui.button(tx("Rename")).clicked() {
                            ui.data_mut(|d| d.insert_temp(rename_id, i));
                            ui.close_menu();
                        }
                        // Only the last can go, so the numbers of the others stay as they are.
                        if i + 1 == shown && shown > 1 && ui.button(rt("Remove").color(pal().danger)).on_hover_text(tx("Deletes this set and everything bound in it")).clicked() {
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
                ui.menu_button(rt("Copy set to…").color(pal().muted), |ui| {
                    for i in (0..shown).filter(|i| *i != self.edit_set) {
                        if ui.button(tf!("Set {}", i + 1)).clicked() {
                            let mut copy = self.edit.sets[self.edit_set].clone();
                            copy.name = self.edit.sets[i].name.clone();
                            self.edit.sets[i] = copy;
                            changed = true;
                            ui.close_menu();
                        }
                    }
                });
                if status.pads.len() > 1 {
                    egui::ComboBox::from_id_salt("pad").selected_text(tf!("Pad {}", self.selected_pad + 1)).show_ui(ui, |ui| {
                        for (i, p) in status.pads.iter().enumerate() {
                            ui.selectable_value(&mut self.selected_pad, i, tx(format!("{}: {}", i + 1, p.name)));
                        }
                    });
                }
            });
            ui.add_space(4.0);
            if let Some(ls) = live_set {
                if ls != self.edit_set {
                    ui.label(rt(tf!("Controller is currently on set {}", ls + 1)).size(12.0).color(pal().teal));
                }
            }

            }
            page_scroll(ui, |ui| {
                if self.pad_tab == PadTab::Options {
                    changed |= self.controller_options(ui, cfg);
                    return;
                }
                if self.pad_tab == PadTab::Speed {
                    overclock::tab(ui, cfg, test_page::made_up().map(|m| m.0));
                    return;
                }
                if self.pad_tab == PadTab::Motion {
                    changed |= self.controller_motion(ui);
                    return;
                }
                if self.pad_tab == PadTab::Chords {
                    changed |= self.controller_chords(ui);
                    return;
                }
                let target = None;
                // The stage matches the pictures' own backdrop so they sit seamlessly in it.
                let stage = if pal().light { pal().card } else { Color32::from_rgb(17, 17, 20) };
                card().fill(stage).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    controller::show(ui, &self.edit.sets[self.edit_set], snap.as_ref(), target, self.kind, self.edge);
                    // The picture only shows what is pressed; buttons are chosen in the list below.
                    let hint = if snap.is_some() { "Pick a button in the list below to change what it does." } else { "Pick a button in the list below to change what it does. Connect a controller to see presses light up here." };
                    ui.vertical_centered(|ui| ui.label(rt(hint).size(12.0).color(pal().faint)));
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
                            let named = p.text(rect.left_center() + vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, ts(e.label(kind)), egui::FontId::new(13.0, if live || sel { semibold() } else { egui::FontFamily::Proportional }), pal().text);
                            let mapped = summary != "—";
                            let galley = p.layout_no_wrap(ts(summary), egui::FontId::proportional(12.5), if mapped { pal().teal } else { pal().faint });
                            // A long name, as some languages have, pushes what it does along.
                            let gp = egui::pos2((rect.left() + 140.0).max(named.right() + 10.0), rect.center().y - galley.size().y / 2.0);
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
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            self.header(ui, "Profiles", cfg);
            let names = self.profile_names();
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "New profile");
                // The buttons run on to a second line where they don't fit, as in languages with longer words.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text(tx("Profile name")).desired_width((ui.available_width() - 570.0).clamp(110.0, 240.0)));
                    let create = |app: &mut App, cfg: &mut Config| {
                        let name = unique_name(&names, &app.new_name);
                        let mut p = Profile::default();
                        p.name = name.clone();
                        app.flush_save(true);
                        if let Err(e) = storage::save_profile(&p) {
                            app.notify(tf!("Could not save: {e}"), true);
                        }
                        app.shared.put_profile(p);
                        app.switch_profile(cfg, &name);
                        app.new_name.clear();
                        app.notify(tf!("Created {name}"), false);
                    };
                    if ui.add(primary_button("Create profile")).clicked() {
                        create(self, cfg);
                    }
                    if ui.add(ghost_button("Import")).on_hover_text(tx("Import a .padloom, AntiMicroX, DS4Windows or Steam Input file")).clicked() {
                        self.import_dialog(cfg);
                    }
                    if ui.add(ghost_button("From Steam")).on_hover_text(tx("Bring in a controller layout you use in Steam")).clicked() {
                        self.steam_list = if self.steam_list.is_some() { None } else { Some(crate::steamcfg::found()) };
                    }
                    if ui.add(ghost_button("Paste code")).on_hover_text(tx("Import a profile from a share code you copied")).clicked() {
                        self.import_code(cfg);
                    }
                    if ui.add(ghost_button("Open profiles folder")).clicked() {
                        let dir = storage::profiles_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        platform::open_folder(&dir);
                    }
                });
                ui.add(egui::Label::new(rt("Export as .padloom to keep everything, as .amgp to open the layout in AntiMicroX, or copy a share code to paste to a friend. Import takes either file; Paste code takes a code.").size(12.0).color(pal().faint)).wrap());
                self.steam_layouts(ui, cfg);
            });
            ui.add_space(12.0);

            page_scroll(ui, |ui| {
                self.starter_card(ui, cfg, &names);
                ui.add_space(12.0);
                self.gallery_card(ui, cfg);
                ui.add_space(12.0);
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
                                if ui.button(tx("Cancel")).clicked() {
                                    self.rename = None;
                                }
                            } else {
                                ui.label(rt(name).size(15.0).family(semibold()));
                                if active {
                                    ui.label(rt("ACTIVE").size(10.0).color(pal().accent).family(semibold()));
                                }
                                let rules = cfg.rules.iter().filter(|r| &r.profile == name).count();
                                if rules > 0 {
                                    ui.label(rt(tf!("{rules} auto rule{}", if rules == 1 { "" } else { "s" })).size(12.0).color(pal().teal));
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if names.len() > 1 && ui.add(egui::Button::new(rt("Delete").color(pal().danger)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, pal().border))).clicked() {
                                    self.delete_profile(cfg, name);
                                }
                                if ui.add(ghost_button("Export")).on_hover_text(tx("Save this profile to a file")).clicked() {
                                    self.export_dlg = Some(transfer::ExportDialog::new(name));
                                }
                                if ui.add(ghost_button("Duplicate")).clicked() {
                                    let src = if active { Some(self.edit.clone()) } else { self.shared.profiles.lock().ok().and_then(|m| m.get(name).map(|p| (**p).clone())) };
                                    if let Some(mut p) = src {
                                        p.name = unique_name(&names, &format!("{name} copy"));
                                        let _ = storage::save_profile(&p);
                                        self.notify(tf!("Created {}", p.name), false);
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
            self.notify(tf!("Could not save: {e}"), true);
            return;
        }
        let _ = storage::delete_profile(old);
        self.shared.remove_profile(old);
        self.shared.put_profile(p.clone());
        for r in cfg.rules.iter_mut().filter(|r| r.profile == old) {
            r.profile = new.to_string();
        }
        // Steps of other profiles that change to this one go on doing so.
        let others: Vec<Profile> = self.shared.profiles.lock().map(|m| m.values().map(|p| (**p).clone()).collect()).unwrap_or_default();
        for mut other in others {
            let mut hit = false;
            for s in crate::bundle::bindings_mut(&mut other).into_iter().flat_map(|b| &mut b.adv.steps) {
                if let Step::Profile { name } = s {
                    if name == old {
                        *name = new.to_string();
                        hit = true;
                    }
                }
            }
            if hit {
                let _ = storage::save_profile(&other);
                if other.name == p.name {
                    p = other.clone();
                } else if other.name == self.edit.name {
                    self.edit = other.clone();
                }
                self.shared.put_profile(other);
            }
        }
        if cfg.active_profile == old {
            cfg.active_profile = new.to_string();
            self.edit = p;
        }
    }

    fn delete_profile(&mut self, cfg: &mut Config, name: &str) {
        if let Err(e) = storage::delete_profile(name) {
            self.notify(tf!("Could not delete: {e}"), true);
            return;
        }
        self.shared.remove_profile(name);
        if cfg.active_profile == name {
            self.dirty_since = None;
            if let Some(first) = self.profile_names().first().cloned() {
                self.switch_profile(cfg, &first);
            }
        }
        self.notify(tf!("Deleted {name}"), false);
    }

    fn auto_page(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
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
                    ui.label(rt("No rules yet. Add one below or pick a recently used app.").color(pal().faint));
                }
                // A rule can also say which of the profile's configurations comes on with the app,
                // and with it that configuration's light bar and trigger feel. It is the same
                // list as "Games with their own set" on the Controller tab.
                let games = &mut cfg.pad_row.games;
                for (i, r) in cfg.rules.iter_mut().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut r.exe).hint_text(tx("game.exe")).desired_width(200.0));
                        ui.label(rt("uses").color(pal().faint));
                        let missing = !names.contains(&r.profile);
                        let label = if missing { rt(format!("{} (missing)", r.profile)).color(pal().danger) } else { rt(&r.profile) };
                        egui::ComboBox::from_id_salt(("rule", i)).width(170.0).selected_text(tx(label)).show_ui(ui, |ui| {
                            for n in &names {
                                ui.selectable_value(&mut r.profile, n.clone(), tx(n));
                            }
                        });
                        let exe = r.exe.trim();
                        let at = games.iter().position(|g| !exe.is_empty() && g.exe.trim().eq_ignore_ascii_case(exe));
                        let mut pick = at.map(|a| games[a].set);
                        let named = |s: Option<u8>| s.map_or(tr("Keeps its configuration").to_string(), |s| tf!("Configuration {}", s + 1));
                        let combo = egui::ComboBox::from_id_salt(("rule-set", i)).width(190.0).selected_text(named(pick)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut pick, None, named(None));
                            for s in 0..crate::model::SET_COUNT as u8 {
                                ui.selectable_value(&mut pick, Some(s), named(Some(s)));
                            }
                        });
                        combo.response.on_hover_text(tx("The controller configuration that comes on while this app is in front, with its light bar and trigger feel. The one you were on comes back when you leave"));
                        if !exe.is_empty() && pick != at.map(|a| games[a].set) {
                            match (pick, at) {
                                (Some(s), Some(a)) => games[a].set = s,
                                (Some(s), None) => games.push(crate::model::GameSet { exe: exe.to_string(), set: s }),
                                (None, Some(a)) => {
                                    games.remove(a);
                                }
                                (None, None) => {}
                            }
                        }
                        if ui.add(egui::Button::new(rt("×").color(pal().muted)).frame(false)).on_hover_text(tx("Remove rule")).clicked() {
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
                ui.label(rt("Click one to create a rule for it with the active profile.").size(12.0).color(pal().faint));
                ui.horizontal_wrapped(|ui| {
                    for exe in &status.recent_exes {
                        let exists = cfg.rules.iter().any(|r| r.exe.eq_ignore_ascii_case(exe));
                        let b = egui::Button::new(rt(exe).color(if exists { pal().faint } else { pal().text })).rounding(Rounding::same(14.0));
                        if ui.add_enabled(!exists, b).clicked() {
                            cfg.rules.push(AutoRule { exe: exe.clone(), profile: cfg.active_profile.clone() });
                        }
                    }
                    if status.recent_exes.is_empty() {
                        ui.label(rt("Switch to another app and come back.").color(pal().faint));
                    }
                });
            });
        });
    }

    fn settings_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            self.header(ui, "Settings", cfg);
            page_scroll(ui, |ui| {
                self.account_card(ui);
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Appearance");
                    let hint = |ui: &mut egui::Ui, label: &str, text: &str| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(tx(label));
                            ui.label(rt(text).size(12.0).color(pal().muted));
                        });
                    };
                    setting_row(ui, "Language", "The language Padloom is shown in", |ui| {
                        egui::ComboBox::from_id_salt("language").width(190.0).selected_text(tr(cfg.language.name())).show_ui(ui, |ui| {
                            for lang in crate::lang::Lang::ALL {
                                // Each language is named in itself, so it can be found from any other.
                                ui.selectable_value(&mut cfg.language, lang, tr(lang.name()));
                            }
                        });
                    });
                    if crate::lang::now() != crate::lang::Lang::English {
                        setting_row(ui, "Translations", "They were made by machine and no native speaker has checked them yet. If something reads wrong, say what it should be: it opens a private form on padloom.app", |ui| {
                            if ui.add(ghost_button("Suggest a better translation")).clicked() {
                                crate::report::open_translation(cfg.language);
                            }
                        });
                    }
                    setting_row(ui, "Theme", "Graphite or black, or light", |ui| {
                        let opts: Vec<(ThemeMode, &str)> = ThemeMode::ALL.iter().rev().map(|m| (*m, m.label())).collect();
                        segmented(ui, &mut cfg.theme, &opts);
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
                    hint(ui, "Input light-up colour", "What pressed buttons and keys glow in on the Controller and Keyboard & mouse pages");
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
                    setting_row(ui, "Guided start", "The few steps shown the first time Padloom opens: connect a controller, pick a game, start from a ready profile", |ui| {
                        if ui.add(ghost_button("Show it again")).clicked() {
                            cfg.welcomed = false;
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("welcome-step"), 0usize));
                        }
                    });
                    if let Some(e) = &self.tray_error {
                        ui.label(rt(tf!("Tray icon unavailable: {e}")).size(12.0).color(pal().danger));
                    }
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Mapping");
                    toggle_row(ui, "Notes on screen", "A small banner over your game when a clip is saved or a configuration is switched to. It never takes the keyboard or mouse. Games in exclusive full screen hide it", &mut cfg.notes);
                    toggle_row(
                        ui,
                        "Only in games",
                        "Rebinds, macro hotkeys and scripts only work while a game is the window in front. Tab out and everything goes back to normal",
                        &mut cfg.only_in_game,
                    );
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Hardware that isn't recognised");
                    ui.label(rt("If Padloom doesn't know your keyboard, mouse or controller, send a report. It opens on padloom.app in your browser, already filled in with what your devices say they are (maker and model numbers, never serial numbers). You only type what the device is and press Send. Reports are private, and you don't need an account.").size(12.0).color(pal().muted));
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
                    section_title(ui, "Backup");
                    let owner = self.hwnd.load(Ordering::Relaxed);
                    setting_row(ui, "Keep profiles in a synced folder", "Pick a folder inside OneDrive, Dropbox or Google Drive and your profiles follow you to every PC that picks the same folder. The newer copy of a profile wins", |ui| {
                        if !cfg.sync_folder.is_empty() && ui.add(ghost_button("Stop")).clicked() {
                            cfg.sync_folder.clear();
                        }
                        if ui.add(ghost_button(if cfg.sync_folder.is_empty() { "Choose a folder…" } else { "Change…" })).clicked() {
                            if let Some(dir) = platform::pick_folder(owner, &ts("Folder to keep profiles in")) {
                                cfg.sync_folder = dir.to_string_lossy().into_owned();
                            }
                        }
                    });
                    if !cfg.sync_folder.is_empty() {
                        ui.label(egui::RichText::new(&cfg.sync_folder).monospace().size(12.0).color(pal().muted));
                        if let Some(e) = &self.sync_error {
                            ui.label(rt(tf!("Couldn't sync: {e}")).size(12.0).color(pal().danger));
                        }
                    }
                    setting_row(ui, "Everything in one file", "Settings, profiles, macros and scripts. For a new PC, or for going back after a mistake", |ui| {
                        if ui.add(ghost_button("Restore…")).clicked() {
                            if let Some(path) = platform::open_backup_dialog(owner) {
                                match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| crate::backup::parse(&t)) {
                                    Ok(b) => self.restore = Some(b),
                                    Err(e) => self.notify(e, true),
                                }
                            }
                        }
                        if ui.add(primary_button("Back up…")).clicked() {
                            self.save_everything(cfg);
                            if let Some(path) = platform::save_backup_dialog(owner, "Padloom.padloom-backup") {
                                match crate::backup::make(updater::current_version()).and_then(|t| std::fs::write(&path, t).map_err(|e| e.to_string())) {
                                    Ok(()) => self.notify(tf!("Backed up to {}", path.display()), false),
                                    Err(e) => self.notify(tf!("Could not back up: {e}"), true),
                                }
                            }
                        }
                    });
                    if let Some(b) = &self.restore {
                        let profiles = b.files.keys().filter(|k| k.starts_with("profiles/")).count();
                        ui.add(egui::Label::new(rt(tf!("This backup has {profiles} profile{} and was made by Padloom {}. Restoring replaces everything Padloom has now, then restarts it. What you have now is kept beside your settings as before-restore.padloom-backup.", if profiles == 1 { "" } else { "s" }, b.app_version)).size(12.5).color(pal().face_y)).wrap());
                        let mut go = false;
                        let mut cancel = false;
                        ui.horizontal_wrapped(|ui| {
                            go = ui.add(primary_button("Restore and restart")).clicked();
                            cancel = ui.add(ghost_button("Cancel")).clicked();
                        });
                        if cancel {
                            self.restore = None;
                        } else if go {
                            self.save_everything(cfg);
                            let kept = crate::backup::make(updater::current_version()).and_then(|t| storage::write_atomic(&storage::root().join("before-restore.padloom-backup"), t.as_bytes()).map_err(|e| e.to_string()));
                            let done = kept.and_then(|_| self.restore.as_ref().map_or(Ok(0), crate::backup::restore));
                            match done.and_then(|_| std::env::current_exe().map_err(|e| e.to_string())).and_then(|exe| updater::relaunch(&exe)) {
                                Ok(()) => crate::exit_without_saving(&self.shared),
                                Err(e) => {
                                    self.restore = None;
                                    self.notify(tf!("Could not restore: {e}"), true);
                                }
                            }
                        }
                    }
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
                        if ui.add_enabled(!busy, egui::Button::new(tx("Check now"))).clicked() {
                            let st = self.update.clone();
                            let c = ctx.clone();
                            std::thread::spawn(move || {
                                updater::run_check(&st);
                                c.request_repaint();
                            });
                        }
                        let (text, color) = match &state {
                            UpdateState::Idle => (tf!("Version {} (Stable)", updater::current_version()), pal().faint),
                            UpdateState::Checking => ("Checking…".to_string(), pal().muted),
                            UpdateState::UpToDate => (tf!("You're on the latest version: {} (Stable)", updater::current_version()), pal().teal),
                            UpdateState::Available(i) => (tf!("Version {} is available.", i.version), pal().accent),
                            UpdateState::Installing(m) => (m.clone(), pal().muted),
                            UpdateState::Failed(e) => (e.clone(), pal().danger),
                        };
                        ui.add(egui::Label::new(rt(text).size(12.0).color(color)).wrap());
                    });
                });
                ui.add_space(12.0);
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(56.0)));
                        ui.vertical(|ui| {
                            ui.label(rt(format!("{} {} (Stable)", crate::APP_NAME, env!("CARGO_PKG_VERSION"))).size(16.0).family(semibold()));
                            ui.label(rt("Maps game controllers to keyboard and mouse.").color(pal().muted));
                            ui.label(rt(storage::root().display().to_string()).size(12.0).color(pal().faint).monospace());
                        });
                    });
                });
            });
        });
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
                    ui.label(rt(msg).color(if err { pal().danger } else { pal().text }));
                });
        });
    }
}

impl eframe::App for App {
    /// Dev aid: PADLOOM_SNAPSHOT_POINT=x,y has the pointer there in a picture of the app.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.snapshot.is_none() {
            return;
        }
        if let Some((x, y)) = std::env::var("PADLOOM_SNAPSHOT_POINT").ok().and_then(|p| p.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))) {
            input.events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
        }
    }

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
        self.cap.profile_names = self.profile_names().into_iter().filter(|n| *n != self.edit.name).collect();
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
                self.notify(tf!("Learned {}", self.kind.label(b)), false);
            } else if started.elapsed() > Duration::from_secs(15) {
                self.learning = None;
                self.notify("Nothing was pressed. If the button still isn't detected, Windows may not report it for this controller.", true);
            }
        }

        theme::sync_lang(ctx, cfg.language);
        theme::sync(ctx, cfg.theme, cfg.accent, cfg.input_glow);
        crate::design::set_active(cfg.design_on.then_some(&cfg.design));
        cfg.learn_games(&status.games);
        self.notice_games(&mut cfg);
        crate::mice::set_look(cfg.keyboard_look);
        crate::keyboards::set_look(cfg.keyboard_look);
        crate::keyboards::set_choice(&cfg.keyboard_pic);
        // Dev aid: PADLOOM_SNAPSHOT_OVER draws the application overlay in place of all this, as
        // PADLOOM_SNAPSHOT_TRACKER poses it. Its words are what else is there: a menu that is
        // open (account, bell), or a made-up match (regular, point, overtime, final).
        if let Some(words) = std::env::var("PADLOOM_SNAPSHOT_OVER").ok().filter(|_| self.snapshot.is_some()) {
            self.tracker_pose(&mut cfg);
            self.over_posed(ctx, &mut cfg, &words);
            self.snapshot_step(ctx);
            return;
        }
        self.title_bar(ctx);
        self.sidebar(ctx, &mut cfg, &status);
        self.page_fade(ctx);
        match self.page {
            Page::Controller => self.controller_page(ctx, &mut cfg, &status),
            Page::Kbm => self.kbm_page(ctx, &mut cfg),
            Page::Battery => self.battery_page(ctx, &mut cfg),
            Page::Test => self.test_page(ctx, &mut cfg, &status),
            Page::Discord => self.discord_page(ctx, &mut cfg, &status),
            Page::Clips => self.clips_page(ctx, &mut cfg),
            Page::Tracker => self.tracker_page(ctx, &mut cfg),
            Page::Designer => self.designer_page(ctx, &mut cfg),
            Page::Profiles => self.profiles_page(ctx, &mut cfg, &status),
            Page::Macros => self.macros_page(ctx, &mut cfg),
            Page::Scripts => self.scripts_page(ctx, &mut cfg),
            Page::Execution => self.execution_page(ctx, &mut cfg),
            Page::GameMacros => self.game_macros_page(ctx, &mut cfg),
            Page::Overlay => self.overlay_page(ctx, &mut cfg, &status),
            Page::AutoSwitch => self.auto_page(ctx, &mut cfg, &status),
            Page::Settings => self.settings_page(ctx, &mut cfg),
            Page::Admin => self.admin_page(ctx, &mut cfg),
        }
        self.export_dialog_ui(ctx, &cfg, &status);
        self.welcome_ui(ctx, &mut cfg, &status);
        self.intro_ui(ctx);
        self.whats_new_ui(ctx, &mut cfg);
        self.sync_tick(&mut cfg);
        crate::stream::set(cfg.stream.on && self.snapshot.is_none(), cfg.stream.port, cfg.stream.sent);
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
            self.shared.set_config(cfg.clone());
            self.unsaved = true;
        }
        self.siege.rest(false, false);
        if self.siege.let_go() && !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings();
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
        Page::Test => {
            // A stick in its circle.
            p.circle_stroke(c, 7.5, st);
            p.line_segment([c, c + vec2(3.2, -3.2)], st);
            p.circle_filled(c + vec2(3.2, -3.2), 2.0, col);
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
        Page::Tracker => {
            // Three bars of a chart.
            p.rect_filled(r(-5.5, 3.0, 3.0, 6.0), Rounding::same(1.0), col);
            p.rect_filled(r(0.0, 0.5, 3.0, 11.0), Rounding::same(1.0), col);
            p.rect_filled(r(5.5, 2.0, 3.0, 8.0), Rounding::same(1.0), col);
        }
        Page::Clips => {
            // A screen with a play mark in it.
            p.rect_stroke(r(0.0, 0.0, 16.0, 11.0), Rounding::same(2.5), st);
            p.add(egui::Shape::convex_polygon(vec![c + vec2(-2.0, -3.0), c + vec2(3.2, 0.0), c + vec2(-2.0, 3.0)], col, Stroke::NONE));
        }
        Page::Battery => {
            p.rect_stroke(r(-1.0, 0.0, 15.0, 9.0), Rounding::same(2.5), st);
            p.rect_filled(r(8.0, 0.0, 2.0, 4.0), Rounding::same(1.0), col);
            p.rect_filled(r(-3.0, 0.0, 7.0, 5.0), Rounding::same(1.0), col);
        }
        Page::Admin => {
            // A shield with a tick on it.
            p.add(egui::Shape::closed_line([vec2(0.0, -8.0), vec2(6.5, -5.5), vec2(6.0, 1.5), vec2(0.0, 7.5), vec2(-6.0, 1.5), vec2(-6.5, -5.5)].iter().map(|v| c + *v).collect(), st));
            p.add(egui::Shape::line(vec![c + vec2(-2.8, -0.8), c + vec2(-0.6, 1.6), c + vec2(3.0, -2.8)], st));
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
