//! The Clips page: switching clips on, how they are made, and the clips saved so far.

use super::theme::*;
use super::App;
use crate::clips::{self, Clip, Doing, join};
use crate::model::{ClipQuality, Config};
use eframe::egui::{self, Rounding, Stroke, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A clip's picture and length, once they have been read from its file.
struct Seen {
    info: join::Info,
    tex: Option<egui::TextureHandle>,
}

/// A clip open in the player, and the stretch of it marked to keep.
struct Playing {
    path: PathBuf,
    player: clips::play::Player,
    tex: Option<egui::TextureHandle>,
    /// The stretch to keep. `to` is None until the clip's length is known.
    from: i64,
    to: Option<i64>,
    /// What is being dragged along the bar: 0 the moment showing, 1 the start, 2 the end.
    grab: u8,
    /// The moment last asked for, shown until the player gets there.
    want: Option<(i64, Instant)>,
    /// True until the page has scrolled to the player.
    fresh: bool,
}

/// The shortest stretch that can be kept.
const SHORTEST: i64 = clips::video::SECOND / 5;

#[derive(Default)]
struct Page {
    clips: Vec<Clip>,
    listed: Option<(u64, Instant)>,
    seen: HashMap<PathBuf, Seen>,
    asked: Vec<PathBuf>,
    renaming: Option<(PathBuf, String)>,
    play: Option<Playing>,
    muted: bool,
    note: Option<(String, bool)>,
}

static PAGE: Mutex<Option<Page>> = Mutex::new(None);
/// Clips whose picture is wanted, and the pictures made: width, height, dots.
static WANTED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static MADE: Mutex<Vec<(PathBuf, join::Info, usize, usize, Vec<u8>)>> = Mutex::new(Vec::new());
/// What a cut running in the background came to, and how far along one is (0 to 1).
static CUT_DONE: Mutex<Option<Result<PathBuf, String>>> = Mutex::new(None);
static CUT_AT: Mutex<Option<f32>> = Mutex::new(None);
/// How far along making a small copy is, and what came of the last one: the copy, its size,
/// and whether it went on the clipboard.
static SMALL_AT: Mutex<Option<f32>> = Mutex::new(None);
static SMALL_DONE: Mutex<Option<Result<(PathBuf, u64, bool), String>>> = Mutex::new(None);
/// The biggest file Discord takes from someone without Nitro.
const DISCORD_BYTES: u64 = 10_000_000;

/// Makes a copy of a clip small enough for Discord, and puts it on the clipboard.
fn make_small(path: &Path) {
    let out = free_name(path.parent().unwrap_or(Path::new(".")), &format!("{} small", stem(path)));
    let path = path.to_path_buf();
    *lock(&SMALL_AT) = Some(0.0);
    let _ = std::thread::Builder::new().name("padloom-clip-small".into()).spawn(move || {
        let _ = clips::video::start_media();
        let made = join::shrink(&path, &out, DISCORD_BYTES, &|at| *lock(&SMALL_AT) = Some(at));
        *lock(&SMALL_AT) = None;
        *lock(&SMALL_DONE) = Some(match made {
            Ok(size) => Ok((out.clone(), size, crate::platform::copy_file(&out))),
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                Err(e.message())
            }
        });
    });
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads clips' lengths and pictures off the UI's thread, one after another.
fn picture_maker() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-clip-pictures".into()).spawn(|| {
            let _ = clips::video::start_media();
            loop {
                let next = lock(&WANTED).pop();
                let Some(path) = next else {
                    std::thread::sleep(Duration::from_millis(150));
                    continue;
                };
                let info = join::info(&path).unwrap_or_default();
                // A picture from a little way in, made small: the page shows many at once.
                let small = join::picture(&path, (info.length / 3).min(2 * clips::video::SECOND)).ok().and_then(|(w, h, rgba)| {
                    let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
                    let img = image::imageops::crop_imm(&img, 0, 0, info.w.min(w as u32).max(1), info.h.min(h as u32).max(1)).to_image();
                    let to_w = 400.min(img.width()).max(1);
                    let to_h = (img.height() as u64 * to_w as u64 / img.width().max(1) as u64).max(1) as u32;
                    let s = image::imageops::resize(&img, to_w, to_h, image::imageops::FilterType::Triangle);
                    Some((s.width() as usize, s.height() as usize, s.into_raw()))
                });
                let (w, h, rgba) = small.unwrap_or((0, 0, Vec::new()));
                lock(&MADE).push((path, info, w, h, rgba));
            }
        });
    });
}

