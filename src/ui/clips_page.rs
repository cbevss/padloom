//! The Clips page: the clips saved so far, the recorder that makes them, and, once a clip is
//! opened, its editor.

use super::{App, burn};
use super::clip_editor::{Ask, Editor, captions as speech};
use super::clip_icons::{self as art, Coat, Icon};
use super::theme::*;
use crate::clips::edit::{Edit, Spot};
use crate::clips::inputs::{self, Overlay};
use crate::clips::save::{self, How};
use crate::clips::captions::{self, Style};
use crate::clips::{self, Clip, Doing, State, join, notes, video::SECOND};
use crate::model::{ClipQuality, ClipsCfg, Config, KbmSize};
use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke, pos2, vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The biggest file Discord takes from someone without Nitro.
pub(super) const DISCORD_BYTES: u64 = 10_000_000;
/// A clip shorter than this holds a picture and nothing to play.
pub(super) const NOTHING: i64 = SECOND / 4;
/// The star's and the score's colours over a picture, which is dark in the light themes too.
const GOLD: Color32 = Color32::from_rgb(0xFF, 0xC8, 0x45);
const MINT: Color32 = Color32::from_rgb(0x2E, 0xE6, 0xC5);
/// How many pictures a clip shows as the pointer moves along it.
const PEEKS: usize = 14;

pub(super) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A clip as the library shows it.
#[derive(Clone)]
pub(super) struct Card {
    pub clip: Clip,
    pub about: notes::About,
    pub game: Option<String>,
    pub title: String,
    /// The day it was saved, as 2026-12-23, and the time, as 21:04.
    day: String,
    time: String,
}

impl Card {
    fn of(clip: Clip) -> Self {
        let about = notes::about(&clip.path);
        let game = notes::game_of(&clip.path, &about);
        let saved = clip.modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        Self { title: title_of(&clip.name), about, game, day: crate::tracker::local_day(saved), time: crate::tracker::local_time(saved), clip }
    }
}

impl Card {
    /// The day and month it was saved, in the chosen language.
    pub(super) fn saved(&self) -> String {
        crate::tracker::day_words(&self.day).1
    }
}

/// What a clip is called on the page: a name made of the game and the time is the game's.
pub(super) fn title_of(name: &str) -> String {
    match notes::split_name(name) {
        Some((game, when)) => format!("{game}{}", &name[name.find(when).map_or(name.len(), |i| i + when.len())..]),
        None => name.to_string(),
    }
}

/// A clip's picture and length, once they have been read from its file.
struct Seen {
    info: join::Info,
    tex: Option<egui::TextureHandle>,
}

/// Small pictures from along a clip, made in the background.
pub(super) struct Strip {
    made: Arc<Mutex<Vec<(usize, usize, usize, Vec<u8>)>>>,
    stop: Arc<AtomicBool>,
    hand: Option<JoinHandle<()>>,
    pics: Vec<Option<egui::TextureHandle>>,
}

impl Strip {
    pub(super) fn new(ctx: &egui::Context, path: &Path, count: usize, high: usize) -> Self {
        let (made, stop) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (to, halt, ctx, path) = (made.clone(), stop.clone(), ctx.clone(), path.to_path_buf());
        let hand = std::thread::Builder::new().name("padloom-clip-strip".into()).spawn(move || {
            let _ = clips::video::start_media();
            let _ = clips::read::strip(&path, count, high, |i, w, h, rgba| {
                lock(&to).push((i, w, h, rgba));
                ctx.request_repaint();
                !halt.load(Ordering::Relaxed)
            });
        });
        Self { made, stop, hand: hand.ok(), pics: vec![None; count] }
    }

    /// Takes in the pictures made since.
    pub(super) fn update(&mut self, ctx: &egui::Context) {
        for (i, w, h, rgba) in lock(&self.made).drain(..) {
            self.pics[i] = Some(ctx.load_texture("clip-strip", egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::LINEAR));
        }
    }

    /// The picture nearest to a place along the clip, 0 to 1.
    pub(super) fn near(&self, share: f32) -> Option<&egui::TextureHandle> {
        let i = ((share * self.pics.len() as f32) as usize).min(self.pics.len().saturating_sub(1));
        (0..self.pics.len()).find_map(|off| self.pics.get(i + off).and_then(|p| p.as_ref()).or_else(|| i.checked_sub(off).and_then(|i| self.pics[i].as_ref())))
    }

    pub(super) fn ready(&self) -> bool {
        self.hand.as_ref().is_none_or(|h| h.is_finished())
    }