/// Whether a file is small enough for Discord.
fn size_fits(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() <= DISCORD_BYTES)
}

fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1024.0) } else if mb >= 10.0 { format!("{mb:.0} MB") } else { format!("{mb:.1} MB") }
}

/// How long ago a clip was saved: "just now", "5 minutes ago", "3 days ago".
fn ago(t: std::time::SystemTime) -> String {
    let secs = t.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    let say = |n: u64, what: &str| format!("{n} {what}{} ago", if n == 1 { "" } else { "s" });
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => say(secs / 60, "minute"),
        3600..=86_399 => say(secs / 3600, "hour"),
        _ => say(secs / 86_400, "day"),
    }
}

/// A new name beside `path` that nothing has yet: "name.mp4", "name 2.mp4"…
fn free_name(dir: &Path, name: &str) -> PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{name}.mp4") } else { format!("{name} {n}.mp4") })).find(|p| !p.exists()).unwrap_or_else(|| dir.join(format!("{name}.mp4")))
}

/// Closes the player if it has this clip open, and waits for it to let go of the file, so
/// the clip can be renamed or deleted.
fn close_player(page: &mut Page, path: &Path) {
    if page.play.as_ref().is_some_and(|p| p.path == path) {
        page.play = None;
        std::thread::sleep(Duration::from_millis(350));
    }
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Opens a clip in the player.
fn open_player(ctx: &egui::Context, path: &Path, muted: bool) -> Playing {
    let c = ctx.clone();
    let player = clips::play::Player::open(path, muted, move || c.request_repaint());
    Playing { path: path.to_path_buf(), player, tex: None, from: 0, to: None, grab: 0, want: None, fresh: true }
}

/// Saves the marked stretch as a new clip beside the one it is from, in the background.
fn save_stretch(path: &Path, from: i64, to: i64, whole_to_end: bool) {
    let out = free_name(path.parent().unwrap_or(Path::new(".")), &format!("{} cut", stem(path)));
    let path = path.to_path_buf();
    *lock(&CUT_AT) = Some(0.0);
    let _ = std::thread::Builder::new().name("padloom-clip-cut".into()).spawn(move || {
        let _ = clips::video::start_media();
        // From the very beginning the clip is copied as it is, which is instant and loses
        // nothing. From anywhere else the pictures are made again so it starts on the exact one.
        let to = if whole_to_end { i64::MAX / 4 } else { to };
        let made = if from == 0 { join::join(&[join::Part { path, from: 0, to }], &out) } else { join::cut_exact(&path, from, to, &out, &|at| *lock(&CUT_AT) = Some(at)) };
        *lock(&CUT_AT) = None;
        *lock(&CUT_DONE) = Some(made.map(|_| out.clone()).map_err(|e| {
            let _ = std::fs::remove_file(&out);
            e.message()
        }));
    });
}

/// The player: the clip's picture, a bar to move along it and mark a stretch on, and the
/// buttons. Gives true when it is to be closed.
fn player_panel(ui: &mut egui::Ui, play: &mut Playing, muted: &mut bool) -> bool {
    let mut close = false;
    let frame = egui::Frame::none().fill(pal().card_hi).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::same(12.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let p = &play.player;
        if let Some(f) = p.take_frame() {
            let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
            match &mut play.tex {
                Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                None => play.tex = Some(ui.ctx().load_texture("clip-player", img, egui::TextureOptions::LINEAR)),
            }
        }
        let length = p.length();
        let one = p.frame_length();
        if length > 0 && play.to.is_none() {
            play.to = Some(length);
        }
        let to = play.to.unwrap_or(length);
        ui.horizontal(|ui| {
            ui.label(rt(stem(&play.path)).family(semibold()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(ghost_button("Close")).clicked() {
                    close = true;
                }
                if ui.add(ghost_button("Open in your video player")).clicked() {
                    p.pause();
                    crate::platform::open_folder(&play.path);
                }
            });
        });
        ui.add_space(6.0);

        // The picture, as big as fits, on a dark ground; a click plays or pauses.
        let shape = play.tex.as_ref().map_or(16.0 / 9.0, |t| t.size()[0] as f32 / t.size()[1].max(1) as f32);
        let high = (ui.available_width() / shape).min(440.0).round();
        let (ground, resp) = ui.allocate_exact_size(vec2(ui.available_width(), high), egui::Sense::click());
        let paint = ui.painter_at(ground);
        paint.rect_filled(ground, Rounding::same(6.0), egui::Color32::from_rgb(8, 9, 12));
        if let Some(tex) = &play.tex {
            let pic = egui::Rect::from_center_size(ground.center(), vec2((high * shape).min(ground.width()), high));
            egui::Image::new(tex).paint_at(ui, pic);
        }
        if !p.playing() {
            let c = ground.center();
            paint.circle_filled(c, 24.0, egui::Color32::from_black_alpha(130));
            paint.add(egui::Shape::convex_polygon(vec![c + vec2(-7.0, -11.0), c + vec2(13.0, 0.0), c + vec2(-7.0, 11.0)], egui::Color32::WHITE, Stroke::NONE));
        }
        let toggle = |p: &clips::play::Player| if p.playing() { p.pause() } else { p.play() };
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            toggle(p);
        }
        ui.add_space(6.0);

        // The bar: the stretch to keep is lit, with a handle at each end, and a mark shows the
        // moment on screen. Dragging anywhere else moves through the clip.
        let (bar, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click_and_drag());
        let paint = ui.painter_at(bar);
        let (left, span) = (bar.left() + 8.0, (bar.width() - 16.0).max(1.0));
        let x_of = |t: i64| left + span * (t as f32 / length.max(1) as f32).clamp(0.0, 1.0);
        let t_of = |x: f32| (((x - left) / span).clamp(0.0, 1.0) as f64 * length as f64) as i64;
        if let Some(at) = resp.interact_pointer_pos().filter(|_| length > 0) {
            if resp.drag_started() || resp.clicked() {
                let near = |t: i64| (at.x - x_of(t)).abs() <= 9.0;
                // Where the handles sit together, the one on the pointer's side is taken.
                play.grab = if resp.clicked() { 0 } else if near(to) && (!near(play.from) || at.x > x_of(play.from)) { 2 } else if near(play.from) { 1 } else { 0 };
            }
            let t = t_of(at.x);
            let show = match play.grab {
                1 => {
                    play.from = t.min(to - SHORTEST).max(0);
                    play.from
                }
                2 => {
                    play.to = Some(t.max(play.from + SHORTEST).min(length));
                    // The last picture kept is the one before the end.
                    (play.to.unwrap_or(length) - one).max(0)
                }
                _ => t,
            };
            if play.want.is_none_or(|w| w.0 != show) {
                p.seek(show);
                play.want = Some((show, Instant::now()));
            }
        }
        if resp.drag_stopped() {
            play.grab = 0;
        }
        let to = play.to.unwrap_or(length);
        // The moment asked for is shown until the player has got there.
        if play.want.is_some_and(|w| !resp.dragged() && ((p.position() - w.0).abs() <= one || w.1.elapsed() > Duration::from_millis(600))) {
            play.want = None;
        }
        let at = play.want.map_or(p.position(), |w| w.0);
        let mid = bar.center().y;
        let track = egui::Rect::from_min_max(egui::pos2(left, mid - 3.0), egui::pos2(left + span, mid + 3.0));
        paint.rect_filled(track, Rounding::same(3.0), pal().inset);
        if length > 0 {
            paint.rect_filled(egui::Rect::from_min_max(egui::pos2(x_of(play.from), mid - 3.0), egui::pos2(x_of(to), mid + 3.0)), Rounding::same(3.0), pal().accent);
            for (t, grabbed) in [(play.from, play.grab == 1), (to, play.grab == 2)] {
                let handle = egui::Rect::from_center_size(egui::pos2(x_of(t), mid), vec2(if grabbed { 7.0 } else { 5.0 }, 22.0));
                paint.rect_filled(handle, Rounding::same(2.5), pal().accent);
                paint.rect_stroke(handle, Rounding::same(2.5), Stroke::new(1.0_f32, pal().card_hi));
            }
            paint.circle_filled(egui::pos2(x_of(at), mid), 6.5, pal().text);
            paint.circle_stroke(egui::pos2(x_of(at), mid), 6.5, Stroke::new(1.5_f32, pal().card_hi));
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.add_space(2.0);

        // With nothing being typed into, Space plays and the arrows step a picture.
        if ui.memory(|m| m.focused().is_none()) {
            let (space, back, on) = ui.input(|i| (i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
            if space {
                toggle(p);
            }
            if back || on {
                p.step(if on { 1 } else { -1 });
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if ui.add(primary_button(if p.playing() { "Pause" } else { "Play" }).min_size(vec2(72.0, CTL_H))).on_hover_text(tx("Space")).clicked() {
                toggle(p);
            }
            if ui.add(ghost_button("Back a frame")).on_hover_text(tx("Left arrow")).clicked() {
                p.step(-1);
            }
            if ui.add(ghost_button("On a frame")).on_hover_text(tx("Right arrow")).clicked() {
                p.step(1);
            }
            if ui.add(ghost_button(if *muted { "Sound is off" } else { "Sound is on" })).on_hover_text(tx("Plays the clip's first sound track. A microphone track is kept in the file but not played here")).clicked() {
                *muted = !*muted;
                p.set_muted(*muted);
            }
            ui.label(rt(format!("{} of {}", clips::play::clock(at), clips::play::clock(length))).color(pal().muted).monospace().size(12.0));
        });
        ui.add_space(8.0);
        ui.label(rt("To keep part of it, drag the two handles on the bar, or go to a moment and mark it. The stretch is saved as a new clip and this one stays as it is.").size(11.5).color(pal().faint));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let here = p.position();
            if ui.add_enabled(length > 0 && here + SHORTEST <= to, ghost_button("Start here")).clicked() {
                play.from = here;
            }
            if ui.add_enabled(length > 0 && here + one >= play.from + SHORTEST, ghost_button("End here")).on_hover_text(tx("The picture showing is the last one kept")).clicked() {
                play.to = Some((here + one).min(length));
            }
            let whole = play.from == 0 && to >= length;
            let busy = lock(&CUT_AT).is_some();
            let secs = (to - play.from) as f32 / clips::video::SECOND as f32;
            if ui.add_enabled(length > 0 && !whole && !busy, primary_button(&tf!("Save the {secs:.1} seconds as a new clip"))).on_disabled_hover_text(tx(if busy { "A stretch is being saved" } else { "Mark a stretch shorter than the whole clip first" })).clicked() {
                p.pause();
                save_stretch(&play.path, play.from, to, to >= length);
            }
            if !whole {
                let how = if play.from == 0 { "" } else { " Starting partway through, its pictures are made again so it begins on the exact one; that takes a few seconds." };
                ui.label(rt(tf!("{} to {}.{how}", clips::play::clock(play.from), clips::play::clock(to))).size(11.5).color(pal().faint));
            }
        });
    });
    if play.fresh {
        play.fresh = false;
        ui.scroll_to_rect(frame.response.rect, Some(egui::Align::TOP));
    }
    close
}