    /// Lets go of the clip's file, and waits until it has.
    pub(super) fn close(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(hand) = self.hand.take() {
            let _ = hand.join();
        }
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Something being made of a clip in the background.
pub(super) struct Job {
    name: String,
    /// How far along it is, out of a thousand.
    at: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    done: Arc<Mutex<Option<Result<Option<u64>, String>>>>,
    out: PathBuf,
    /// Put it on the clipboard when it is done.
    copy: bool,
    most: Option<u64>,
}

impl Job {
    fn start(ctx: &egui::Context, out: PathBuf, copy: bool, most: Option<u64>, make: impl FnOnce(&Path, &(dyn Fn(f32) + Sync), &AtomicBool) -> Result<Option<u64>, String> + Send + 'static) -> Self {
        let job = Self { name: name_of(&out), at: Arc::default(), stop: Arc::default(), done: Arc::default(), out, copy, most };
        let (at, stop, done, out, ctx) = (job.at.clone(), job.stop.clone(), job.done.clone(), job.out.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("padloom-clip-save".into()).spawn(move || {
            let _ = clips::video::start_media();
            let told = |share: f32| at.store((share * 1000.0) as u32, Ordering::Relaxed);
            let made = make(&out, &told, &stop);
            *lock(&done) = Some(made);
            ctx.request_repaint();
        });
        job
    }

    /// Saves an edit as a new clip.
    pub(super) fn film(ctx: &egui::Context, mut edit: Edit, out: PathBuf, how: How, copy: bool) -> Self {
        // The overlay as it is now, wherever it is put on another clip meanwhile.
        edit.overlay = Some(edit.overlay());
        edit.captions = Some(edit.captions());
        inputs::forget(&out);
        // The new clip is of the same game, whatever it is called, and the moments marked in
        // the clips it is made of are in it too.
        let about: Vec<notes::About> = edit.clips.iter().map(|c| notes::about(&c.path)).collect();
        let game = edit.clips.first().and_then(|c| notes::game_of(&c.path, &about[0]));
        let mut marks = Vec::new();
        for (clip, c) in edit.clips.iter().enumerate() {
            for m in &about[clip].marks {
                let spot = Spot { clip, at: m.at };
                if edit.part_at(spot).is_some_and(|n| c.parts[n].keep) {
                    marks.push(notes::Mark { at: edit.when(spot), ..*m });
                }
            }
        }
        notes::change(&out, |a| (a.game, a.marks) = (game, marks));
        Self::start(ctx, out, copy, how.max_bytes, move |out, told, stop| save::save(&edit, out, &how, told, stop).map_err(|e| e.message()))
    }

    /// Saves the picture at a moment.
    pub(super) fn still(ctx: &egui::Context, edit: Edit, spot: Spot, out: PathBuf) -> Self {
        Self::start(ctx, out, false, None, move |out, _, _| save::still(&edit, spot, out).map(|_| Some(std::fs::metadata(out).map_or(0, |m| m.len()))))
    }
}

/// A line about what was just done, over the bottom of the page.
pub(super) struct Note {
    text: String,
    bad: bool,
    /// The file it is about.
    file: Option<PathBuf>,
    when: Instant,
}

impl Note {
    pub(super) fn good(text: impl Into<String>) -> Self {
        Self { text: text.into(), bad: false, file: None, when: Instant::now() }
    }

    pub(super) fn bad(text: impl Into<String>) -> Self {
        Self { bad: true, ..Self::good(text) }
    }

    pub(super) fn about(self, file: &Path) -> Self {
        Self { file: Some(file.to_path_buf()), ..self }
    }
}

#[derive(Clone, PartialEq, Default)]
enum Only {
    #[default]
    All,
    Starred,
    Game(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Sort {
    #[default]
    Newest,
    Oldest,
    Longest,
    Biggest,
}

impl Sort {
    const ALL: [(Sort, &'static str); 4] = [(Sort::Newest, "Newest first"), (Sort::Oldest, "Oldest first"), (Sort::Longest, "Longest first"), (Sort::Biggest, "Biggest first")];
}

/// What was asked of a clip through its buttons or its menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Open,
    Star,
    Rename,
    Copy,
    Small,
    Show,
    Outside,
    Delete,
}

#[derive(Default)]
struct Page {
    cards: Vec<Card>,
    listed: Option<(u64, Instant)>,
    seen: HashMap<PathBuf, Seen>,
    asked: HashSet<PathBuf>,
    renaming: Option<(PathBuf, String)>,
    find: String,
    only: Only,
    sort: Sort,
    settings: bool,
    /// The clip under the pointer, since when, and its pictures once it has stayed a moment.
    over: Option<(PathBuf, Instant)>,
    strip: Option<(PathBuf, Strip)>,
    editor: Option<Editor>,
    /// How loud clips play here, out of 100.
    loud: Option<u32>,
    job: Option<Job>,
    note: Option<Note>,
}

static PAGE: Mutex<Option<Page>> = Mutex::new(None);
/// Clips whose picture is wanted, and the pictures made: width, height, dots.
static WANTED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static MADE: Mutex<Vec<(PathBuf, join::Info, usize, usize, Vec<u8>)>> = Mutex::new(Vec::new());

/// Reads clips' lengths and pictures off the window's thread, one after another.
fn picture_maker(ctx: &egui::Context) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("padloom-clip-pictures".into()).spawn(move || {
            let _ = clips::video::start_media();
            loop {
                let next = lock(&WANTED).pop();
                let Some(path) = next else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let info = join::info(&path).unwrap_or_default();
                let mut pic = (0, 0, Vec::new());
                // One from a little way in says more than the very first.
                let _ = clips::read::strip(&path, 1, 288, |_, w, h, rgba| {
                    pic = (w, h, rgba);
                    false
                });
                lock(&MADE).push((path, info, pic.0, pic.1, pic.2));
                ctx.request_repaint();
            }
        });
    });
}

pub(super) fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1024.0) } else if mb >= 10.0 { format!("{mb:.0} MB") } else { format!("{mb:.1} MB") }
}

/// A new name beside `path` that nothing has yet: "name.mp4", "name 2.mp4"…
pub(super) fn free_name(dir: &Path, name: &str, kind: &str) -> PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{name}.{kind}") } else { format!("{name} {n}.{kind}") })).find(|p| !p.exists()).unwrap_or_else(|| dir.join(format!("{name}.{kind}")))
}

pub(super) fn stem(path: &Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub(super) fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Gives a clip another name. Something of Padloom's may be reading its picture just then, so
/// it is tried for a moment.
pub(super) fn rename(from: &Path, name: &str) -> Result<PathBuf, ()> {
    let name = clips::file_name(name);
    if stem(from) == name {
        return Ok(from.to_path_buf());
    }
    let to = free_name(from.parent().unwrap_or(Path::new(".")), &name, "mp4");
    // Its game is kept, now that the name may not say it.
    let game = notes::game_of(from, &notes::about(from));
    for _ in 0..8 {
        if std::fs::rename(from, &to).is_ok() {
            notes::moved(from, &to);
            inputs::forget(from);
            inputs::forget(&to);
            if game.is_some() {
                notes::change(&to, |a| a.game = game);
            }
            return Ok(to);
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Err(())
}

/// A choice shown as a pill, with how many clips it holds.
fn pill(ui: &mut egui::Ui, icon: Option<Icon>, name: &str, count: usize, on: bool) -> bool {
    let p = pal();
    let text = ui.painter().layout_no_wrap(ts(name), FontId::proportional(13.0), Color32::PLACEHOLDER);
    let many = ui.painter().layout_no_wrap(count.to_string(), FontId::new(12.5, figures()), Color32::PLACEHOLDER);
    let lead = if icon.is_some() { 20.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(lead + text.size().x + many.size().x + 34.0, 30.0), Sense::click());
    let warm = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
    let ink = if on { p.text } else { lerp_color(p.muted, p.text, warm) };
    ui.painter().rect(r, Rounding::same(15.0), if on { p.accent_dim } else { lerp_color(p.card, p.hover, warm) }, Stroke::new(1.0_f32, if on { p.accent } else { p.border }));
    if let Some(icon) = icon {
        icon.paint(ui.painter(), pos2(r.left() + 20.0, r.center().y), 13.0, ink);
    }
    let x = r.left() + 13.0 + lead;
    let wide = text.size().x;
    ui.painter().galley(pos2(x, r.center().y - text.size().y / 2.0), text, ink);
    ui.painter().galley(pos2(x + wide + 7.0, r.center().y - many.size().y / 2.0), many, if on { p.muted } else { p.faint });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, ts(name)));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The recorder: what it is doing, and its buttons.
fn recorder(ui: &mut egui::Ui, c: &mut ClipsCfg, state: &State, open: &mut bool, live: bool) {
    let p = pal();
    let game = state.game.clone();
    let (dot, head, line) = match (&state.trouble, state.doing) {
        _ if !c.enabled => (p.faint, "Clips are off".to_string(), "Switch them on and Padloom keeps the last stretch of your game, ready to save with one key".to_string()),
        (Some(why), _) => (p.danger, "Clips can't be recorded right now".to_string(), why.clone()),
        (_, Doing::Recording) => {
            let name = game.unwrap_or_else(|| ts("your game"));
            match state.long_since {
                Some(t) => (p.danger, tf!("Recording {name} in full"), tf!("{} so far", join::clock(t.elapsed().as_secs() as i64 * SECOND))),
                None => (p.danger, tf!("Recording {name}"), tf!("The last {:.0} seconds are ready to save", state.ready)),
            }
        }
        (_, Doing::Paused) => (p.face_y, tf!("{} is in the background", game.unwrap_or_else(|| ts("Your game"))), "Nothing is recorded until you go back to it".to_string()),
        _ => (p.teal, "Ready for your next game".to_string(), "Recording starts by itself when a game is in front".to_string()),
    };
    let recording = c.enabled && state.doing == Doing::Recording && state.trouble.is_none();
    egui::Frame::none().fill(p.card).stroke(Stroke::new(1.0_f32, if recording { lerp_color(p.border, p.danger, 0.45) } else { p.border })).rounding(Rounding::same(12.0)).inner_margin(egui::Margin::symmetric(16.0, 12.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.set_min_height(38.0);
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 38.0), Sense::hover());
            if recording {
                ui.painter().circle_filled(r.center(), 8.5, dot.gamma_multiply(0.22));
            }
            ui.painter().circle_filled(r.center(), 5.0, dot);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if art::button(ui, Icon::Gear, "", "Recording settings", if *open { Coat::Edged } else { Coat::Bare }, true).clicked() {
                    *open = !*open;
                }
                if !c.enabled {
                    if art::button(ui, Icon::Record, "Turn on clips", "", Coat::Main, true).clicked() {
                        c.enabled = true;
                    }
                } else {
                    let can = live && state.game.is_some() && state.trouble.is_none();
                    let long = state.long_since.is_some();
                    if art::button(ui, Icon::Clip, "Save clip", "Saves the last stretch of the game", Coat::Main, can).clicked() {
                        clips::save();
                    }
                    if art::button(ui, if long { Icon::Stop } else { Icon::Record }, if long { "End the recording" } else { "Record in full" }, "", Coat::Edged, can).clicked() {
                        clips::toggle_long();
                    }
                    if c.save_key.is_none() && ui.available_width() > 540.0 {
                        App::hotkey_chip(ui, egui::Id::new("clip-key-bar"), &mut c.save_key);
                        ui.label(rt("Key to save a clip").size(12.5).color(p.muted));
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_space(1.0);
                        ui.add(egui::Label::new(rt(head).size(14.5).family(semibold()).color(p.text)).truncate());
                        ui.add(egui::Label::new(rt(line).size(12.5).color(p.muted)).truncate());
                    });
                });
            });
        });
    });
}

/// How clips are recorded.
fn settings(ui: &mut egui::Ui, c: &mut ClipsCfg) {
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        toggle_row(ui, "Record clips", "Off records nothing at all. On records only while a game is the window in front", &mut c.enabled);
        setting_row(ui, "Save a clip", "A key or controller button that saves the last stretch of the game. During a recording in full it also saves that moment as a clip of its own", |ui| App::hotkey_chip(ui, egui::Id::new("clip-key-save"), &mut c.save_key));
        setting_row(ui, "Record in full", "A key that starts a recording of everything from then on, and ends it", |ui| App::hotkey_chip(ui, egui::Id::new("clip-key-long"), &mut c.record_key));
        toggle_row(ui, "Save a clip when I score", "When your side of the score goes up, the moment is saved a few seconds later. It uses the score Padloom already reads for Discord: from the game itself, or off the screen", &mut c.on_score);
        ui.add_space(6.0);
        section_title(ui, "Picture");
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
        ui.add_space(6.0);
        section_title(ui, "Sound");
        toggle_row(ui, "Record the PC's sound", "Everything the PC plays: the game, and voice chat with it. Your own microphone is the switch below", &mut c.sound);
        toggle_row(ui, "Record my microphone", "Your voice, as a sound track of its own, so the editor can set how loud it is apart from the game", &mut c.mic);
        toggle_row(ui, "Play a sound when a clip is saved", "Windows' own notification sound", &mut c.beep);
        ui.add_space(6.0);
        section_title(ui, "Captions");
        toggle_row(ui, "Auto captions", "What you say in the microphone, written over the clip when you open it in the editor. Change any word there and Padloom learns how you say it. It all happens on this PC", &mut c.captions);
        if c.captions {
            if !c.mic {
                ui.label(rt("Captions need your microphone: switch on “Record my microphone” above.").size(12.5).color(pal().muted));
            }
            setting_row(ui, "Speech model", "Accurate takes longer to write and understands more", |ui| speech::model_picks(ui, &mut c.caption_model));
            speech::model_box(ui, &mut c.caption_model);
        }
        ui.add_space(6.0);
        section_title(ui, "Controller overlay");
        toggle_row(ui, "Show what I press on clips", "Your controller, or your keyboard and mouse, over the clip. It is never on screen while you play: it shows in the editor, where you drag it anywhere, and in clips saved from there", &mut c.overlay);
        if c.overlay {
            setting_row(ui, "Keys it can show", "No other keys are kept. A bigger keyboard also keeps what you type in a game's chat, for anyone you send the clip to with the overlay on", |ui| {
                segmented(ui, &mut c.overlay_keys, &[(KbmSize::Complete, "Full size"), (KbmSize::Full, "Compact"), (KbmSize::Gaming, "Gaming")]);
            });
        }
    });
}