impl App {
    pub(super) fn clips_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        // Dev aid: a snapshot shows made-up settings and no clips, unless PADLOOM_SNAPSHOT_CLIPS asks for the real folder.
        let snapshot = self.snapshot.is_some() && std::env::var("PADLOOM_SNAPSHOT_CLIPS").is_err();
        let mut demo = crate::model::ClipsCfg { enabled: true, ..Default::default() };
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Clips", cfg);
            ui.label(rt("Padloom can record your game as you play and save the last stretch of it when you press a key. Clips stay on this PC, in your Videos folder.").size(12.0).color(pal().muted));
            ui.add_space(8.0);
            let state = if snapshot { clips::State::default() } else { clips::state() };
            let mut page = lock(&PAGE);
            let page = page.get_or_insert_with(Page::default);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let c = if self.snapshot.is_some() { &mut demo } else { &mut cfg.clips };
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, "Record clips", "Off records nothing at all. On records only while a game is the window in front", &mut c.enabled);
                    if !c.enabled {
                        return;
                    }
                    let (text, col) = match (&state.trouble, state.doing) {
                        (Some(why), _) => (why.clone(), pal().danger),
                        (_, Doing::Recording) if state.long_since.is_some() => (tf!("Recording {} in full: {} so far.", state.game.as_deref().unwrap_or("the game"), join::clock(state.long_since.map_or(0, |t| t.elapsed().as_secs() as i64 * clips::video::SECOND))), pal().face_y),
                        (_, Doing::Recording) => (tf!("Recording {}. A clip saved now would hold the last {:.0} seconds.", state.game.as_deref().unwrap_or("the game"), state.ready), pal().teal),
                        (_, Doing::Paused) => (tf!("{} is running but isn't in front, so nothing is being recorded.", state.game.as_deref().unwrap_or("A game")), pal().muted),
                        (_, Doing::NoGame) | (_, Doing::Off) => ("Waiting for a game to start.".to_string(), pal().muted),
                    };
                    ui.label(rt(text).size(12.0).color(col));
                    ui.add_space(8.0);
                    setting_row(ui, "Save a clip", "A key or controller button that saves the last stretch of the game. During a recording in full it also saves that moment as a clip of its own", |ui| App::hotkey_chip(ui, egui::Id::new("clip-key-save"), &mut c.save_key));
                    setting_row(ui, "Record in full", "A key that starts a recording of everything from then on, and ends it", |ui| App::hotkey_chip(ui, egui::Id::new("clip-key-long"), &mut c.record_key));
                    toggle_row(ui, "Save a clip when I score", "When your side of the score goes up, the moment is saved a few seconds later. It uses the score Padloom already reads for Discord: from the game itself, or off the screen", &mut c.on_score);
                    setting_row(ui, "Clip length", "How much of the game a clip holds", |ui| {
                        segmented(ui, &mut c.seconds, &[(120, "2 min"), (60, "1 min"), (30, "30 s"), (15, "15 s")]);
                    });
                    setting_row(ui, "Size", "Smaller clips are lighter on the PC and on disk", |ui| {
                        segmented(ui, &mut c.max_height, &[(0, "Screen"), (1440, "1440p"), (1080, "1080p"), (720, "720p")]);
                    });
                    setting_row(ui, "Frames a second", "", |ui| {
                        segmented(ui, &mut c.fps, &[(60, "60"), (30, "30")]);
                    });
                    setting_row(ui, "Quality", "Higher looks better and makes bigger files", |ui| {
                        segmented(ui, &mut c.quality, &[(ClipQuality::High, "High"), (ClipQuality::Medium, "Medium"), (ClipQuality::Low, "Low")]);
                    });
                    toggle_row(ui, "Record the PC's sound", "Everything the PC plays: the game, and voice chat with it. Your own microphone is the switch below", &mut c.sound);
                    toggle_row(ui, "Record my microphone", "Your voice, as a second sound track in the clip, so a video editor can set its loudness apart from the game's or drop it. Players that play one track play the game's", &mut c.mic);
                    toggle_row(ui, "Play a sound when a clip is saved", "Windows' own notification sound", &mut c.beep);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let can = state.doing != Doing::Off && state.game.is_some() && !snapshot;
                        if ui.add_enabled(can, primary_button("Save a clip now")).clicked() {
                            clips::save();
                        }
                        if ui.add_enabled(can, ghost_button(if state.long_since.is_some() { "End the recording" } else { "Record in full" })).clicked() {
                            clips::toggle_long();
                        }
                        if let Some((path, when)) = &state.saved {
                            if when.elapsed() < Duration::from_secs(8) {
                                ui.label(rt(tf!("Saved {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).size(12.0).color(pal().teal));
                            }
                        }
                    });
                });
                ui.add_space(12.0);

                // The clips folder is read again when a clip is saved, and now and then besides.
                if !snapshot && page.listed.is_none_or(|(n, t)| n != state.changes || t.elapsed() > Duration::from_secs(3)) {
                    page.clips = clips::library();
                    page.listed = Some((state.changes, Instant::now()));
                    page.seen.retain(|p, _| page.clips.iter().any(|c| &c.path == p));
                    page.asked.retain(|p| page.clips.iter().any(|c| &c.path == p));
                }
                // Dev aid: PADLOOM_SNAPSHOT_PLAY opens a video in the player for a snapshot, and
                // waits for its first picture.
                if self.snapshot.is_some() && page.play.is_none() {
                    if let Ok(path) = std::env::var("PADLOOM_SNAPSHOT_PLAY") {
                        let mut play = open_player(ui.ctx(), Path::new(&path), true);
                        let began = Instant::now();
                        while play.player.length() == 0 && began.elapsed() < Duration::from_secs(4) {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        std::thread::sleep(Duration::from_millis(400));
                        play.from = play.player.length() / 4;
                        play.to = Some(play.player.length() * 3 / 4);
                        play.player.seek(play.player.length() / 2);
                        std::thread::sleep(Duration::from_millis(1200));
                        page.play = Some(play);
                    }
                }
                for (path, info, w, h, rgba) in lock(&MADE).drain(..) {
                    let tex = (w > 0).then(|| ui.ctx().load_texture(format!("clip:{}", path.display()), egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::LINEAR));
                    page.seen.insert(path, Seen { info, tex });
                }
                if let Some(done) = lock(&CUT_DONE).take() {
                    page.note = Some(match done {
                        Ok(p) => (tf!("Saved {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), false),
                        Err(e) => (tf!("The cut could not be saved: {e}"), true),
                    });
                    page.listed = None;
                }
                if let Some(done) = lock(&SMALL_DONE).take() {
                    page.note = Some(match done {
                        Ok((p, size, copied)) => {
                            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let size = megabytes(size);
                            match (size_fits(&p), copied) {
                                (true, true) => (tf!("Made {name} ({size}) and copied it: paste it into Discord"), false),
                                (true, false) => (tf!("Made {name} ({size})"), false),
                                (false, _) => (tf!("Made {name}, but at {size} it is still over Discord's 10 MB: the clip is too long to fit. Cut it shorter first"), true),
                            }
                        }
                        Err(e) => (tf!("The small copy could not be made: {e}"), true),
                    });
                    page.listed = None;
                }

                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        section_title(ui, "Your clips");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(ghost_button("Open the folder")).clicked() {
                                let _ = std::fs::create_dir_all(clips::folder());
                                crate::platform::open_folder(&clips::folder());
                            }
                            let total: u64 = page.clips.iter().map(|c| c.bytes).sum();
                            if !page.clips.is_empty() {
                                ui.label(rt(format!("{} clip{}, {}", page.clips.len(), if page.clips.len() == 1 { "" } else { "s" }, megabytes(total))).size(12.0).color(pal().faint));
                            }
                        });
                    });
                    if let Some((text, bad)) = &page.note {
                        ui.label(rt(text).size(12.0).color(if *bad { pal().danger } else { pal().teal }));
                    }
                    ui.add_space(6.0);
                    if let Some(at) = *lock(&SMALL_AT) {
                        ui.label(rt(tf!("Making a small copy: {:.0}%", at * 100.0)).size(12.0).color(pal().muted));
                        ui.ctx().request_repaint_after(Duration::from_millis(100));
                    }
                    if let Some(at) = *lock(&CUT_AT) {
                        ui.label(rt(tf!("Saving the stretch: {:.0}%", at * 100.0)).size(12.0).color(pal().muted));
                        ui.ctx().request_repaint_after(Duration::from_millis(100));
                    }
                    if let Some(play) = &mut page.play {
                        if player_panel(ui, play, &mut page.muted) {
                            page.play = None;
                        }
                        ui.add_space(10.0);
                    }
                    if page.clips.is_empty() {
                        ui.label(rt(if snapshot { "No clips yet." } else { "No clips yet. Switch clips on, play a game, and press your Save a clip key." }).color(pal().faint));
                        return;
                    }
                    picture_maker();
                    // As many across as fit, each at least 230 wide.
                    let gap = 12.0;
                    let across = ((ui.available_width() + gap) / (230.0 + gap)).floor().max(1.0) as usize;
                    let wide = ((ui.available_width() + gap) / across as f32 - gap).floor();
                    let clips_now = page.clips.clone();
                    for line in clips_now.chunks(across) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for clip in line {
                                ui.allocate_ui_with_layout(vec2(wide, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                    ui.set_width(wide);
                                    let (pic, resp) = ui.allocate_exact_size(vec2(wide, (wide * 9.0 / 16.0).round()), egui::Sense::click());
                                    let p = ui.painter_at(pic);
                                    p.rect_filled(pic, Rounding::same(8.0), pal().card_hi);
                                    match page.seen.get(&clip.path) {
                                        Some(Seen { tex: Some(tex), .. }) => {
                                            // The picture fills the frame, cut to fit rather than squeezed.
                                            let (tw, th) = (tex.size()[0] as f32, tex.size()[1] as f32);
                                            let want = pic.width() / pic.height();
                                            let uv = if tw / th > want { let k = want * th / tw; egui::Rect::from_min_max(egui::pos2(0.5 - k / 2.0, 0.0), egui::pos2(0.5 + k / 2.0, 1.0)) } else { let k = tw / th / want; egui::Rect::from_min_max(egui::pos2(0.0, 0.5 - k / 2.0), egui::pos2(1.0, 0.5 + k / 2.0)) };
                                            egui::Image::new(tex).uv(uv).rounding(Rounding::same(8.0)).paint_at(ui, pic);
                                        }
                                        Some(_) => {}
                                        None => {
                                            if !page.asked.contains(&clip.path) {
                                                page.asked.push(clip.path.clone());
                                                lock(&WANTED).push(clip.path.clone());
                                            }
                                            ui.ctx().request_repaint_after(Duration::from_millis(200));
                                        }
                                    }
                                    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                                    // A play mark over the picture, brighter under the pointer.
                                    let c = pic.center();
                                    p.circle_filled(c, 17.0, egui::Color32::from_black_alpha((110.0 + 90.0 * hover) as u8));
                                    p.add(egui::Shape::convex_polygon(vec![c + vec2(-5.0, -8.0), c + vec2(9.0, 0.0), c + vec2(-5.0, 8.0)], egui::Color32::WHITE, Stroke::NONE));
                                    if let Some(s) = page.seen.get(&clip.path).filter(|s| s.info.length > 0) {
                                        let text = join::clock(s.info.length);
                                        let tag = egui::Rect::from_min_size(pic.right_bottom() - vec2(44.0, 26.0), vec2(38.0, 20.0));
                                        p.rect_filled(tag, Rounding::same(5.0), egui::Color32::from_black_alpha(170));
                                        p.text(tag.center(), egui::Align2::CENTER_CENTER, ts(text), egui::FontId::new(11.5, semibold()), egui::Color32::WHITE);
                                    }
                                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Play it here, and cut it")).clicked() {
                                        page.play = Some(open_player(ui.ctx(), &clip.path, page.muted));
                                    }
                                    ui.add_space(4.0);
                                    if page.renaming.as_ref().is_some_and(|r| r.0 == clip.path) {
                                        let mut done = false;
                                        if let Some((_, name)) = &mut page.renaming {
                                            let r = ui.add(egui::TextEdit::singleline(name).desired_width(wide));
                                            done = r.lost_focus();
                                            if !r.has_focus() && !done {
                                                r.request_focus();
                                            }
                                        }
                                        if done {
                                            if let Some((from, name)) = page.renaming.take() {
                                                let name = clips::file_name(&name);
                                                if from.file_stem().is_some_and(|s| s.to_string_lossy() != name) {
                                                    let to = free_name(from.parent().unwrap_or(Path::new(".")), &name);
                                                    if std::fs::rename(&from, &to).is_err() {
                                                        page.note = Some(("That clip could not be renamed: it may be open in a player.".into(), true));
                                                    }
                                                    page.listed = None;
                                                }
                                            }
                                        }
                                    } else {
                                        ui.add(egui::Label::new(rt(&clip.name).family(semibold()).size(12.5)).truncate());
                                    }
                                    ui.add(egui::Label::new(rt(format!("{} · {}", megabytes(clip.bytes), ago(clip.modified))).size(11.5).color(pal().faint)).truncate());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                        if ui.add(ghost_button("Cut")).on_hover_text(tx("Play it here and keep just part of it, as a new clip")).clicked() {
                                            page.play = Some(open_player(ui.ctx(), &clip.path, page.muted));
                                        }
                                        if ui.add(ghost_button("Rename")).clicked() {
                                            close_player(page, &clip.path);
                                            page.renaming = Some((clip.path.clone(), clip.name.clone()));
                                        }
                                        ui.menu_button(rt("Share  ▾").color(pal().text), |ui| {
                                            ui.set_min_width(250.0);
                                            if ui.button(tx("Copy the clip")).on_hover_text(tx("Puts the clip on the clipboard, to paste into a chat or a folder")).clicked() {
                                                page.note = Some(if crate::platform::copy_file(&clip.path) { (tf!("Copied {}: paste it where you want it", clip.name), false) } else { ("The clip could not be copied.".into(), true) });
                                                ui.close_menu();
                                            }
                                            let busy = lock(&SMALL_AT).is_some();
                                            let small = clip.bytes <= DISCORD_BYTES;
                                            if ui.add_enabled(!busy && !small, egui::Button::new(tx("Shrink for Discord and copy"))).on_hover_text(tx("Makes a copy under 10 MB, the most Discord takes without Nitro, and puts it on the clipboard. Your clip is kept as it is")).on_disabled_hover_text(tx(if small { "This clip is already small enough for Discord" } else { "A small copy is being made" })).clicked() {
                                                make_small(&clip.path);
                                                ui.close_menu();
                                            }
                                        });
                                        if ui.add(ghost_button("Show")).on_hover_text(tx("Show it in its folder")).clicked() {
                                            clips::reveal(&clip.path);
                                        }
                                        if ui.add(ghost_button("Delete")).on_hover_text(tx("Moves it to the Recycle Bin")).clicked() {
                                            close_player(page, &clip.path);
                                            if !clips::bin(&clip.path) {
                                                page.note = Some(("That clip could not be deleted: it may be open in a player.".into(), true));
                                            }
                                            page.listed = None;
                                        }
                                    });
                                });
                            }
                        });
                        ui.add_space(14.0);
                    }
                });
                // While recording, the line saying so keeps up with the clock.
                if state.doing == Doing::Recording {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            });
        });
    }
}