/// Whether a clip is one of those asked for.
fn wanted(card: &Card, only: &Only, find: &str) -> bool {
    let of = match only {
        Only::All => true,
        Only::Starred => card.about.star,
        Only::Game(g) => card.game.as_ref() == Some(g),
    };
    let text = format!("{} {}", card.clip.name, card.game.as_deref().unwrap_or_default()).to_lowercase();
    of && find.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

/// The page's name for a day: today, yesterday, or its weekday and date.
fn day_name(day: &str, now: i64) -> (String, String) {
    let (weekday, date) = crate::tracker::day_words(day);
    let name = if day == crate::tracker::local_day(now) { ts("Today") } else if day == crate::tracker::local_day(now - 86_400) { ts("Yesterday") } else { weekday };
    (name, date)
}

impl Page {
    fn list(&mut self) {
        self.cards = clips::library().into_iter().map(Card::of).collect();
        let there: HashSet<&PathBuf> = self.cards.iter().map(|c| &c.clip.path).collect();
        self.seen.retain(|p, _| there.contains(p));
        self.asked.retain(|p| there.contains(p));
        // A game whose last clip went can't stay picked.
        if matches!(&self.only, Only::Game(g) if !self.cards.iter().any(|c| c.game.as_ref() == Some(g))) {
            self.only = Only::All;
        }
    }

    /// Lets go of a clip's file, so it can be renamed or deleted.
    fn let_go(&mut self, path: &Path) {
        if let Some((_, strip)) = self.strip.take_if(|s| s.0 == path) {
            strip.close();
        }
        lock(&WANTED).retain(|p| p != path);
    }

    fn act(&mut self, ctx: &egui::Context, card: &Card, act: Act) {
        let path = &card.clip.path;
        match act {
            Act::Open => {
                self.strip = None;
                match Editor::open(ctx, path, card.title.clone(), self.loud.unwrap_or(80)) {
                    Ok(e) => self.editor = Some(e),
                    Err(why) => self.note = Some(Note::bad(tf!("That clip could not be opened: {why}"))),
                }
            }
            Act::Star => {
                notes::change(path, |a| a.star = !a.star);
                self.listed = None;
            }
            Act::Rename => self.renaming = Some((path.clone(), card.clip.name.clone())),
            Act::Copy => self.note = Some(if crate::platform::copy_file(path) { Note::good(tf!("Copied {}: paste it where you want it", card.title)) } else { Note::bad("The clip could not be copied") }),
            Act::Small => match join::info(path) {
                Ok(info) => {
                    let out = free_name(path.parent().unwrap_or(Path::new(".")), &format!("{} small", card.clip.name), "mp4");
                    self.job = Some(Job::film(ctx, Edit::new(path.clone(), info.length, (info.w, info.h)), out, How { side: 0, max_bytes: Some(DISCORD_BYTES) }, true));
                }
                Err(e) => self.note = Some(Note::bad(tf!("That clip could not be opened: {}", e.message()))),
            },
            Act::Show => clips::reveal(path),
            Act::Outside => crate::platform::open_folder(path),
            Act::Delete => {
                self.let_go(path);
                let gone = (0..8).any(|n| {
                    if n > 0 {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    clips::bin(path)
                });
                self.note = Some(if gone { Note::good(tf!("Moved {} to the Recycle Bin", card.title)) } else { Note::bad("That clip could not be deleted: it may be open in another app") });
                self.listed = None;
            }
        }
    }

    /// Hears what came of the clip being made.
    fn finish(&mut self) {
        let Some(done) = self.job.as_ref().and_then(|j| lock(&j.done).take()) else { return };
        let Some(job) = self.job.take() else { return };
        let name = &job.name;
        self.note = match done {
            Ok(None) => {
                notes::change(&job.out, |a| *a = Default::default());
                None
            }
            Ok(Some(bytes)) => {
                let size = megabytes(bytes);
                let over = job.most.is_some_and(|m| bytes > m);
                let copied = job.copy && !over && crate::platform::copy_file(&job.out);
                Some(if over {
                    Note::bad(tf!("Saved {name}, but at {size} it is still over 10 MB. Cut it shorter to make it fit"))
                } else if copied {
                    Note::good(tf!("Saved {name} ({size}) and copied it: paste it where you want it"))
                } else {
                    Note::good(tf!("Saved {name} ({size})"))
                }
                .about(&job.out))
            }
            Err(e) => {
                notes::change(&job.out, |a| *a = Default::default());
                Some(Note::bad(tf!("{name} could not be saved: {e}")))
            }
        };
        self.listed = None;
    }

    /// The line at the bottom: what is being made, or what was just done.
    fn snack(&mut self, ctx: &egui::Context, page: Rect) {
        if self.note.as_ref().is_some_and(|n| n.when.elapsed() > Duration::from_secs(if n.bad { 15 } else { 8 })) {
            self.note = None;
        }
        if self.job.is_none() && self.note.is_none() {
            return;
        }
        let p = pal();
        let mut close = false;
        let mut copy = None;
        egui::Area::new(egui::Id::new("clip-snack")).order(egui::Order::Foreground).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos2(page.center().x, page.bottom() - 18.0)).show(ctx, |ui| {
            let line = if self.job.is_none() && self.note.as_ref().is_some_and(|n| n.bad) { p.danger } else { p.hover_stroke };
            let shade = egui::Shadow { offset: vec2(0.0, 6.0), blur: 22.0, spread: 0.0, color: Color32::from_black_alpha(90) };
            egui::Frame::none().fill(p.raised).stroke(Stroke::new(1.0_f32, line)).shadow(shade).rounding(Rounding::same(11.0)).inner_margin(egui::Margin::symmetric(14.0, 9.0)).show(ui, |ui| {
                ui.set_max_width((page.width() - 80.0).max(240.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if let Some(job) = &self.job {
                        let share = job.at.load(Ordering::Relaxed) as f32 / 1000.0;
                        ui.add(egui::Label::new(rt(tf!("Saving {}", job.name)).size(13.0)).truncate());
                        let (r, _) = ui.allocate_exact_size(vec2(150.0, 6.0), Sense::hover());
                        ui.painter().rect_filled(r, Rounding::same(3.0), p.toggle_off);
                        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * share, r.height())), Rounding::same(3.0), p.accent);
                        ui.label(egui::RichText::new(format!("{:.0}%", share * 100.0)).size(13.0).family(figures()));
                        if art::button(ui, Icon::Cross, "Cancel", "", Coat::Bare, true).clicked() {
                            job.stop.store(true, Ordering::Relaxed);
                        }
                        ctx.request_repaint_after(Duration::from_millis(80));
                    } else if let Some(note) = &self.note {
                        ui.add(egui::Label::new(rt(&note.text).size(13.0).color(if note.bad { p.danger } else { p.text })).wrap());
                        if let Some(file) = &note.file {
                            if art::button(ui, Icon::Copy, "Copy", "", Coat::Bare, true).clicked() {
                                copy = Some(crate::platform::copy_file(file));
                            }
                            if art::button(ui, Icon::Folder, "Show", "Show it in its folder", Coat::Bare, true).clicked() {
                                clips::reveal(file);
                            }
                        }
                        close |= art::button(ui, Icon::Cross, "", "Close", Coat::Bare, true).clicked();
                        ctx.request_repaint_after(Duration::from_secs(1));
                    }
                });
            });
        });
        if close {
            self.note = None;
        }
        match copy {
            Some(true) => self.note = Some(Note::good("Copied: paste it where you want it")),
            Some(false) => self.note = Some(Note::bad("The clip could not be copied")),
            None => {}
        }
    }

    /// The buttons over the clips: what to look for, which game, and in which order.
    fn tools(&mut self, ui: &mut egui::Ui, shown: usize, bytes: u64) {
        let p = pal();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (r, _) = ui.allocate_exact_size(vec2((ui.available_width() * 0.34).clamp(180.0, 320.0), CTL_H), Sense::hover());
            ui.painter().rect(r, Rounding::same(8.0), p.inset, Stroke::new(1.0_f32, p.border));
            Icon::Search.paint(ui.painter(), pos2(r.left() + 17.0, r.center().y), 14.0, p.muted);
            let hint = egui::RichText::new(ts("Search your clips")).color(p.faint);
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left() + 30.0, r.top()), r.max - vec2(6.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
            inner.add(egui::TextEdit::singleline(&mut self.find).hint_text(hint).frame(false).desired_width(f32::INFINITY));
            egui::ComboBox::from_id_salt("clip-sort").width(140.0).selected_text(rt(Sort::ALL.iter().find(|s| s.0 == self.sort).map_or("", |s| s.1))).show_ui(ui, |ui| {
                for (sort, name) in Sort::ALL {
                    if ui.selectable_label(self.sort == sort, rt(name)).clicked() {
                        self.sort = sort;
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if art::button(ui, Icon::Folder, "", "Open the folder clips are kept in", Coat::Edged, true).clicked() {
                    let _ = std::fs::create_dir_all(clips::folder());
                    crate::platform::open_folder(&clips::folder());
                }
                let many = if shown == 1 { ts("1 clip") } else { tf!("{shown} clips") };
                ui.label(rt(many).size(13.0).color(p.muted));
                ui.label(egui::RichText::new(megabytes(bytes)).size(13.0).color(p.faint));
            });
        });
        ui.add_space(4.0);
        // The games there are clips of, the one with the most first.
        let mut games: Vec<(String, usize)> = Vec::new();
        for g in self.cards.iter().filter_map(|c| c.game.as_ref()) {
            match games.iter_mut().find(|x| x.0 == *g) {
                Some(x) => x.1 += 1,
                None => games.push((g.clone(), 1)),
            }
        }
        games.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let stars = self.cards.iter().filter(|c| c.about.star).count();
        if games.len() < 2 && stars == 0 && self.only == Only::All {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
            if pill(ui, None, "All clips", self.cards.len(), self.only == Only::All) {
                self.only = Only::All;
            }
            if pill(ui, Some(Icon::StarFull), "Starred", stars, self.only == Only::Starred) {
                self.only = Only::Starred;
            }
            for (game, count) in games {
                let on = self.only == Only::Game(game.clone());
                if pill(ui, None, &game, count, on) {
                    self.only = if on { Only::All } else { Only::Game(game) };
                }
            }
        });
        ui.add_space(4.0);
    }

    /// One clip: its picture, which plays through as the pointer moves along it, and its name.
    fn card(&mut self, ui: &mut egui::Ui, card: &Card, wide: f32) -> Option<Act> {
        let p = pal();
        let path = &card.clip.path;
        let mut act = None;
        let high = (wide * 9.0 / 16.0).round();
        let (all, _) = ui.allocate_exact_size(vec2(wide, high + 48.0), Sense::hover());
        if !ui.is_rect_visible(all) {
            return None;
        }
        let id = ui.id().with(("clip", path));
        let pic = Rect::from_min_size(all.min, vec2(wide, high));
        let resp = ui.interact(pic, id, Sense::click());
        let pointer = ui.ctx().pointer_hover_pos().filter(|at| pic.contains(*at) && resp.contains_pointer());
        let menu = id.with("menu");
        let active = pointer.is_some() || ui.memory(|m| m.is_popup_open(menu));
        let warm = ui.ctx().animate_bool_with_time(id, active, 0.12);
        let round = Rounding::same(10.0);
        let paint = ui.painter().clone();
        paint.rect_filled(pic, round, Color32::from_rgb(10, 11, 13));
        let seen = self.seen.get(path);
        let length = seen.map_or(0, |s| s.info.length);
        if seen.is_none() && self.asked.insert(path.clone()) {
            lock(&WANTED).push(path.clone());
        }
        // Resting on a clip gets its pictures; moving across them goes through it.
        if pointer.is_some() {
            match &self.over {
                Some((over, since)) if over == path => {
                    if since.elapsed() > Duration::from_millis(120) && length > NOTHING && self.strip.as_ref().is_none_or(|s| s.0 != *path) {
                        self.strip = Some((path.clone(), Strip::new(ui.ctx(), path, PEEKS, 220)));
                    }
                }
                _ => self.over = Some((path.clone(), Instant::now())),
            }
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
        let along = pointer.map(|at| ((at.x - pic.left()) / pic.width()).clamp(0.0, 1.0));
        let peek = along.and_then(|a| self.strip.as_ref().filter(|s| s.0 == *path).and_then(|s| s.1.near(a)));
        if let Some(tex) = peek.or(seen.and_then(|s| s.tex.as_ref())) {
            egui::Image::new(tex).uv(art::cover(tex.size_vec2(), pic.size())).rounding(round).paint_at(ui, pic);
        }
        // A darker foot, so what is written over the picture can be read on any of them.
        super::tracker_look::gradient(&paint, pic, 10.0, |_, y| Color32::from_black_alpha((150.0 * (y * 2.0 - 1.0).max(0.0)) as u8));
        let white = Color32::WHITE;
        if length > 0 {
            let empty = length <= NOTHING;
            let text = paint.layout_no_wrap(if empty { ts("One picture") } else { join::clock(length) }, FontId::new(12.5, semibold()), white);
            let tag = Rect::from_min_max(pic.max - text.size() - vec2(22.0, 14.0), pic.max - vec2(8.0, 8.0));
            paint.rect_filled(tag, Rounding::same(6.0), if empty { p.danger } else { Color32::from_black_alpha(170) });
            paint.galley(tag.center() - text.size() / 2.0, text, white);
        }
        let mut left = pic.left() + 10.0;
        for (on, icon, col) in [(card.about.star && !active, Icon::StarFull, GOLD), (card.about.edit.as_ref().is_some_and(|e| !e.untouched()), Icon::Pen, white), (card.about.marks.iter().any(|m| m.score), Icon::Goal, MINT)] {
            if on {
                let c = pos2(left + 9.0, pic.bottom() - 18.0);
                icon.paint(&paint, c, 14.0, col);
                left += 24.0;
            }
        }
        if warm > 0.0 {
            // How far along the picture shown is.
            if let Some(a) = along.filter(|_| length > NOTHING) {
                let bar = Rect::from_min_max(pos2(pic.left() + 8.0, pic.bottom() - 4.0), pos2(pic.right() - 8.0, pic.bottom() - 1.5));
                paint.rect_filled(bar, Rounding::same(1.0), white.gamma_multiply(0.25));
                paint.rect_filled(Rect::from_min_max(bar.min, pos2(bar.left() + bar.width() * a, bar.bottom())), Rounding::same(1.0), p.accent);
                for m in card.about.marks.iter().filter(|m| m.score) {
                    paint.circle_filled(pos2(bar.left() + bar.width() * (m.at as f32 / length as f32).clamp(0.0, 1.0), bar.center().y), 3.0, MINT);
                }
            }
            let c = pic.center();
            paint.circle_filled(c, 22.0, Color32::from_black_alpha((150.0 * warm) as u8));
            Icon::Play.paint(&paint, c, 20.0, white.gamma_multiply(warm));
        }
        paint.rect_stroke(pic, round, Stroke::new(1.0 + 0.6 * warm, lerp_color(p.border, p.accent, warm)));
        // The star and the menu, over the picture's corner.
        let round_button = |ui: &mut egui::Ui, n: usize, icon: Icon, tip: &str, col: Color32| {
            let r = Rect::from_center_size(pos2(pic.right() - 22.0 - 34.0 * n as f32, pic.top() + 22.0), vec2(28.0, 28.0));
            let b = ui.interact(r, id.with(("button", n)), Sense::click());
            ui.painter().circle_filled(r.center(), 14.0, Color32::from_black_alpha(if b.hovered() { 230 } else { 170 }));
            icon.paint(ui.painter(), r.center(), 14.0, col);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, ts(tip)));
            b.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx(tip))
        };
        if active {
            let dots = round_button(ui, 0, Icon::Dots, "More", white);
            if dots.clicked() {
                ui.memory_mut(|m| m.toggle_popup(menu));
            }
            let star = card.about.star;
            if round_button(ui, 1, if star { Icon::StarFull } else { Icon::Star }, if star { "Take the star off" } else { "Star it" }, if star { GOLD } else { white }).clicked() {
                act = Some(Act::Star);
            }
            egui::popup::popup_below_widget(ui, menu, &dots, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                act = act.or(self.menu(ui, card));
            });
        }
        let picked = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        picked.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &card.title));
        if picked.clicked() {
            act = act.or(Some(Act::Open));
        }
        picked.context_menu(|ui| {
            let a = self.menu(ui, card);
            if a.is_some() {
                ui.close_menu();
            }
            act = act.or(a);
        });
        // Its name, and what is known about it.
        let foot = Rect::from_min_max(pos2(all.left() + 2.0, pic.bottom() + 7.0), all.max);
        let mut under = ui.new_child(egui::UiBuilder::new().id_salt(id.with("foot")).max_rect(foot).layout(Layout::top_down(Align::Min)));
        let ui = &mut under;
        ui.spacing_mut().item_spacing.y = 1.0;
        if self.renaming.as_ref().is_some_and(|r| r.0 == *path) {
            let Some((_, name)) = &mut self.renaming else { return act };
            let r = ui.add(egui::TextEdit::singleline(name).margin(super::clip_editor::ROOM).desired_width(f32::INFINITY));
            if r.lost_focus() {
                let name = name.trim().to_string();
                let gone = ui.input(|i| i.key_pressed(egui::Key::Escape)) || name.is_empty();
                self.renaming = None;
                if !gone {
                    self.let_go(path);
                    if rename(path, &name).is_err() {
                        self.note = Some(Note::bad("That clip could not be renamed: it may be open in another app"));
                    }
                    self.listed = None;
                }
            } else if !r.has_focus() {
                r.request_focus();
            }
            return act;
        }
        ui.add(egui::Label::new(egui::RichText::new(&card.title).size(14.0).family(semibold()).color(p.text)).truncate());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let small = |t: &str, col| egui::RichText::new(t).size(12.5).color(col);
            ui.label(small(&card.time, p.muted));
            ui.label(small(&megabytes(card.clip.bytes), p.faint));
            if let Some(game) = card.game.as_ref().filter(|g| !card.title.starts_with(g.as_str())) {
                ui.add(egui::Label::new(small(game, p.faint)).truncate());
            }
        });
        act
    }

    fn menu(&self, ui: &mut egui::Ui, card: &Card) -> Option<Act> {
        ui.set_min_width(230.0);
        let mut act = None;
        let small = card.clip.bytes <= DISCORD_BYTES;
        let rows = [
            (Icon::Play, "Open in the editor", Act::Open, true),
            (Icon::Star, if card.about.star { "Take the star off" } else { "Star it" }, Act::Star, true),
            (Icon::Pen, "Rename", Act::Rename, true),
            (Icon::Copy, "Copy the clip", Act::Copy, true),
            (Icon::Send, if small { "Fits Discord as it is" } else { "Shrink for Discord and copy" }, Act::Small, !small && self.job.is_none()),
            (Icon::Folder, "Show in folder", Act::Show, true),
            (Icon::Clip, "Open in your video player", Act::Outside, true),
            (Icon::Bin, "Move to the Recycle Bin", Act::Delete, true),
        ];
        for (icon, name, what, can) in rows {
            if menu_row(ui, icon, name, can) {
                act = Some(what);
            }
        }
        act
    }
}

/// A row of a menu: a picture and a name.
pub(super) fn menu_row(ui: &mut egui::Ui, icon: Icon, name: &str, can: bool) -> bool {
    let p = pal();
    let text = ui.painter().layout_no_wrap(ts(name), FontId::proportional(13.0), Color32::PLACEHOLDER);
    let wide = ui.available_width().max(text.size().x + 44.0);
    let (r, resp) = ui.allocate_exact_size(vec2(wide, 28.0), if can { Sense::click() } else { Sense::hover() });
    if can && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(r, Rounding::same(6.0), p.hover);
    }
    let ink = if can { p.text } else { p.faint };
    icon.paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), 13.5, if can { p.muted } else { p.faint });
    ui.painter().galley(pos2(r.left() + 32.0, r.center().y - text.size().y / 2.0), text, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, can, ts(name)));
    resp.clicked()
}

/// What the page shows before there are any clips.
fn none_yet(ui: &mut egui::Ui, c: &ClipsCfg, all: bool) {
    let p = pal();
    ui.add_space(34.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(96.0, 60.0), Sense::hover());
        ui.painter().rect(r, Rounding::same(10.0), p.card, Stroke::new(1.0_f32, p.border));
        Icon::Play.paint(ui.painter(), r.center(), 22.0, p.faint);
        ui.add_space(12.0);
        let (head, line) = match (all, c.enabled && (c.save_key.is_some() || c.on_score), c.enabled) {
            (false, ..) => ("No clips match", "Try another word, or another game"),
            (_, true, _) => ("Your clips will show up here", "Play a game and press your key to save the last stretch of it"),
            (_, _, true) => ("Your clips will show up here", "Set a key to save clips with, then press it in a game when something good happens"),
            (_, _, false) => ("Your clips will show up here", "Turn on clips, play a game, and press your key to save the last stretch of it"),
        };
        ui.label(rt(head).size(16.0).family(semibold()));
        ui.label(rt(line).size(13.0).color(p.muted));
    });
}

impl App {
    pub(super) fn clips_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        // Dev aids: a snapshot shows made-up settings and no clips. PADLOOM_SNAPSHOT_CLIPS=folder
        // shows that folder's clips, and PADLOOM_SNAPSHOT_PLAY=file opens a clip in the editor.
        let bare = self.snapshot.is_some() && std::env::var("PADLOOM_SNAPSHOT_CLIPS").is_err();
        if self.snapshot.is_some() {
            notes::only_in_memory();
        }
        let mut demo = ClipsCfg { enabled: true, ..Default::default() };
        let mut page = lock(&PAGE);
        let page = page.get_or_insert_with(Page::default);
        let state = if self.snapshot.is_some() { State::default() } else { clips::state() };
        // The clips folder is read again when a clip is saved, and now and then besides.
        if !bare && page.listed.is_none_or(|(n, t)| n != state.changes || t.elapsed() > Duration::from_secs(3)) {
            page.list();
            page.listed = Some((state.changes, Instant::now()));
        }
        if self.snapshot.is_some() {
            page.pose(ctx);
        }
        for (path, info, w, h, rgba) in lock(&MADE).drain(..) {
            let tex = (w > 0).then(|| ctx.load_texture("clip-card", egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::LINEAR));
            page.seen.insert(path, Seen { info, tex });
        }
        if let Some((_, strip)) = &mut page.strip {
            strip.update(ctx);
        }
        page.finish();

        let shows = if self.snapshot.is_some() { &demo } else { &cfg.clips };
        inputs::set_usual(shows.overlay.then_some(shows.overlay_look));
        captions::set_usual(shows.captions.then_some(shows.caption_look));
        let model = shows.caption_model;
        burn::set_glow(cfg.overlay.glow.rgb().map(|[r, g, b]| egui::Color32::from_rgb(r, g, b)));
        if let Some(mut editor) = page.editor.take() {
            editor.model = model;
            let asked = editor.show(ctx, page.job.is_some(), &page.cards);
            page.loud = Some(editor.loud);
            // The next clip begins with the overlay where it was put on this one.
            if let Some(o) = editor.overlay_chosen() {
                let look = &mut if self.snapshot.is_some() { &mut demo } else { &mut cfg.clips }.overlay_look;
                *look = Overlay { on: true, ..o };
            }
            let shows = if self.snapshot.is_some() { &mut demo } else { &mut cfg.clips };
            if let Some(s) = editor.captions_chosen() {
                shows.caption_look = Style { on: true, ..s };
            }
            shows.caption_model = editor.model;
            let mut keep = true;
            match asked {
                Some(Ask::Close) => keep = false,
                Some(Ask::Make(job)) => page.job = Some(job),
                Some(Ask::Say(note)) => page.note = Some(note),
                Some(Ask::Relist) => page.listed = None,
                Some(Ask::Rename(name)) => {
                    let area = editor.area;
                    let (again, note) = editor.renamed(ctx, &name);
                    page.editor = again;
                    page.note = note.or(page.note.take());
                    page.listed = None;
                    page.snack(ctx, area);
                    return;
                }
                Some(Ask::Music) => {
                    if let Some(path) = crate::platform::open_music_dialog(self.hwnd.load(Ordering::Relaxed)) {
                        editor.set_music(path);
                    }
                }
                Some(Ask::Video) => {
                    if let Some(path) = crate::platform::open_video_dialog(self.hwnd.load(Ordering::Relaxed)) {
                        page.note = editor.add_clip(&path);
                    }
                }
                None => {}
            }
            let area = editor.area;
            if keep {
                page.editor = Some(editor);
            } else {
                editor.keep_edit();
                page.listed = None;
            }
            page.snack(ctx, area);
            return;
        }

        let snapshot = self.snapshot.is_some();
        let shown = egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            self.header(ui, "Clips", cfg);
            let c = if snapshot { &mut demo } else { &mut cfg.clips };
            recorder(ui, c, &state, &mut page.settings, !snapshot);
            ui.add_space(12.0);
            page_scroll(ui, |ui| {
                if page.settings {
                    settings(ui, c);
                    ui.add_space(14.0);
                }
                if page.cards.is_empty() {
                    none_yet(ui, c, true);
                    return;
                }
                picture_maker(ui.ctx());
                let mut cards: Vec<Card> = page.cards.iter().filter(|c| wanted(c, &page.only, &page.find)).cloned().collect();
                page.tools(ui, cards.len(), cards.iter().map(|c| c.clip.bytes).sum());
                if cards.is_empty() {
                    none_yet(ui, c, false);
                    return;
                }
                let long = |c: &Card| page.seen.get(&c.clip.path).map_or(0, |s| s.info.length);
                match page.sort {
                    Sort::Newest => {}
                    Sort::Oldest => cards.reverse(),
                    Sort::Longest => cards.sort_by_key(|c| std::cmp::Reverse(long(c))),
                    Sort::Biggest => cards.sort_by_key(|c| std::cmp::Reverse(c.clip.bytes)),
                }
                if page.sort == Sort::Longest {
                    // Their lengths have to be known for this, on screen or not.
                    let unread: Vec<PathBuf> = cards.iter().map(|c| &c.clip.path).filter(|p| !page.seen.contains_key(*p) && !page.asked.contains(*p)).cloned().collect();
                    page.asked.extend(unread.iter().cloned());
                    lock(&WANTED).extend(unread);
                }
                let by_day = matches!(page.sort, Sort::Newest | Sort::Oldest);
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                // As many across as fit, each at least 250 wide.
                let gap = 16.0;
                let across = ((ui.available_width() + gap) / (250.0 + gap)).floor().max(1.0) as usize;
                let wide = ((ui.available_width() + gap) / across as f32 - gap).floor();
                let mut asked = None;
                for group in cards.chunk_by(|a, b| !by_day || a.day == b.day) {
                    if by_day {
                        ui.add_space(8.0);
                        let (day, date) = day_name(&group[0].day, now);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(egui::RichText::new(day).size(18.0).family(display()).color(pal().text));
                            ui.label(egui::RichText::new(date).size(13.0).color(pal().muted));
                        });
                    }
                    ui.add_space(6.0);
                    for line in group.chunks(across) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for card in line {
                                if let Some(act) = page.card(ui, card, wide) {
                                    asked = Some((card.clone(), act));
                                }
                            }
                        });
                        ui.add_space(8.0);
                    }
                }
                ui.add_space(50.0);
                if let Some((card, act)) = asked {
                    page.act(ui.ctx(), &card, act);
                }
            });
        });
        page.snack(ctx, shown.response.rect);
        // While recording, the line saying so keeps up with the clock.
        if state.doing == Doing::Recording {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

impl Page {
    /// Gets the page ready for a picture of the app: PADLOOM_SNAPSHOT_POSE says what is open.
    fn pose(&mut self, ctx: &egui::Context) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let pose = std::env::var("PADLOOM_SNAPSHOT_POSE").unwrap_or_default();
            self.settings = pose == "settings";
            for (i, c) in self.cards.iter().enumerate() {
                notes::change(&c.clip.path, |a| {
                    a.star = i % 5 == 1;
                    if i % 3 == 0 {
                        a.marks = vec![notes::Mark { at: 3 * SECOND, score: true }, notes::Mark { at: 6 * SECOND, score: false }];
                    }
                });
            }
            self.list();
            if let Ok(path) = std::env::var("PADLOOM_SNAPSHOT_PLAY") {
                if let Ok(mut e) = Editor::open(ctx, Path::new(&path), title_of(&stem(Path::new(&path))), 0) {
                    e.pose(ctx, &pose);
                    self.editor = Some(e);
                }
                return;
            }
            // The pictures are waited for, for a while.
            picture_maker(ctx);
            for c in &self.cards {
                self.asked.insert(c.clip.path.clone());
                lock(&WANTED).push(c.clip.path.clone());
            }
            let began = Instant::now();
            while lock(&MADE).len() < self.cards.len() && began.elapsed() < Duration::from_secs(8) {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str) -> Card {
        Card::of(Clip { path: PathBuf::from(format!("C:/none/{name}.mp4")), name: name.into(), bytes: 1, modified: std::time::UNIX_EPOCH })
    }

    /// The whole way from the library to a clip playing, and to a new clip saved from it.
    #[test]
    fn a_clip_picked_plays_and_is_saved_again() {
        use crate::clips::save::tests::{reel, scratch};
        notes::only_in_memory();
        let ctx = egui::Context::default();
        super::super::theme::apply(&ctx);
        let path = scratch("Rocket League 2026-12-22 21.04.33.mp4");
        reel(&path, 240, 60, 1);
        notes::change(&path, |a| a.marks = vec![notes::Mark { at: SECOND, score: true }, notes::Mark { at: 3 * SECOND, score: true }]);
        let clip = Clip { path: path.clone(), name: stem(&path), bytes: 1, modified: std::time::UNIX_EPOCH };
        let mut page = Page { loud: Some(0), ..Page::default() };
        page.act(&ctx, &Card::of(clip), Act::Open);
        let mut e = page.editor.take().unwrap();
        // Drawn and left alone, it plays.
        let began = Instant::now();
        while e.playing_at() < 3 * SECOND / 2 {
            assert!(began.elapsed() < Duration::from_secs(40), "it doesn't play");
            let _ = ctx.run(egui::RawInput::default(), |ctx| assert!(e.show(ctx, false, &[]).is_none()));
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(e);
        // Its second half, as a clip of its own.
        let mut edit = Edit::new(path.clone(), 4 * SECOND, (320, 180));
        edit.trim(Spot { clip: 0, at: 2 * SECOND }, true);
        let out = scratch("the good half.mp4");
        page.job = Some(Job::film(&ctx, edit, out.clone(), How::default(), false));
        while page.job.is_some() {
            assert!(began.elapsed() < Duration::from_secs(90), "it is never saved");
            page.finish();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(page.note.is_some_and(|n| !n.bad));
        let made = join::info(&out).unwrap();
        assert!((made.length - 2 * SECOND).abs() < SECOND / 10, "{made:?}");
        // It is still known what game it is of, and where in it the score went up.
        let about = notes::about(&out);
        assert_eq!(notes::game_of(&out, &about).as_deref(), Some("Rocket League"));
        assert_eq!(about.marks.iter().map(|m| (m.at, m.score)).collect::<Vec<_>>(), [(SECOND, true)]);
    }

    #[test]
    fn clips_are_called_by_their_game() {
        assert_eq!(title_of("Rocket League 2026-12-22 21.04.33"), "Rocket League");
        assert_eq!(title_of("Rocket League 2026-12-22 21.04.33 edit 2"), "Rocket League edit 2");
        assert_eq!(title_of("the overtime goal"), "the overtime goal");
    }

    #[test]
    fn clips_are_found_by_word_and_game() {
        notes::only_in_memory();
        let c = card("Rocket League 2026-12-22 21.04.33");
        assert!(wanted(&c, &Only::All, "") && wanted(&c, &Only::All, "league rock") && !wanted(&c, &Only::All, "siege"));
        assert!(wanted(&c, &Only::Game("Rocket League".into()), "") && !wanted(&c, &Only::Game("Apex".into()), "") && !wanted(&c, &Only::Starred, ""));
    }
}
