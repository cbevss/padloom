//! A clip's editor: the picture, the clip laid out along a line with its sound under it, and
//! what can be done to it. Nothing here touches the clip's file: what is done is an edit (see
//! `clips::edit`) that is played as it stands and saved as a new clip.

pub(super) mod captions;

use super::clip_icons::{self as art, Coat, Icon, picks, slide, slide_row};
use super::clips_page::{Card, DISCORD_BYTES, Job, NOTHING, Note, Strip, free_name, megabytes, name_of, rename, stem, title_of};
use super::theme::*;
use super::burn;
use crate::clips::hear::Model;
use crate::clips::inputs::{self, Device, Overlay};
use crate::clips::tag::Voice;
use crate::model::KbmSize;
use crate::clips::edit::{Dress, Edit, Fill, History, Look, Music, SHORTEST, SPEEDS, Shape, Spot, Words};
use crate::clips::play::{self, Player, clock};
use crate::clips::save::{self, How};
use crate::clips::sound::Sound;
use crate::clips::{self, join, look, notes, video::SECOND};
use eframe::egui::{self, Align, Align2, Color32, CursorIcon, FontId, Key, Layout, Pos2, Rect, Rounding, Sense, Stroke, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Round about one picture of a clip: what is shown last is a picture before the end.
const PICTURE: i64 = SECOND / 60;
/// How often an edit being made is remembered.
const KEEP_EVERY: Duration = Duration::from_secs(2);
const STAGE: Color32 = Color32::from_rgb(6, 7, 9);
/// The room round what is typed.
pub(super) const ROOM: egui::Margin = egui::Margin { left: 9.0, right: 9.0, top: 6.0, bottom: 6.0 };

/// What the editor wants of the page it is on.
pub(super) enum Ask {
    Close,
    Make(Job),
    Say(Note),
    Relist,
    Rename(String),
    /// A file is to be picked.
    Music,
    Video,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Frame,
    Look,
    Words,
    Captions,
    Sound,
    Overlay,
    Clips,
}

/// What is being dragged along the timeline.
#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Head,
    /// The beginning or the end of a kept stretch. `off` is where on it the pointer took hold.
    Edge { clip: usize, stretch: usize, start: bool, off: f32, press: f32, moved: bool },
    /// Words: all of them, their beginning or their end.
    Words { n: usize, end: Option<bool>, off: i64 },
    /// It has come to its end; nothing more until the button is let go.
    Done,
}

/// What is being dragged on the picture.
#[derive(Clone, Copy, PartialEq)]
enum Hold {
    View,
    Words(egui::Vec2),
    /// The words' corner: how big they were and how far from their middle it was taken.
    Size(f32, f32),
    /// The overlay, and its corner in the same way.
    Overlay(egui::Vec2),
    Grow(f32, f32),
    /// And the captions.
    Captions(egui::Vec2),
    Swell(f32, f32),
}

struct Export {
    name: String,
    how: How,
    /// How big it will be, worked out again when something changes.
    guess: Option<(Edit, How, u64)>,
    fresh: bool,
}

pub(super) struct Editor {
    path: PathBuf,
    title: String,
    star: bool,
    player: Player,
    tex: Option<egui::TextureHandle>,
    hist: History,
    /// The edit as last remembered, and when.
    kept: (Edit, Instant),
    strips: Vec<(PathBuf, Strip)>,
    sounds: Vec<(PathBuf, Arc<Sound>)>,
    marks: Vec<(PathBuf, Vec<notes::Mark>)>,
    tab: Tab,
    /// How much closer than all of it the timeline is, and how far along it is moved.
    zoom: f32,
    scroll: f32,
    grab: Option<Grab>,
    hold: Option<Hold>,
    /// The moment asked for, shown until the player gets there.
    want: Option<(Spot, Instant)>,
    word: Option<usize>,
    captions: captions::Captions,
    /// The speech model captions are written with.
    pub(super) model: Model,
    /// It stands still for a picture of the app.
    posed: bool,
    export: Option<Export>,
    renaming: Option<String>,
    find: String,
    /// Something was being typed when the last frame ended. Escape leaves a box before anything
    /// here is asked, and would close the editor with it.
    typing: bool,
    /// It was playing when the playhead was taken hold of, and goes on when it is let go.
    resume: bool,
    pub(super) loud: u32,
    quiet: bool,
    pub(super) area: Rect,
}

/// Where the clips are along the timeline.
struct Line {
    left: f32,
    /// How wide a ten-millionth of a second is.
    px: f64,
    lengths: Vec<i64>,
}

/// The room between two clips.
const GAP: f32 = 10.0;

impl Line {
    fn x(&self, clip: usize, at: i64) -> f32 {
        let before: i64 = self.lengths[..clip].iter().sum();
        self.left + ((before + at) as f64 * self.px) as f32 + GAP * clip as f32
    }

    /// The moment in one clip that is at `x`, within the clip.
    fn at(&self, clip: usize, x: f32) -> i64 {
        (((x - self.x(clip, 0)) as f64 / self.px) as i64).clamp(0, self.lengths[clip])
    }

    fn spot(&self, x: f32) -> Spot {
        let clip = (0..self.lengths.len()).find(|c| x < self.x(*c, self.lengths[*c]) + GAP / 2.0).unwrap_or(self.lengths.len() - 1);
        Spot { clip, at: self.at(clip, x) }
    }
}

/// How far apart the marks along the ruler are, for this many dots a second.
fn ruler_step(per_second: f32) -> i64 {
    const STEPS: [f32; 13] = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0];
    (STEPS.iter().find(|s| **s * per_second >= 62.0).unwrap_or(&1200.0) * SECOND as f32) as i64
}

fn speed_name(speed: f32) -> String {
    format!("{speed}x")
}

fn inside(ui: &mut egui::Ui, r: Rect, layout: Layout) -> egui::Ui {
    ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout))
}

/// What can be done from the keyboard.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Do {
    Play,
    Split,
    Out,
    Start,
    End,
    Words,
    Undo,
    Redo,
    Picture,
}

impl Editor {
    pub(super) fn open(ctx: &egui::Context, path: &Path, title: String, loud: u32) -> Result<Self, String> {
        let _ = clips::video::start_media();
        let info = join::info(path).map_err(|e| e.message())?;
        let about = notes::about(path);
        // An edit left unfinished is gone on with, if its clips are still as they were.
        let edit = about.edit.filter(|e| e.fits() && e.clips.iter().any(|c| c.path == path && c.length == info.length)).unwrap_or_else(|| Edit::new(path.to_path_buf(), info.length, (info.w, info.h)));
        let c = ctx.clone();
        let player = Player::open(edit.clone(), loud, move || c.request_repaint());
        player.play();
        Ok(Self {
            path: path.to_path_buf(),
            title,
            star: about.star,
            player,
            tex: None,
            kept: (edit.clone(), Instant::now()),
            hist: History::new(edit),
            strips: Vec::new(),
            sounds: Vec::new(),
            marks: Vec::new(),
            tab: Tab::Frame,
            zoom: 1.0,
            scroll: 0.0,
            grab: None,
            hold: None,
            want: None,
            word: None,
            captions: Default::default(),
            model: Model::default(),
            posed: false,
            export: None,
            renaming: None,
            find: String::new(),
            typing: false,
            resume: false,
            loud,
            quiet: false,
            area: Rect::NOTHING,
        })
    }

    /// Remembers the edit with its clip, to go on with later.
    pub(super) fn keep_edit(&mut self) {
        let now = &self.hist.now;
        // Captions take a while to write, so they are kept even where nothing else was done.
        let worth = !now.untouched() || now.clips.iter().any(|c| c.said.is_some());
        notes::change(&self.path, |a| a.edit = worth.then(|| now.clone()));
        self.kept = (now.clone(), Instant::now());
    }

    /// Gives the clip another name: its files are let go of first, and it is opened again.
    pub(super) fn renamed(mut self, ctx: &egui::Context, name: &str) -> (Option<Self>, Option<Note>) {
        self.keep_edit();
        let (tab, loud) = (self.tab, self.loud);
        let spot = self.head();
        self.player.close();
        for (_, strip) in self.strips {
            strip.close();
        }
        drop(self.sounds);
        let (path, note) = match rename(&self.path, name) {
            Ok(path) => (path, None),
            Err(()) => (self.path, Some(Note::bad("That clip could not be renamed: it may be open in another app"))),
        };
        match Self::open(ctx, &path, title_of(&stem(&path)), loud) {
            Ok(e) => {
                e.player.pause();
                e.player.show(spot);
                (Some(Self { tab, ..e }), note)
            }
            Err(why) => (None, Some(Note::bad(tf!("That clip could not be opened: {why}")))),
        }
    }

    pub(super) fn set_music(&mut self, path: PathBuf) {
        self.hist.now.music = Some(Music { path, from: 0, loud: 0.5 });
        self.hist.settle(false);
    }

    /// Puts another clip after the ones there are.
    pub(super) fn add_clip(&mut self, path: &Path) -> Option<Note> {
        match join::info(path) {
            Ok(info) if info.length > NOTHING => {
                self.hist.now.add(path.to_path_buf(), info.length, (info.w, info.h));
                self.hist.settle(false);
                None
            }
            Ok(_) => Some(Note::bad("There is nothing to play in that clip")),
            Err(e) => Some(Note::bad(tf!("That clip could not be opened: {}", e.message()))),
        }
    }

    /// The moment on screen, for a test to follow.
    #[cfg(test)]
    pub(super) fn playing_at(&self) -> i64 {
        self.player.spot().at
    }

    /// The moment the editor is at.
    fn head(&self) -> Spot {
        self.want.map_or_else(|| self.player.spot(), |w| w.0)
    }

    fn go(&mut self, spot: Spot) {
        if self.want.is_none_or(|w| w.0 != spot) {
            self.player.show(spot);
            self.want = Some((spot, Instant::now()));
        }
    }

    /// Whether the picture can be moved about in its frame.
    fn movable(&self) -> bool {
        let edit = &self.hist.now;
        let Some(c) = edit.clips.get(self.head().clip) else { return false };
        let out = edit.canvas();
        let p = look::place(&edit.view, (c.size.0 as usize, c.size.1 as usize), (out.0 as usize, out.1 as usize));
        p.from[2] < c.size.0 as f32 - 1.0 || p.from[3] < c.size.1 as f32 - 1.0
    }

    /// What the sound tracks of a clip hold.
    fn voices(&self, clip: usize) -> &[Voice] {
        let path = self.hist.now.clips.get(clip).map(|c| &c.path);
        self.sounds.iter().find(|s| Some(&s.0) == path).map_or(&[], |s| &s.1.voices)
    }

    /// Whether any clip has a track with this on it.
    fn heard(&self, voice: Voice) -> bool {
        (0..self.hist.now.clips.len()).any(|c| self.voices(c).contains(&voice))
    }

    /// The overlay's settings as chosen here, for the next clip to begin with.
    pub(super) fn overlay_chosen(&self) -> Option<Overlay> {
        self.hist.now.overlay.filter(|_| self.hold.is_none())
    }

    /// The overlay, to be changed: from here on this clip has its own.
    fn overlay_mut(&mut self) -> &mut Overlay {
        let now = self.hist.now.overlay();
        self.hist.now.overlay.get_or_insert(now)
    }

    /// Takes in what the threads behind the page have made, and opens what is missing.
    fn update(&mut self, ctx: &egui::Context) {
        if let Some(f) = self.player.take_frame() {
            let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
            match &mut self.tex {
                Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("clip-player", img, egui::TextureOptions::LINEAR)),
            }
        }
        let edit = &self.hist.now;
        self.strips.retain(|s| edit.clips.iter().any(|c| c.path == s.0));
        self.sounds.retain(|s| edit.clips.iter().any(|c| c.path == s.0) || edit.music.as_ref().is_some_and(|m| m.path == s.0));
        for c in &edit.clips {
            if !self.strips.iter().any(|s| s.0 == c.path) {
                let count = ((c.length / SECOND) as usize).clamp(10, 60);
                self.strips.push((c.path.clone(), Strip::new(ctx, &c.path, count, 72)));
            }
            if !self.marks.iter().any(|m| m.0 == c.path) {
                self.marks.push((c.path.clone(), notes::about(&c.path).marks));
            }
        }
        for path in edit.clips.iter().map(|c| &c.path).chain(edit.music.iter().map(|m| &m.path)) {
            if !self.sounds.iter().any(|s| s.0 == *path) {
                self.sounds.push((path.clone(), Sound::of(path)));
            }
        }
        for (_, strip) in &mut self.strips {
            strip.update(ctx);
        }
        if self.sounds.iter().any(|s| !s.1.done()) {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        // What was asked for shows until the player is there.
        if self.grab.is_none() && self.want.is_some_and(|(spot, when)| self.player.spot() == spot || self.player.playing() || when.elapsed() > Duration::from_millis(700)) {
            self.want = None;
        }
        if self.head().clip >= edit.clips.len() {
            self.want = None;
            self.player.show(Spot::default());
        }
        if self.word.is_some_and(|n| n >= edit.words.len()) {
            self.word = None;
        }
    }

    fn act(&mut self, ctx: &egui::Context, what: Do) -> Option<Ask> {
        let head = self.head();
        match what {
            Do::Play => {
                if self.player.playing() { self.player.pause() } else { self.player.play() }
            }
            Do::Split => drop(self.hist.now.split(head)),
            Do::Out => {
                if let Some(part) = self.hist.now.part_at(head) {
                    let keep = self.hist.now.clips[head.clip].parts[part].keep;
                    if !self.hist.now.set_keep(head.clip, part, !keep) && keep {
                        return Some(Ask::Say(Note::bad("That is all there is left of the clip. Split it first, then take a part out")));
                    }
                }
            }
            Do::Start => drop(self.hist.now.trim(head, true)),
            // The picture showing is the last one kept.
            Do::End => drop(self.hist.now.trim(Spot { at: head.at + PICTURE, ..head }, false)),
            Do::Words => {
                let length = self.hist.now.clips[head.clip].length;
                let from = head.at.min(length - SECOND / 2).max(0);
                self.hist.now.words.push(Words { text: ts("Your text"), clip: head.clip, from, to: (from + 3 * SECOND).min(length), x: 0.5, y: 0.8, size: 0.09, colour: [255; 3], dress: Dress::Outline });
                self.word = Some(self.hist.now.words.len() - 1);
                self.tab = Tab::Words;
                self.player.pause();
            }
            Do::Undo => self.hist.undo(),
            Do::Redo => self.hist.redo(),
            Do::Picture => {
                let out = free_name(self.path.parent().unwrap_or(Path::new(".")), &format!("{} picture", stem(&self.path)), "png");
                return Some(Ask::Make(Job::still(ctx, self.hist.now.clone(), head, out)));
            }
        }
        None
    }

    /// What is pressed on the keyboard, when it isn't being typed into something.
    fn keys(&mut self, ctx: &egui::Context) -> Option<Ask> {
        if self.typing || ctx.memory(|m| m.focused().is_some() || m.any_popup_open()) || self.export.is_some() {
            return None;
        }
        let (what, by, jump, back) = ctx.input_mut(|i| {
            use egui::Modifiers as M;
            let mut press = |m: M, k: Key| i.consume_key(m, k);
            let what = if press(M::COMMAND | M::SHIFT, Key::Z) || press(M::COMMAND, Key::Y) {
                Some(Do::Redo)
            } else if press(M::COMMAND, Key::Z) {
                Some(Do::Undo)
            } else {
                [(Key::Space, Do::Play), (Key::S, Do::Split), (Key::Delete, Do::Out), (Key::Backspace, Do::Out), (Key::I, Do::Start), (Key::O, Do::End), (Key::T, Do::Words)].into_iter().find(|(k, _)| press(M::NONE, *k)).map(|k| k.1)
            };
            let long = press(M::SHIFT, Key::ArrowRight) as i64 - press(M::SHIFT, Key::ArrowLeft) as i64;
            let by = press(M::NONE, Key::ArrowRight) as i32 - press(M::NONE, Key::ArrowLeft) as i32;
            let jump = if press(M::NONE, Key::Home) { Some(None) } else if press(M::NONE, Key::End) { Some(Some(i64::MAX)) } else { (long != 0).then_some(Some(long)) };
            (what, by, jump, press(M::NONE, Key::Escape))
        });
        if by != 0 {
            self.want = None;
            self.player.step(by);
        }
        match jump {
            Some(None) => self.go(self.hist.now.spot(0)),
            Some(Some(by)) => self.along(by),
            None => {}
        }
        if back {
            return Some(Ask::Close);
        }
        what.and_then(|w| self.act(ctx, w))
    }

    /// Moves this many seconds on in the finished video; `i64::MAX` is to its end.
    fn along(&mut self, seconds: i64) {
        let edit = &self.hist.now;
        let to = if seconds == i64::MAX { i64::MAX } else { edit.when(self.head()) + seconds * SECOND };
        let spot = edit.spot(to.clamp(0, (edit.length() - PICTURE).max(0)));
        self.go(spot);
    }

    /// Draws the editor. Gives what it wants of the page.
    pub(super) fn show(&mut self, ctx: &egui::Context, busy: bool, cards: &[Card]) -> Option<Ask> {
        self.update(ctx);
        let mut ask = self.keys(ctx);
        ask = ask.or(self.listen(ctx));
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg)).show(ctx, |ui| {
            self.area = ui.max_rect();
            let all = self.area.shrink2(vec2(18.0, 12.0));
            let row = |top: f32, high: f32| Rect::from_min_size(pos2(all.left(), top), vec2(all.width(), high));
            let lanes = self.lanes();
            let line = row(all.bottom() - lanes, lanes);
            let tools = row(line.top() - 42.0, 36.0);
            let body = Rect::from_min_max(pos2(all.left(), all.top() + 46.0), pos2(all.right(), tools.top() - 6.0));
            let side_w = (all.width() * 0.3).clamp(236.0, 300.0);
            let side = Rect::from_min_max(pos2(body.right() - side_w, body.top()), body.max);
            let main = Rect::from_min_max(body.min, pos2(side.left() - 12.0, body.bottom()));
            let stage = Rect::from_min_max(main.min, pos2(main.right(), main.bottom() - 46.0));
            ask = ask.take().or(self.top(ui, row(all.top(), 38.0), busy));
            self.stage(ui, stage);
            ask = ask.take().or(self.transport(ui, Rect::from_min_max(pos2(main.left(), stage.bottom() + 6.0), main.max)));
            ask = ask.take().or(self.panel(ui, side, cards));
            ask = ask.take().or(self.tools(ui, tools, busy));
            self.timeline(ui, line);
            ask = ask.take().or(self.export_box(ui, all, busy));
        });
        self.typing = ctx.memory(|m| m.focused().is_some());
        // Being dragged or typed is one change, however long it takes.
        let doing = ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input();
        self.hist.settle(doing);
        self.player.set_edit(&self.hist.now);
        if !doing && self.hist.now != self.kept.0 {
            if self.kept.1.elapsed() > KEEP_EVERY {
                self.keep_edit();
            } else {
                ctx.request_repaint_after(KEEP_EVERY);
            }
        }
        ask
    }

    /// The clip's name, and the way out: back to the library, or saved.
    fn top(&mut self, ui: &mut egui::Ui, r: Rect, busy: bool) -> Option<Ask> {
        let mut ask = None;
        let mut ui = inside(ui, r, Layout::left_to_right(Align::Center));
        ui.spacing_mut().item_spacing.x = 6.0;
        if art::button(&mut ui, Icon::Back, "Clips", "", Coat::Bare, true).clicked() {
            ask = Some(Ask::Close);
        }
        ui.add_space(4.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if art::button(ui, Icon::Send, "Export", if busy { "Another clip is being saved" } else { "Save it as a new clip. This one stays as it is" }, Coat::Main, !busy).clicked() {
                self.export = match self.export {
                    Some(_) => None,
                    None => Some(Export { name: format!("{} edit", stem(&self.path)), how: How::default(), guess: None, fresh: true }),
                };
                self.player.pause();
            }
            if !self.hist.now.untouched() && art::button(ui, Icon::Undo, "Start over", "Puts the clip back to how it was recorded. Undo brings your edit back", Coat::Bare, true).clicked() {
                let c = self.hist.now.clips.iter().find(|c| c.path == self.path).unwrap_or(&self.hist.now.clips[0]).clone();
                self.hist.now = Edit::new(c.path, c.length, c.size);
                // What was said stays said; its captions have a button of their own to begin again.
                self.hist.now.clips[0].said = c.said;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some(name) = &mut self.renaming {
                    let e = ui.add(egui::TextEdit::singleline(name).margin(ROOM).desired_width(ui.available_width().min(420.0)));
                    if e.lost_focus() {
                        let gone = ui.input(|i| i.key_pressed(Key::Escape)) || name.trim().is_empty() || *name == stem(&self.path);
                        let name = self.renaming.take().unwrap_or_default();
                        if !gone {
                            ask = Some(Ask::Rename(name.trim().to_string()));
                        }
                    } else if !e.has_focus() {
                        e.request_focus();
                    }
                    return;
                }
                let room = (ui.available_width() - 84.0).max(60.0);
                let job = egui::WidgetText::from(egui::RichText::new(&self.title).size(20.0).family(display()).color(pal().text)).into_galley(ui, Some(egui::TextWrapMode::Truncate), room, egui::TextStyle::Heading);
                let (n, _) = ui.allocate_exact_size(vec2(job.size().x, 32.0), Sense::hover());
                ui.painter().galley(pos2(n.left(), n.center().y - job.size().y / 2.0), job, pal().text);
                if art::button(ui, Icon::Pen, "", "Rename", Coat::Bare, true).clicked() {
                    self.renaming = Some(stem(&self.path));
                }
                let r = art::button(ui, if self.star { Icon::StarFull } else { Icon::Star }, "", if self.star { "Take the star off" } else { "Star it" }, Coat::Bare, true);
                if self.star {
                    Icon::StarFull.paint(ui.painter(), r.rect.center(), 15.0, pal().face_y);
                }
                if r.clicked() {
                    self.star = !self.star;
                    let star = self.star;
                    notes::change(&self.path, |a| a.star = star);
                    ask = Some(Ask::Relist);
                }
            });
        });
        ask
    }

    /// The picture as it will be saved. Words on it, and the picture in its frame, are dragged.
    fn stage(&mut self, ui: &mut egui::Ui, r: Rect) {
        let p = pal();
        let paint = ui.painter_at(r);
        paint.rect_filled(r, Rounding::same(10.0), STAGE);
        let (w, h) = self.hist.now.canvas();
        let shape = w as f32 / h as f32;
        let room = r.shrink(2.0);
        let size = if room.width() / room.height() > shape { vec2(room.height() * shape, room.height()) } else { vec2(room.width(), room.width() / shape) };
        let pic = Rect::from_center_size(room.center(), size);
        let dots = ui.ctx().pixels_per_point();
        self.player.set_room((pic.width() * dots).clamp(64.0, 1600.0) as usize, (pic.height() * dots).clamp(64.0, 1600.0) as usize);
        match (&self.tex, self.player.trouble()) {
            (_, Some(why)) => {
                paint.text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, ts("This clip can't be played"), FontId::new(16.0, semibold()), Color32::WHITE);
                paint.text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, why, FontId::proportional(12.5), Color32::from_gray(170));
            }
            (Some(tex), None) => {
                egui::Image::new(tex).rounding(Rounding::same(6.0)).paint_at(ui, pic);
            }
            (None, None) => {
                paint.text(r.center(), Align2::CENTER_CENTER, ts("Opening the clip…"), FontId::proportional(13.0), Color32::from_gray(150));
            }
        }
        if self.hist.now.clips.len() == 1 && self.hist.now.clips[0].length <= NOTHING {
            let text = ui.painter().layout(ts("This clip holds a single picture: it was saved the moment recording began. Padloom now waits until there are a few seconds to save."), FontId::proportional(13.0), Color32::WHITE, (r.width() - 60.0).max(120.0));
            let back = Rect::from_center_size(pos2(r.center().x, r.bottom() - 18.0 - text.size().y / 2.0), text.size() + vec2(24.0, 14.0));
            paint.rect_filled(back, Rounding::same(8.0), Color32::from_black_alpha(215));
            paint.galley(back.center() - text.size() / 2.0, text, Color32::WHITE);
        }
        let head = self.head();
        let on_show: Vec<(usize, Rect)> = self.hist.now.words.iter().enumerate().filter(|(_, w)| w.clip == head.clip && (w.from..w.to).contains(&head.at)).map(|(n, w)| {
            let (wide, high) = look::words_size(w, pic.width(), pic.height());
            (n, Rect::from_center_size(pic.min + vec2(w.x * pic.width(), w.y * pic.height()), vec2(wide, high)))
        }).collect();
        // Where the overlay is, if it shows just now.
        let overlay = play::held(&self.hist.now, head).map(|(held, o)| {
            let [left, top, wide, high] = burn::place(&o, held.kbm, w as f32, h as f32);
            let k = pic.width() / w as f32;
            (held.kbm, Rect::from_min_size(pic.min + vec2(left, top) * k, vec2(wide, high) * k))
        });
        // And the caption.
        let style = self.hist.now.captions();
        let caption = self.hist.now.caption(head).filter(|_| style.on).map(|(line, word)| {
            let (words, _) = crate::clips::captions::drawn(line, word, &style);
            let (wide, high) = look::words_size(&words, pic.width(), pic.height());
            Rect::from_center_size(pic.min + vec2(style.x * pic.width(), style.y * pic.height()), vec2(wide, high))
        });
        let resp = ui.interact(r, ui.id().with("clip-stage"), Sense::click_and_drag());
        let on_caption = |at: Pos2| caption.filter(|b| b.contains(at));
        let swollen = caption.filter(|_| self.tab == Tab::Captions);
        let swell = |at: Pos2| swollen.filter(|b| b.right_bottom().distance(at) < 12.0);
        let on_overlay = |at: Pos2| overlay.filter(|o| o.1.contains(at));
        let grip = if self.tab == Tab::Overlay { overlay } else { None };
        let grip = |at: Pos2| grip.filter(|o| o.1.right_bottom().distance(at) < 12.0);
        let under = |at: Pos2| on_show.iter().rev().find(|(_, b)| b.contains(at)).copied();
        let chosen = self.word;
        let corner = |at: Pos2| on_show.iter().find(|(n, b)| Some(*n) == chosen && b.right_bottom().distance(at) < 12.0).copied();
        let movable = self.movable();
        if resp.drag_started() {
            let at = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
            self.hold = if let Some((n, b)) = corner(at) {
                Some(Hold::Size(self.hist.now.words[n].size, b.center().distance(at).max(4.0)))
            } else if let Some((n, b)) = under(at) {
                self.word = Some(n);
                self.tab = Tab::Words;
                Some(Hold::Words(at - b.center()))
            } else if let Some(b) = swell(at) {
                Some(Hold::Swell(style.size, b.center().distance(at).max(4.0)))
            } else if let Some(b) = on_caption(at) {
                self.tab = Tab::Captions;
                Some(Hold::Captions(at - b.center()))
            } else if let Some((_, b)) = grip(at) {
                Some(Hold::Grow(self.hist.now.overlay().size, b.center().distance(at).max(4.0)))
            } else if let Some((_, b)) = on_overlay(at) {
                self.tab = Tab::Overlay;
                Some(Hold::Overlay(at - b.center()))
            } else {
                movable.then_some(Hold::View)
            };
            if matches!(self.hold, Some(Hold::Words(_) | Hold::Size(..) | Hold::Overlay(_) | Hold::Grow(..) | Hold::Captions(_) | Hold::Swell(..))) {
                self.player.pause();
            }
        }
        let mut guide = (false, false);
        if let (Some(hold), Some(at)) = (self.hold, resp.interact_pointer_pos().filter(|_| resp.dragged())) {
            match hold {
                Hold::View => {
                    let c = self.hist.now.clips[head.clip].size;
                    let place = look::place(&self.hist.now.view, (c.0 as usize, c.1 as usize), (w as usize, h as usize));
                    let (sw, sh) = (place.from[2] / c.0 as f32, place.from[3] / c.1 as f32);
                    let d = resp.drag_delta();
                    let v = &mut self.hist.now.view;
                    // It never moves further than its edges.
                    v.x = (v.x - d.x / (pic.width() * place.to[2] as f32 / w as f32) * sw).clamp(sw / 2.0, 1.0 - sw / 2.0);
                    v.y = (v.y - d.y / (pic.height() * place.to[3] as f32 / h as f32) * sh).clamp(sh / 2.0, 1.0 - sh / 2.0);
                }
                Hold::Words(off) => {
                    if let Some(w) = self.word.and_then(|n| self.hist.now.words.get_mut(n)) {
                        let to = (at - off - pic.min) / pic.size();
                        // Close to the middle, they fall into it.
                        guide = ((to.x - 0.5).abs() < 0.012, (to.y - 0.5).abs() < 0.015);
                        w.x = if guide.0 { 0.5 } else { to.x.clamp(0.0, 1.0) };
                        w.y = if guide.1 { 0.5 } else { to.y.clamp(0.0, 1.0) };
                    }
                }
                Hold::Size(was, from) => {
                    if let (Some(w), Some((_, b))) = (self.word.and_then(|n| self.hist.now.words.get_mut(n)), on_show.iter().find(|b| Some(b.0) == self.word)) {
                        w.size = (was * b.center().distance(at) / from).clamp(0.03, 0.4);
                    }
                }
                Hold::Captions(off) => {
                    let to = (at - off - pic.min) / pic.size();
                    guide = ((to.x - 0.5).abs() < 0.012, (to.y - 0.5).abs() < 0.015);
                    let s = self.captions_mut();
                    s.x = if guide.0 { 0.5 } else { to.x.clamp(0.0, 1.0) };
                    s.y = if guide.1 { 0.5 } else { to.y.clamp(0.0, 1.0) };
                }
                Hold::Swell(was, from) => {
                    if let Some(b) = caption {
                        self.captions_mut().size = (was * b.center().distance(at) / from).clamp(0.03, 0.2);
                    }
                }
                Hold::Overlay(off) => {
                    let to = (at - off - pic.min) / pic.size();
                    guide = ((to.x - 0.5).abs() < 0.012, (to.y - 0.5).abs() < 0.015);
                    let kbm = overlay.is_some_and(|o| o.0);
                    let o = self.overlay_mut();
                    (o.x, o.y) = (if guide.0 { 0.5 } else { to.x }, if guide.1 { 0.5 } else { to.y });
                    // It stops at the edges, and comes away from them at once.
                    let [left, top, wide, high] = burn::place(o, kbm, w as f32, h as f32);
                    (o.x, o.y) = ((left + wide / 2.0) / w as f32, (top + high / 2.0) / h as f32);
                }
                Hold::Grow(was, from) => {
                    if let Some((_, b)) = overlay {
                        self.overlay_mut().size = (was * b.center().distance(at) / from).clamp(*inputs::SIZES.start(), *inputs::SIZES.end());
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.hold = None;
        }
        if resp.clicked() {
            match resp.interact_pointer_pos().and_then(under) {
                Some((n, _)) => {
                    self.word = Some(n);
                    self.tab = Tab::Words;
                    self.player.pause();
                }
                None if resp.interact_pointer_pos().and_then(on_caption).is_some() && self.tab != Tab::Captions => {
                    self.tab = Tab::Captions;
                    self.player.pause();
                }
                None if resp.interact_pointer_pos().and_then(on_overlay).is_some() && self.tab != Tab::Overlay => {
                    self.tab = Tab::Overlay;
                    self.player.pause();
                }
                None => drop(self.act(ui.ctx(), Do::Play)),
            }
        }
        for (on, line) in [(guide.0, [pic.center_top(), pic.center_bottom()]), (guide.1, [pic.left_center(), pic.right_center()])] {
            if on {
                paint.line_segment(line, Stroke::new(1.0_f32, p.accent));
            }
        }
        let over = resp.hover_pos();
        for (n, b) in &on_show {
            let picked = Some(*n) == self.word && self.tab == Tab::Words && !self.player.playing();
            if picked || over.is_some_and(|at| b.contains(at)) {
                paint.rect_stroke(*b, Rounding::same(4.0), Stroke::new(1.5_f32, if picked { p.accent } else { Color32::from_white_alpha(140) }));
            }
            if picked {
                paint.circle(b.right_bottom(), 5.5, Color32::WHITE, Stroke::new(1.5_f32, p.accent));
            }
        }
        let boxes = [(caption, Tab::Captions), (overlay.map(|o| o.1), Tab::Overlay)];
        for (b, tab) in boxes.into_iter().filter_map(|(b, tab)| Some((b?, tab))) {
            let picked = self.tab == tab && !self.player.playing();
            if picked || over.is_some_and(|at| b.contains(at) && under(at).is_none() && (tab == Tab::Captions || on_caption(at).is_none())) {
                paint.rect_stroke(b, Rounding::same(4.0), Stroke::new(1.5_f32, if picked { p.accent } else { Color32::from_white_alpha(140) }));
            }
            if picked {
                paint.circle(b.right_bottom(), 5.5, Color32::WHITE, Stroke::new(1.5_f32, p.accent));
            }
        }
        if let Some(at) = over {
            if corner(at).is_some() || grip(at).is_some() || swell(at).is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeNwSe);
            } else if under(at).is_some() || on_overlay(at).is_some() || on_caption(at).is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Move);
            } else if movable && self.tab == Tab::Frame {
                ui.ctx().set_cursor_icon(if resp.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab });
            }
            if !self.player.playing() && self.hold.is_none() && self.tex.is_some() && !matches!(self.tab, Tab::Words | Tab::Overlay | Tab::Captions) && under(at).is_none() && on_overlay(at).is_none() && on_caption(at).is_none() {
                paint.circle_filled(pic.center(), 30.0, Color32::from_black_alpha(140));
                Icon::Play.paint(&paint, pic.center() + vec2(1.0, 0.0), 26.0, Color32::WHITE);
            }
        }
    }

    /// Play and the steps either side of it, the time, and how loud it plays here.
    fn transport(&mut self, ui: &mut egui::Ui, r: Rect) -> Option<Ask> {
        let p = pal();
        let edit = &self.hist.now;
        let (at, all) = (edit.when(self.head()).min(edit.length()), edit.length());
        let y = r.center().y;
        let mut job = egui::text::LayoutJob::default();
        for (text, col) in [(clock(at), p.text), (format!("  /  {}", clock(all)), p.muted)] {
            job.append(&text, 0.0, egui::TextFormat { font_id: FontId::new(16.0, figures()), color: col, ..Default::default() });
        }
        let time = ui.painter().layout_job(job);
        ui.painter().galley(pos2(r.left() + 2.0, y - time.size().y / 2.0), time.clone(), p.text);

        let wide = 40.0 + 4.0 * (CTL_H + 4.0) + 8.0;
        let left = (r.center().x - wide / 2.0).max(r.left() + time.size().x + 14.0);
        let mut mid = inside(ui, Rect::from_min_size(pos2(left, r.top()), vec2(wide, r.height())), Layout::left_to_right(Align::Center));
        mid.spacing_mut().item_spacing.x = 4.0;
        if art::button(&mut mid, Icon::ToStart, "", "To the beginning (Home)", Coat::Bare, true).clicked() {
            let first = self.hist.now.spot(0);
            self.go(first);
        }
        if art::button(&mut mid, Icon::StepBack, "", "Back one picture (left arrow)", Coat::Bare, true).clicked() {
            self.want = None;
            self.player.step(-1);
        }
        let playing = self.player.playing();
        let (b, resp) = mid.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
        let warm = mid.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
        mid.painter().circle_filled(b.center(), 19.0 + warm, lerp_color(p.accent, p.text, warm * 0.12));
        (if playing { Icon::Pause } else { Icon::Play }).paint(mid.painter(), b.center() + vec2(if playing { 0.0 } else { 1.0 }, 0.0), 18.0, p.on_accent);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, ts(if playing { "Pause (Space)" } else { "Play (Space)" })));
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tx(if playing { "Pause (Space)" } else { "Play (Space)" }));
        let ask = if resp.clicked() { self.act(mid.ctx(), Do::Play) } else { None };
        if art::button(&mut mid, Icon::StepOn, "", "On one picture (right arrow)", Coat::Bare, true).clicked() {
            self.want = None;
            self.player.step(1);
        }
        if art::button(&mut mid, Icon::ToEnd, "", "To the end (End)", Coat::Bare, true).clicked() {
            self.along(i64::MAX);
        }

        let mut end = inside(ui, Rect::from_min_max(pos2(left + wide, r.top()), r.max), Layout::right_to_left(Align::Center));
        end.spacing_mut().item_spacing.x = 2.0;
        let mut loud = if self.quiet { 0.0 } else { self.loud as f32 };
        if end.available_width() > 130.0 && slide(&mut end, 84.0, &mut loud, 0.0..=100.0, 0.0).on_hover_text(tx("How loud clips play here. It changes nothing in the clip")).changed() {
            self.loud = loud.round() as u32;
            self.quiet = false;
        }
        let silent = self.quiet || self.loud == 0;
        if art::button(&mut end, if silent { Icon::Quiet } else { Icon::Sound }, "", if silent { "Sound is off" } else { "Sound is on" }, Coat::Bare, true).clicked() {
            self.quiet = !silent;
            if silent && self.loud == 0 {
                self.loud = 80;
            }
        }
        self.player.set_loud(if self.quiet { 0 } else { self.loud });
        ask
    }

    /// What is done at the playhead.
    fn tools(&mut self, ui: &mut egui::Ui, r: Rect, busy: bool) -> Option<Ask> {
        let head = self.head();
        let edit = &self.hist.now;
        let part = edit.part_at(head).map(|n| edit.clips[head.clip].parts[n]);
        let out = part.is_some_and(|p| !p.keep);
        let speed = part.map_or(1.0, |p| p.speed);
        let (undo, redo) = (self.hist.can_undo(), self.hist.can_redo());
        let mut what = None;
        let mut ui = inside(ui, r, Layout::left_to_right(Align::Center));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.x = 4.0;
        // With less room the names go, and the pictures stay.
        let roomy = r.width() > 930.0;
        let name = |n: &'static str| if roomy { n } else { "" };
        let mut tool = |ui: &mut egui::Ui, icon: Icon, label: &'static str, tip: &str, can: bool, w: Do| {
            if art::button(ui, icon, name(label), tip, Coat::Bare, can).clicked() {
                what = Some(w);
            }
        };
        tool(ui, Icon::Undo, "", "Undo (Ctrl+Z)", undo, Do::Undo);
        tool(ui, Icon::Redo, "", "Redo (Ctrl+Y)", redo, Do::Redo);
        let split = |ui: &mut egui::Ui| {
            let (s, _) = ui.allocate_exact_size(vec2(9.0, 20.0), Sense::hover());
            ui.painter().vline(s.center().x, s.y_range(), Stroke::new(1.0_f32, pal().border));
        };
        split(ui);
        tool(ui, Icon::Split, "Split", "Cuts the clip in two at the playhead (S)", !out, Do::Split);
        if out {
            tool(ui, Icon::PutBack, "Put back", "Puts back the part at the playhead (Delete)", true, Do::Out);
        } else {
            tool(ui, Icon::Bin, "Take out", "Takes out the part at the playhead (Delete)", true, Do::Out);
        }
        tool(ui, Icon::From, "Start here", "Takes out everything before the playhead (I)", true, Do::Start);
        tool(ui, Icon::Until, "End here", "Takes out everything after the playhead (O)", true, Do::End);
        split(ui);
        let quick = art::button(ui, Icon::Speed, &speed_name(speed), "How fast the part at the playhead goes", Coat::Bare, !out);
        let menu = ui.id().with("clip-speed");
        if quick.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        let mut pick = None;
        egui::popup::popup_above_or_below_widget(ui, menu, &quick, egui::AboveOrBelow::Above, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(120.0);
            for s in SPEEDS {
                if ui.selectable_label(s == speed, speed_name(s)).clicked() {
                    pick = Some(s);
                }
            }
        });
        tool(ui, Icon::Words, "Add text", "Puts words over the picture from here (T)", true, Do::Words);
        tool(ui, Icon::Camera, "Save picture", "Saves the picture showing as an image", !busy, Do::Picture);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.available_width() < 150.0 {
                return;
            }
            let mut near = self.zoom.log2();
            if art::button(ui, Icon::Plus, "", "Closer", Coat::Bare, true).clicked() {
                near += 1.0;
            }
            slide(ui, 90.0, &mut near, 0.0..=6.0, 0.0);
            if art::button(ui, Icon::Minus, "", "Further", Coat::Bare, true).clicked() {
                near -= 1.0;
            }
            self.zoom = 2f32.powf(near.clamp(0.0, 6.0));
        });
        if let (Some(speed), Some(n)) = (pick, self.hist.now.part_at(head)) {
            self.hist.now.set_speed(head.clip, n, speed);
        }
        what.and_then(|w| self.act(ui.ctx(), w))
    }

    /// How tall the timeline is.
    fn lanes(&self) -> f32 {
        let edit = &self.hist.now;
        20.0 + 60.0 + 6.0 + 38.0 + 14.0 + if edit.words.is_empty() { 0.0 } else { 28.0 } + if edit.music.is_some() { 28.0 } else { 0.0 }
    }

    /// The clip along its time: its pictures, its sound, its words and the music.
    fn timeline(&mut self, ui: &mut egui::Ui, r: Rect) {
        let p = pal();
        let resp = ui.interact(r, ui.id().with("clip-line"), Sense::click_and_drag());
        ui.painter().rect(r, Rounding::same(10.0), p.inset, Stroke::new(1.0_f32, p.border));
        let view = r.shrink2(vec2(14.0, 6.0));
        let lengths: Vec<i64> = self.hist.now.clips.iter().map(|c| c.length.max(1)).collect();
        let total: i64 = lengths.iter().sum();
        let gaps = GAP * (lengths.len() - 1) as f32;
        let fit = ((view.width() - gaps).max(50.0) as f64) / total as f64;

        // The wheel goes along it; with Ctrl it comes closer, about where the pointer is.
        if let Some(at) = resp.hover_pos() {
            let (closer, wheel) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
            if closer != 1.0 {
                let was = self.zoom;
                self.zoom = (self.zoom * closer).clamp(1.0, 64.0);
                self.scroll = (self.scroll + at.x - view.left()) * self.zoom / was - (at.x - view.left());
            }
            self.scroll -= wheel.x + wheel.y;
        }
        let px = fit * self.zoom as f64;
        let most = ((total as f64 * px) as f32 + gaps - view.width()).max(0.0);
        let mut line = Line { left: 0.0, px, lengths };
        let head = self.head();
        if self.player.playing() && self.zoom > 1.0 {
            // It turns the page when the playhead leaves it.
            let x = line.x(head.clip, head.at);
            if x < self.scroll || x > self.scroll + view.width() - 30.0 {
                self.scroll = x - view.width() * 0.1;
            }
        }
        self.scroll = self.scroll.clamp(0.0, most);
        line.left = view.left() - self.scroll;

        let lane = |top: f32, high: f32| Rect::from_min_size(pos2(view.left(), view.top() + top), vec2(view.width(), high));
        let (ruler, film, wave) = (lane(0.0, 18.0), lane(20.0, 60.0), lane(86.0, 38.0));
        let words = lane(130.0, 24.0);
        let music = lane(if self.hist.now.words.is_empty() { 130.0 } else { 158.0 }, 24.0);

        self.drag(ui, &resp, &line, film.union(wave), words, ruler);
        let head = self.head();
        let paint = ui.painter_at(r.shrink2(vec2(6.0, 0.0)));
        let paint = &paint;
        for clip in 0..line.lengths.len() {
            let (a, b) = (line.x(clip, 0), line.x(clip, line.lengths[clip]));
            if b < r.left() || a > r.right() {
                continue;
            }
            let path = &self.hist.now.clips[clip].path;
            let flags: Vec<(f32, bool)> = self.marks.iter().filter(|m| m.0 == *path).flat_map(|m| &m.1).map(|m| (line.x(clip, m.at), m.score)).collect();
            self.draw_ruler(paint, &line, clip, ruler, r, &flags);
            self.draw_film(paint, &line, clip, film, r);
            self.draw_wave(paint, &line, clip, wave, r);
            for (x, score) in flags {
                let (icon, col) = if score { (Icon::Goal, p.teal) } else { (Icon::Clip, p.face_y) };
                icon.paint(paint, pos2(x + 5.0, ruler.center().y), 13.0, col);
                paint.vline(x, film.y_range(), Stroke::new(1.5_f32, col.gamma_multiply(0.8)));
            }
        }
        for (n, w) in self.hist.now.words.iter().enumerate() {
            let chip = Rect::from_min_max(pos2(line.x(w.clip, w.from), words.top()), pos2(line.x(w.clip, w.to), words.bottom()));
            let on = self.word == Some(n);
            paint.rect(chip, Rounding::same(6.0), if on { p.accent } else { p.accent_dim }, Stroke::new(1.0_f32, p.accent));
            let ink = if on { p.on_accent } else { p.text };
            let inner = paint.with_clip_rect(chip.shrink2(vec2(6.0, 0.0)).intersect(paint.clip_rect()));
            Icon::Words.paint(&inner, pos2(chip.left() + 13.0, chip.center().y), 11.0, ink);
            inner.text(pos2(chip.left() + 23.0, chip.center().y), Align2::LEFT_CENTER, w.text.lines().next().unwrap_or(""), FontId::proportional(12.0), ink);
        }
        if let Some(m) = &self.hist.now.music {
            let last = line.lengths.len() - 1;
            let chip = Rect::from_min_max(pos2(line.x(0, 0), music.top()), pos2(line.x(last, line.lengths[last]), music.bottom()));
            paint.rect(chip, Rounding::same(6.0), p.teal.gamma_multiply(0.18), Stroke::new(1.0_f32, p.teal.gamma_multiply(0.6)));
            let x = chip.left().max(view.left());
            Icon::Music.paint(paint, pos2(x + 13.0, chip.center().y), 11.0, p.teal);
            paint.text(pos2(x + 23.0, chip.center().y), Align2::LEFT_CENTER, stem(&m.path), FontId::proportional(12.0), p.text);
        }
        if let Some(at) = resp.hover_pos().filter(|_| self.grab.is_none()) {
            paint.vline(at.x, view.y_range(), Stroke::new(1.0_f32, p.muted.gamma_multiply(0.5)));
        }
        let x = line.x(head.clip, head.at);
        paint.vline(x, egui::Rangef::new(ruler.top() + 6.0, view.bottom()), Stroke::new(4.0_f32, Color32::from_black_alpha(110)));
        paint.vline(x, egui::Rangef::new(ruler.top() + 6.0, view.bottom()), Stroke::new(2.0_f32, p.text));
        paint.add(egui::Shape::convex_polygon(vec![pos2(x - 6.0, ruler.top()), pos2(x + 6.0, ruler.top()), pos2(x + 6.0, ruler.top() + 8.0), pos2(x, ruler.top() + 14.0), pos2(x - 6.0, ruler.top() + 8.0)], p.accent, Stroke::new(1.0_f32, p.text)));
    }

    /// The end of a kept stretch under the pointer: the clip, the stretch, and which end.
    fn edge_at(&self, line: &Line, x: f32) -> Option<(usize, usize, bool, f32)> {
        let mut best: Option<(f32, (usize, usize, bool, f32))> = None;
        for clip in 0..line.lengths.len() {
            for (n, (first, last)) in self.hist.now.stretches(clip).into_iter().enumerate() {
                let parts = &self.hist.now.clips[clip].parts;
                for (start, at) in [(true, parts[first].from), (false, parts[last].to)] {
                    let edge = line.x(clip, at);
                    // The handle is on the stretch's own side of its end.
                    let along = if start { x - edge } else { edge - x };
                    let off = (along - 4.0).abs();
                    if (-7.0..=13.0).contains(&along) && best.is_none_or(|b| off < b.0) {
                        best = Some((off, (clip, n, start, edge)));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The words under the pointer, and which end of them where it is over one.
    fn words_at(&self, line: &Line, x: f32) -> Option<(usize, Option<bool>)> {
        self.hist.now.words.iter().enumerate().rev().find_map(|(n, w)| {
            let (a, b) = (line.x(w.clip, w.from), line.x(w.clip, w.to));
            ((a - 4.0)..=(b + 4.0)).contains(&x).then(|| (n, if x < a + 6.0 { Some(true) } else if x > b - 6.0 { Some(false) } else { None }))
        })
    }

    fn drag(&mut self, ui: &egui::Ui, resp: &egui::Response, line: &Line, body: Rect, words: Rect, ruler: Rect) {
        let has_words = !self.hist.now.words.is_empty();
        if let Some(at) = resp.hover_pos().filter(|_| self.grab.is_none()) {
            let ends = (body.y_range().contains(at.y) && self.edge_at(line, at.x).is_some()) || (has_words && words.y_range().contains(at.y) && matches!(self.words_at(line, at.x), Some((_, Some(_)))));
            ui.ctx().set_cursor_icon(if ends { CursorIcon::ResizeHorizontal } else { CursorIcon::PointingHand });
        }
        let Some(at) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on()) else {
            self.grab = None;
            if std::mem::take(&mut self.resume) {
                self.player.play();
            }
            return;
        };
        let grab = match self.grab {
            Some(g) => g,
            None => {
                let g = if let Some((clip, stretch, start, edge)) = self.edge_at(line, at.x).filter(|_| body.y_range().contains(at.y)) {
                    Grab::Edge { clip, stretch, start, off: at.x - edge, press: at.x, moved: false }
                } else if let Some((n, end)) = self.words_at(line, at.x).filter(|_| has_words && words.y_range().contains(at.y)) {
                    self.word = Some(n);
                    self.tab = Tab::Words;
                    let w = &self.hist.now.words[n];
                    Grab::Words { n, end, off: line.at(w.clip, at.x) - w.from }
                } else {
                    Grab::Head
                };
                self.resume = g == Grab::Head && self.player.playing();
                self.player.pause();
                g
            }
        };
        self.grab = Some(grab);
        match grab {
            Grab::Head => {
                let mut spot = line.spot(at.x);
                // On the ruler it falls onto the moments that are marked there.
                if ruler.y_range().contains(at.y) {
                    let path = &self.hist.now.clips[spot.clip].path;
                    let near = self.marks.iter().filter(|m| m.0 == *path).flat_map(|m| &m.1).find(|m| (line.x(spot.clip, m.at) + 4.0 - at.x).abs() < 10.0);
                    spot.at = near.map_or(spot.at, |m| m.at);
                }
                spot.at = spot.at.min(line.lengths[spot.clip] - 1).max(0);
                self.go(spot);
            }
            Grab::Edge { clip, stretch, start, off, press, moved } => {
                if !moved && (at.x - press).abs() < 2.0 {
                    return;
                }
                let before = self.hist.now.stretches(clip).len();
                let came = self.hist.now.drag(clip, stretch, start, line.at(clip, at.x - off));
                self.go(Spot { clip, at: if start { came } else { (came - PICTURE).max(0) } });
                // Dragged onto the next stretch, the two are one now.
                let one = self.hist.now.stretches(clip).len() < before;
                self.grab = Some(if one { Grab::Done } else { Grab::Edge { clip, stretch, start, off, press, moved: true } });
            }
            Grab::Words { n, end, off } => {
                let Some(w) = self.hist.now.words.get_mut(n) else { return };
                let (length, to) = (line.lengths[w.clip], line.at(w.clip, at.x));
                match end {
                    Some(true) => w.from = to.min(w.to - 2 * SHORTEST).max(0),
                    Some(false) => w.to = to.max(w.from + 2 * SHORTEST).min(length),
                    None => {
                        let long = w.to - w.from;
                        w.from = (to - off).clamp(0, (length - long).max(0));
                        w.to = w.from + long;
                    }
                }
            }
            Grab::Done => {}
        }
    }

    fn draw_ruler(&self, paint: &egui::Painter, line: &Line, clip: usize, r: Rect, view: Rect, flags: &[(f32, bool)]) {
        let p = pal();
        let per = (line.px * SECOND as f64) as f32;
        let step = ruler_step(per);
        let mut at = line.at(clip, view.left()) / step * step;
        while at <= line.lengths[clip] {
            let x = line.x(clip, at);
            if x > view.right() {
                break;
            }
            paint.vline(x, egui::Rangef::new(r.bottom() - 4.0, r.bottom()), Stroke::new(1.0_f32, p.faint));
            let text = if step < SECOND { format!("{:.1}", at as f32 / SECOND as f32) } else { join::clock(at) };
            // Left out where it would run into the next clip, or a flag.
            if flags.iter().any(|f| (-14.0..34.0).contains(&(f.0 - x))) {
                at += step;
                continue;
            }
            if x + 30.0 < line.x(clip, line.lengths[clip]) || clip + 1 == line.lengths.len() {
                paint.text(pos2(x + 4.0, r.center().y), Align2::LEFT_CENTER, text, FontId::new(11.5, figures()), p.muted);
            }
            at += step;
        }
    }

    fn draw_film(&self, paint: &egui::Painter, line: &Line, clip: usize, r: Rect, view: Rect) {
        let p = pal();
        let source = &self.hist.now.clips[clip];
        let whole = Rect::from_min_max(pos2(line.x(clip, 0), r.top()), pos2(line.x(clip, source.length), r.bottom()));
        paint.rect_filled(whole, Rounding::same(6.0), STAGE);
        let inner = paint.with_clip_rect(whole.shrink(0.5).intersect(paint.clip_rect()));
        if let Some((_, strip)) = self.strips.iter().find(|s| s.0 == source.path) {
            let wide = (r.height() * source.size.0 as f32 / source.size.1.max(1) as f32).max(12.0);
            let mut n = ((view.left() - whole.left()) / wide).floor().max(0.0);
            while whole.left() + n * wide < whole.right().min(view.right()) {
                let tile = Rect::from_min_size(pos2(whole.left() + n * wide, r.top()), vec2(wide, r.height()));
                if let Some(tex) = strip.near(((n + 0.5) * wide / whole.width()).min(1.0)) {
                    inner.image(tex.id(), tile, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                n += 1.0;
            }
        }
        let head = self.head();
        let now = self.hist.now.part_at(head).filter(|_| head.clip == clip);
        for (n, part) in source.parts.iter().enumerate() {
            let b = Rect::from_min_max(pos2(line.x(clip, part.from), r.top()), pos2(line.x(clip, part.to), r.bottom()));
            if b.right() < view.left() || b.left() > view.right() {
                continue;
            }
            if !part.keep {
                let gone = inner.with_clip_rect(b.intersect(inner.clip_rect()));
                gone.rect_filled(b, Rounding::ZERO, if p.light { p.inset.gamma_multiply(0.86) } else { Color32::from_black_alpha(200) });
                let mut x = b.left().max(view.left() - 80.0) - r.height();
                x -= (x - b.left()).rem_euclid(10.0);
                while x < b.right().min(view.right()) {
                    gone.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(1.0_f32, p.muted.gamma_multiply(0.22)));
                    x += 10.0;
                }
                let text = gone.layout_no_wrap(ts("Taken out"), FontId::proportional(12.0), p.muted);
                if b.width() > text.size().x + 16.0 {
                    gone.galley(b.center() - text.size() / 2.0, text, p.muted);
                }
            }
            if n > 0 && part.keep && source.parts[n - 1].keep {
                paint.rect_filled(Rect::from_center_size(pos2(b.left(), r.center().y), vec2(3.0, r.height())), Rounding::ZERO, p.inset);
            }
            if part.keep && part.speed != 1.0 {
                let text = inner.layout_no_wrap(speed_name(part.speed), FontId::new(11.5, semibold()), Color32::WHITE);
                let tag = Rect::from_min_size(pos2(b.left() + 15.0, r.top() + 6.0), text.size() + vec2(10.0, 4.0));
                if b.width() > tag.width() + 26.0 {
                    inner.rect_filled(tag, Rounding::same(5.0), Color32::from_black_alpha(190));
                    inner.galley(tag.center() - text.size() / 2.0, text, Color32::WHITE);
                }
            }
        }
        for (first, last) in self.hist.now.stretches(clip) {
            let b = Rect::from_min_max(pos2(line.x(clip, source.parts[first].from), r.top()), pos2(line.x(clip, source.parts[last].to), r.bottom()));
            paint.rect_stroke(b.shrink(1.0), Rounding::same(6.0), Stroke::new(2.0_f32, p.accent));
            let wide = 10.0_f32.min(b.width() / 2.0);
            for (x, start) in [(b.left(), true), (b.right() - wide, false)] {
                let h = Rect::from_min_size(pos2(x, r.top()), vec2(wide, r.height()));
                let round = if start { Rounding { nw: 6.0, sw: 6.0, ne: 0.0, se: 0.0 } } else { Rounding { ne: 6.0, se: 6.0, nw: 0.0, sw: 0.0 } };
                paint.rect_filled(h, round, p.accent);
                paint.vline(h.center().x, egui::Rangef::new(r.center().y - 9.0, r.center().y + 9.0), Stroke::new(2.0_f32, p.on_accent.gamma_multiply(0.8)));
            }
        }
        // The part the tools work on, where there is more than one.
        if let Some(part) = now.filter(|_| source.parts.len() > 1).map(|n| source.parts[n]) {
            let b = Rect::from_min_max(pos2(line.x(clip, part.from), r.top()), pos2(line.x(clip, part.to), r.bottom()));
            paint.rect_stroke(b.expand(1.0), Rounding::same(7.0), Stroke::new(1.5_f32, p.text));
        }
    }

    fn draw_wave(&self, paint: &egui::Painter, line: &Line, clip: usize, r: Rect, view: Rect) {
        let p = pal();
        let edit = &self.hist.now;
        let source = &edit.clips[clip];
        let whole = Rect::from_min_max(pos2(line.x(clip, 0), r.top()), pos2(line.x(clip, source.length), r.bottom()));
        paint.rect_filled(whole, Rounding::same(6.0), p.card);
        let Some((_, sound)) = self.sounds.iter().find(|s| s.0 == source.path) else { return };
        if sound.tracks.is_empty() {
            paint.text(whole.intersect(view).center(), Align2::CENTER_CENTER, ts("No sound"), FontId::proportional(12.0), p.faint);
            return;
        }
        let two = sound.voices.contains(&Voice::Mic);
        let gains = edit.gains(clip, &sound.voices);
        let mid = if two { r.top() + r.height() * 0.62 } else { r.center().y };
        const STEP: f32 = 3.0;
        // On the same places however far along the timeline is moved, so the wave holds still.
        let first = ((view.left() - whole.left()) / STEP).floor().max(0.0);
        let mut x = whole.left() + first * STEP;
        while x < whole.right().min(view.right()) {
            let (from, to) = (line.at(clip, x), line.at(clip, x + STEP));
            let keep = edit.part_at(Spot { clip, at: from }).is_some_and(|n| source.parts[n].keep);
            // As loud as they are set: what is muted lies flat.
            let tall = |mic: bool, room: f32| {
                let loudest = sound.tracks.iter().zip(&sound.voices).zip(&gains).filter(|((_, v), g)| (**v == Voice::Mic) == mic && **g > 0.0).map(|((t, _), g)| t.peak(from, to) * g).fold(0.0, f32::max);
                loudest.min(1.0).sqrt() * room
            };
            let bar = |a: f32, b: f32, col: Color32| {
                paint.rect_filled(Rect::from_min_max(pos2(x + 0.5, a), pos2(x + STEP - 0.5, b)), Rounding::same(1.0), if keep { col } else { p.faint.gamma_multiply(0.35) });
            };
            if two {
                // The game above, the microphone under it.
                bar(mid - 0.5 - tall(false, mid - r.top() - 3.0), mid - 0.5, p.teal);
                bar(mid + 0.5, mid + 0.5 + tall(true, r.bottom() - mid - 3.0), p.face_y);
            } else {
                let h = tall(false, r.height() / 2.0 - 3.0).max(0.5);
                bar(mid - h, mid + h, p.teal);
            }
            x += STEP;
        }
    }

    /// The panel beside the picture.
    fn panel(&mut self, ui: &mut egui::Ui, r: Rect, cards: &[Card]) -> Option<Ask> {
        let p = pal();
        ui.painter().rect(r, Rounding::same(10.0), p.card, Stroke::new(1.0_f32, p.border));
        let tabs = [(Tab::Frame, Icon::Frame, "Frame"), (Tab::Look, Icon::Look, "Look"), (Tab::Words, Icon::Words, "Text"), (Tab::Captions, Icon::Captions, "Captions"), (Tab::Sound, Icon::Sound, "Sound"), (Tab::Overlay, Icon::Pad, "Overlay"), (Tab::Clips, Icon::Clip, "Clips")];
        // Each is as wide as its name, with what is left shared out between them. Where the names
        // don't fit beside each other they go in two rows.
        let room = r.width() - 12.0;
        let names = |size: f32| tabs.map(|t| ui.painter().layout_no_wrap(ts(t.2), FontId::proportional(size), Color32::WHITE).size().x);
        let one = [11.5, 10.5].into_iter().find(|s| names(*s).iter().sum::<f32>() + 8.0 * tabs.len() as f32 <= room);
        let size = one.unwrap_or(11.0);
        let needs = names(size);
        let in_row = if one.is_some() { tabs.len() } else { tabs.len().div_ceil(2) };
        let rows = tabs.len().div_ceil(in_row) as f32;
        // The same width for all where the longest name has room in it.
        let even = room / in_row as f32;
        let fits = one.is_none() || needs.iter().all(|w| w + 8.0 <= even);
        let spare = (room - needs.iter().sum::<f32>()) / tabs.len() as f32;
        let mut left = r.left() + 6.0;
        for (n, (tab, icon, name)) in tabs.into_iter().enumerate() {
            if n % in_row == 0 {
                left = r.left() + 6.0;
            }
            let wide = if fits { even } else { needs[n] + spare };
            let b = Rect::from_min_size(pos2(left, r.top() + 6.0 + (n / in_row) as f32 * 50.0), vec2(wide, 48.0));
            left += wide;
            let resp = ui.interact(b, ui.id().with(("clip-tab", n)), Sense::click());
            let on = self.tab == tab;
            let warm = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
            let ink = if on { p.text } else { lerp_color(p.muted, p.text, warm) };
            if on {
                ui.painter().rect_filled(b.shrink(2.0), Rounding::same(8.0), p.accent_dim);
            }
            icon.paint(ui.painter(), pos2(b.center().x, b.top() + 17.0), 15.0, ink);
            let text = ui.painter().layout_no_wrap(ts(name), FontId::proportional(size), ink);
            ui.painter().galley(pos2(b.center().x - text.size().x / 2.0, b.bottom() - 6.0 - text.size().y), text, ink);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, ts(name)));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.tab = tab;
            }
        }
        let foot = r.top() + 10.0 + rows * 50.0;
        ui.painter().hline(r.shrink(12.0).x_range(), foot, Stroke::new(1.0_f32, p.border));
        let body = Rect::from_min_max(pos2(r.left() + 14.0, foot + 2.0), pos2(r.right() - 6.0, r.bottom() - 6.0));
        let mut ui = inside(ui, body, Layout::top_down(Align::Min));
        egui::ScrollArea::vertical().id_salt("clip-panel").auto_shrink([false, false]).show(&mut ui, |ui| {
            ui.set_max_width(body.width() - 10.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.add_space(8.0);
            match self.tab {
                Tab::Frame => self.frame_tab(ui),
                Tab::Look => self.look_tab(ui),
                Tab::Words => return self.words_tab(ui),
                Tab::Captions => self.captions_tab(ui),
                Tab::Sound => return self.sound_tab(ui),
                Tab::Overlay => self.overlay_tab(ui),
                Tab::Clips => return self.clips_tab(ui, cards),
            }
            None
        }).inner
    }

    fn frame_tab(&mut self, ui: &mut egui::Ui) {
        let movable = self.movable();
        let whole = self.hist.now.clips[0].size;
        let v = &mut self.hist.now.view;
        head_line(ui, "Shape");
        let shapes = [(Shape::Whole, "Original"), (Shape::Tall, "9:16"), (Shape::Square, "1:1"), (Shape::Portrait, "4:5")];
        picks(ui, &mut v.shape, 74.0, &shapes, |paint, c, shape, ink| {
            let (w, h) = match shape {
                Shape::Whole => (whole.0 as f32 / whole.1.max(1) as f32, 1.0),
                Shape::Tall => (0.5625, 1.0),
                Shape::Square => (1.0, 1.0),
                Shape::Portrait => (0.8, 1.0),
            };
            let k = 26.0 / f32::max(w, h);
            paint.rect_stroke(Rect::from_center_size(c, vec2(w, h) * k), Rounding::same(3.0), Stroke::new(1.6_f32, ink));
        });
        if v.shape != Shape::Whole {
            ui.add_space(6.0);
            head_line(ui, "Around the picture");
            picks(ui, &mut v.fill, 64.0, &[(Fill::Crop, "Fill the frame"), (Fill::Blur, "Blurred edges")], |paint, c, fill, ink| {
                let b = Rect::from_center_size(c, vec2(17.0, 28.0));
                paint.rect_stroke(b, Rounding::same(3.0), Stroke::new(1.4_f32, ink));
                let r = if fill == Fill::Crop { b.shrink(3.0) } else { Rect::from_center_size(c, vec2(12.0, 8.0)) };
                paint.rect_filled(r, Rounding::same(1.5), ink.gamma_multiply(0.7));
            });
        }
        ui.add_space(6.0);
        let shown = format!("{:.1}x", v.zoom);
        slide_row(ui, "Closer", &mut v.zoom, 1.0..=4.0, 1.0, shown);
        if movable {
            hint(ui, "Drag the picture to choose what shows.");
            if art::button(ui, Icon::Centre, "Back to the middle", "", Coat::Edged, true).clicked() {
                (v.x, v.y, v.zoom) = (0.5, 0.5, 1.0);
            }
        } else if v.shape == Shape::Whole {
            hint(ui, "Pick a shape for phones, or bring the picture closer and drag it to what matters.");
        }
    }

    fn look_tab(&mut self, ui: &mut egui::Ui) {
        const LOOKS: [(&str, [f32; 4]); 6] = [("As recorded", [0.0; 4]), ("Vivid", [0.04, 0.18, 0.45, 0.0]), ("Warm", [0.03, 0.08, 0.12, 0.45]), ("Cold", [0.0, 0.1, 0.0, -0.45]), ("Faded", [0.1, -0.3, -0.25, 0.1]), ("Black and white", [0.0, 0.15, -1.0, 0.0])];
        let of = |l: [f32; 4]| Look { bright: l[0], contrast: l[1], colour: l[2], warm: l[3] };
        let l = &mut self.hist.now.look;
        let mut picked = LOOKS.iter().position(|x| of(x.1) == *l).unwrap_or(usize::MAX);
        let mut changed = false;
        for row in 0..2 {
            let names: Vec<(usize, &str)> = LOOKS.iter().enumerate().skip(row * 3).take(3).map(|(n, x)| (n, x.0)).collect();
            changed |= picks(ui, &mut picked, 62.0, &names, |paint, c, n, _| {
                // The look on a few colours of its own.
                let [bright, contrast, colour, warm] = LOOKS[n].1;
                for (i, rgb) in [[214.0, 98.0, 74.0], [92.0, 156.0, 96.0], [78.0, 122.0, 206.0f32]].into_iter().enumerate() {
                    let grey = rgb[0] * 0.21 + rgb[1] * 0.72 + rgb[2] * 0.07;
                    let to = |v: f32, w: f32| (((grey + (v - grey) * (1.0 + colour)) - 128.0) * (1.0 + contrast * 0.6) + 128.0 + bright * 90.0 + warm * w).clamp(0.0, 255.0) as u8;
                    let col = Color32::from_rgb(to(rgb[0], 45.0), to(rgb[1], 6.0), to(rgb[2], -45.0));
                    paint.rect_filled(Rect::from_center_size(c + vec2((i as f32 - 1.0) * 13.0, 0.0), vec2(13.0, 20.0)), Rounding::ZERO, col);
                }
            });
        }
        if changed {
            *l = of(LOOKS[picked].1);
        }
        ui.add_space(8.0);
        for (name, v) in [("Brightness", &mut l.bright), ("Contrast", &mut l.contrast), ("Colour", &mut l.colour), ("Warmth", &mut l.warm)] {
            let shown = format!("{:+.0}", *v * 100.0).replace("+0", "0").replace("-0", "0");
            slide_row(ui, name, v, -1.0..=1.0, 0.0, shown);
        }
    }

    fn words_tab(&mut self, ui: &mut egui::Ui) -> Option<Ask> {
        let p = pal();
        if art::button(ui, Icon::Plus, "Add text", "Puts words over the picture from here (T)", Coat::Edged, true).clicked() {
            return self.act(ui.ctx(), Do::Words);
        }
        if self.hist.now.words.is_empty() {
            hint(ui, "Words show over the picture for as long as you like. Drag them where you want them.");
            return None;
        }
        ui.add_space(2.0);
        let mut pick = None;
        for (n, w) in self.hist.now.words.iter().enumerate() {
            let on = self.word == Some(n);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            let back = if on { p.accent_dim } else if resp.hovered() { p.hover } else { p.inset };
            ui.painter().rect(r, Rounding::same(7.0), back, Stroke::new(1.0_f32, if on { p.accent } else { p.border }));
            let paint = ui.painter().with_clip_rect(r.shrink2(vec2(8.0, 0.0)));
            paint.text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, w.text.lines().next().unwrap_or(""), FontId::proportional(13.0), p.text);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                pick = Some((n, Spot { clip: w.clip, at: w.from }));
            }
        }
        let head = self.head();
        if let Some((n, spot)) = pick {
            self.word = Some(n);
            let w = &self.hist.now.words[n];
            if head.clip != w.clip || !(w.from..w.to).contains(&head.at) {
                self.go(spot);
            }
        }
        let n = self.word?;
        let length = self.hist.now.clips[self.hist.now.words[n].clip].length;
        let w = &mut self.hist.now.words[n];
        ui.add_space(6.0);
        ui.add(egui::TextEdit::multiline(&mut w.text).margin(ROOM).desired_rows(2).desired_width(f32::INFINITY));
        let shown = format!("{:.0}", w.size * 100.0);
        slide_row(ui, "Text size", &mut w.size, 0.03..=0.4, 0.09, shown);
        head_line(ui, "Style");
        dress_picks(ui, &mut w.dress);
        head_line(ui, "Colour");
        colour_picks(ui, &mut w.colour);
        head_line(ui, "On screen");
        ui.label(egui::RichText::new(tf!("{} to {}", clock(w.from), clock(w.to))).size(13.0).family(figures()).color(p.text));
        let same = head.clip == w.clip;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if art::button(ui, Icon::From, "From here", "They come up at the playhead", Coat::Edged, same && head.at < w.to - 2 * SHORTEST).clicked() {
                w.from = head.at;
            }
            if art::button(ui, Icon::Until, "Until here", "They go at the playhead", Coat::Edged, same && head.at > w.from + 2 * SHORTEST).clicked() {
                w.to = head.at;
            }
            if art::button(ui, Icon::Clip, "The whole clip", "", Coat::Edged, w.from > 0 || w.to < length).clicked() {
                (w.from, w.to) = (0, length);
            }
        });
        ui.add_space(4.0);
        if art::button(ui, Icon::Bin, "Remove this text", "", Coat::Edged, true).clicked() {
            self.hist.now.words.remove(n);
            self.word = None;
        }
        None
    }

    fn sound_tab(&mut self, ui: &mut egui::Ui) -> Option<Ask> {
        let percent = |v: f32| format!("{:.0}%", v * 100.0);
        let (mic, discord) = (self.heard(Voice::Mic), self.heard(Voice::Discord));
        let clip = self.head().clip;
        let here = self.voices(clip).to_vec();
        let mut ask = None;
        let edit = &mut self.hist.now;
        let count = edit.clips.len();
        head_line(ui, "What is heard");
        if let (true, Some(c)) = (count > 1, edit.clips.get(clip)) {
            hint(ui, &tf!("The mutes are for the clip at the playhead: {}", title_of(&stem(&c.path))));
        }
        if let Some(c) = edit.clips.get_mut(clip) {
            sound_row(ui, if discord { "Game and PC" } else if mic { "Game" } else { "The clip's sound" }, !here.is_empty(), &mut c.mute.game, &mut edit.loud[0]);
            if discord {
                sound_row(ui, "Discord", here.contains(&Voice::Discord), &mut c.mute.discord, &mut edit.loud_discord);
            }
            if mic {
                sound_row(ui, "Microphone", here.contains(&Voice::Mic), &mut c.mute.mic, &mut edit.loud[1]);
            }
        }
        if count > 1 && edit.clips.iter().any(|c| c.mute != edit.clips[clip.min(count - 1)].mute) && art::button(ui, Icon::Copy, "Same for every clip", "Mutes the same sounds in all of them", Coat::Edged, true).clicked() {
            let mute = edit.clips[clip.min(count - 1)].mute;
            edit.clips.iter_mut().for_each(|c| c.mute = mute);
        }
        if !discord && !here.is_empty() {
            hint(ui, "Discord has a row of its own here when someone was heard on it while the clip was recorded.");
        }
        ui.add_space(6.0);
        head_line(ui, "Music");
        let long = edit.music.as_ref().and_then(|m| self.sounds.iter().find(|s| s.0 == m.path)).map(|s| (s.1.done(), s.1.tracks.first().map_or(0, |t| t.frames() as i64 * (SECOND / 10_000) * 10_000 / crate::clips::audio::RATE as i64)));
        let mut remove = false;
        match &mut edit.music {
            None => {
                hint(ui, "Any song on this PC, under the whole clip.");
                if art::button(ui, Icon::Music, "Choose music", "", Coat::Edged, true).clicked() {
                    ask = Some(Ask::Music);
                }
            }
            Some(m) => {
                ui.add(egui::Label::new(egui::RichText::new(name_of(&m.path)).size(13.0).color(pal().text)).truncate());
                match long {
                    Some((true, 0)) => drop(ui.label(rt("There is no sound in that file").size(12.5).color(pal().danger))),
                    Some((_, long)) => {
                        let shown = percent(m.loud);
                        slide_row(ui, "Volume", &mut m.loud, 0.0..=1.5, 0.5, shown);
                        let mut from = m.from as f32 / SECOND as f32;
                        let most = (long / SECOND) as f32;
                        if most > 1.0 && slide_row(ui, "Begins at", &mut from, 0.0..=most, 0.0, join::clock(m.from)) {
                            m.from = (from * SECOND as f32) as i64;
                        }
                    }
                    None => {}
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    if art::button(ui, Icon::Music, "Change", "", Coat::Edged, true).clicked() {
                        ask = Some(Ask::Music);
                    }
                    remove = art::button(ui, Icon::Bin, "Remove", "", Coat::Edged, true).clicked();
                });
            }
        }
        if remove {
            edit.music = None;
        }
        ui.add_space(6.0);
        head_line(ui, "Fade picture and sound");
        for (n, name) in ["At the beginning", "At the end"].into_iter().enumerate() {
            let mut secs = edit.fade[n] as f32 / SECOND as f32;
            let shown = if edit.fade[n] == 0 { ts("Off") } else { tf!("{secs:.1} s") };
            if slide_row(ui, name, &mut secs, 0.0..=3.0, 0.0, shown) {
                edit.fade[n] = ((secs * 10.0).round() * SECOND as f32 / 10.0) as i64;
            }
        }
        ask
    }

    /// What was held, over the picture.
    fn overlay_tab(&mut self, ui: &mut egui::Ui) {
        let logs: Vec<_> = self.hist.now.clips.iter().filter_map(|c| inputs::of(&c.path)).collect();
        if logs.is_empty() {
            hint(ui, "Nothing you pressed was kept with this clip.");
            hint(ui, "Clips recorded with the controller overlay switched on, in the clip settings, can show your controller or your keyboard and mouse here.");
            return;
        }
        let was = self.hist.now.overlay();
        let mut o = was;
        switch_row(ui, "Show the overlay", &mut o.on);
        if o.on {
            let (pad, keys) = (logs.iter().any(|l| l.has(false)), logs.iter().any(|l| l.has(true)));
            if pad && keys {
                head_line(ui, "What it shows");
                picks(ui, &mut o.what, 58.0, &[(Device::Auto, "What I use"), (Device::Pad, "Controller"), (Device::Keys, "Keyboard")], |paint, c, what, ink| match what {
                    Device::Auto => {
                        Icon::Pad.paint(paint, c - vec2(11.0, 0.0), 16.0, ink);
                        Icon::Keys.paint(paint, c + vec2(11.0, 0.0), 16.0, ink);
                    }
                    Device::Pad => Icon::Pad.paint(paint, c, 22.0, ink),
                    Device::Keys => Icon::Keys.paint(paint, c, 22.0, ink),
                });
            }
            if keys && o.what != Device::Pad {
                head_line(ui, "Keys");
                let most = logs.iter().map(|l| l.layouts()).max_by_key(|l| l.len()).unwrap_or(&[]);
                let names: Vec<(KbmSize, &str)> = [(KbmSize::Small, "Small"), (KbmSize::Gaming, "Gaming"), (KbmSize::Full, "Compact"), (KbmSize::Complete, "Full size")].into_iter().filter(|n| most.contains(&n.0)).collect();
                o.keys = logs[0].fitted(o).keys;
                segmented(ui, &mut o.keys, &names);
            }
            ui.add_space(4.0);
            let shown = format!("{:.0}%", o.size * 100.0);
            slide_row(ui, "Size", &mut o.size, inputs::SIZES, Overlay::default().size, shown);
            let shown = format!("{:.0}%", o.solid * 100.0);
            slide_row(ui, "Opacity", &mut o.solid, 0.2..=1.0, 1.0, shown);
            hint(ui, "Drag it anywhere on the picture. The next clip begins with it in the same place.");
            if art::button(ui, Icon::Centre, "Back to the corner", "", Coat::Edged, (o.x, o.y, o.size) != (Overlay::default().x, Overlay::default().y, Overlay::default().size)).clicked() {
                (o.x, o.y, o.size) = (Overlay::default().x, Overlay::default().y, Overlay::default().size);
            }
        }
        if o != was {
            self.hist.now.overlay = Some(o);
        }
    }

    fn clips_tab(&mut self, ui: &mut egui::Ui, cards: &[Card]) -> Option<Ask> {
        let p = pal();
        hint(ui, "Put clips one after another to make a montage.");
        let edit = &mut self.hist.now;
        let count = edit.clips.len();
        let mut change = None;
        for n in 0..count {
            let c = &edit.clips[n];
            let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 46.0));
            ui.painter().rect(r, Rounding::same(8.0), p.inset, Stroke::new(1.0_f32, p.border));
            let thumb = Rect::from_min_size(r.min + vec2(5.0, 5.0), vec2(64.0, 36.0));
            ui.painter().rect_filled(thumb, Rounding::same(4.0), STAGE);
            if let Some(tex) = self.strips.iter().find(|s| s.0 == c.path).and_then(|s| s.1.near(0.3)) {
                egui::Image::new(tex).uv(art::cover(tex.size_vec2(), thumb.size())).rounding(Rounding::same(4.0)).paint_at(ui, thumb);
            }
            let kept: i64 = c.parts.iter().filter(|p| p.keep).map(|p| ((p.to - p.from) as f64 / p.speed as f64) as i64).sum();
            ui.allocate_ui_with_layout(r.size(), Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if count > 1 {
                    if art::button(ui, Icon::Cross, "", "Remove", Coat::Bare, true).clicked() {
                        change = Some((n, n));
                    }
                    if n > 0 && art::button(ui, Icon::PutBack, "", "Earlier", Coat::Bare, true).clicked() {
                        change = Some((n, n - 1));
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(78.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(egui::RichText::new(title_of(&stem(&c.path))).size(13.0).color(p.text)).truncate());
                        ui.label(egui::RichText::new(join::clock(kept)).size(12.0).family(figures()).color(p.muted));
                    });
                });
            });
        }
        match change {
            Some((n, to)) if n == to => edit.drop_clip(n),
            Some((n, to)) => edit.move_clip(n, to),
            None => {}
        }
        ui.add_space(6.0);
        head_line(ui, "Add a clip");
        let mut ask = None;
        if art::button(ui, Icon::Folder, "From a file", "Any video on this PC", Coat::Edged, true).clicked() {
            ask = Some(Ask::Video);
        }
        ui.add(egui::TextEdit::singleline(&mut self.find).margin(ROOM).hint_text(egui::RichText::new(ts("Search your clips")).color(p.faint)).desired_width(f32::INFINITY));
        let find = self.find.to_lowercase();
        let mut add = None;
        for card in cards.iter().filter(|c| find.split_whitespace().all(|w| c.clip.name.to_lowercase().contains(w))).take(30) {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, Rounding::same(7.0), p.hover);
            }
            Icon::Plus.paint(ui.painter(), pos2(r.left() + 13.0, r.center().y), 11.0, p.muted);
            let day = ui.painter().layout_no_wrap(card.saved(), FontId::new(12.0, figures()), p.faint);
            let name = egui::WidgetText::from(egui::RichText::new(&card.title).size(13.0)).into_galley(ui, Some(egui::TextWrapMode::Truncate), r.width() - day.size().x - 42.0, FontId::proportional(13.0));
            ui.painter().galley(pos2(r.left() + 26.0, r.center().y - name.size().y / 2.0), name, p.text);
            ui.painter().galley(pos2(r.right() - day.size().x - 6.0, r.center().y - day.size().y / 2.0), day, p.faint);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                add = Some(card.clip.path.clone());
            }
        }
        if let Some(path) = add {
            ask = self.add_clip(&path).map(Ask::Say).or(ask);
        }
        ask
    }

    /// How it is to be saved.
    fn export_box(&mut self, ui: &mut egui::Ui, all: Rect, busy: bool) -> Option<Ask> {
        let p = pal();
        let writing = self.listening();
        let export = self.export.as_mut()?;
        let edit = &self.hist.now;
        if export.guess.as_ref().is_none_or(|g| g.0 != *edit || g.1 != export.how) {
            export.guess = Some((edit.clone(), export.how, save::guess(edit, &export.how)));
        }
        let bytes = export.guess.as_ref().map_or(0, |g| g.2);
        let mut go = None;
        let shade = egui::Shadow { offset: vec2(0.0, 8.0), blur: 28.0, spread: 0.0, color: Color32::from_black_alpha(110) };
        let area = egui::Area::new(egui::Id::new("clip-export")).order(egui::Order::Foreground).pivot(Align2::RIGHT_TOP).fixed_pos(pos2(all.right(), all.top() + 42.0)).show(ui.ctx(), |ui| {
            egui::Frame::none().fill(p.raised).stroke(Stroke::new(1.0_f32, p.hover_stroke)).shadow(shade).rounding(Rounding::same(12.0)).inner_margin(egui::Margin::same(16.0)).show(ui, |ui| {
                ui.set_width(330.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                head_line(ui, "Name");
                ui.add(egui::TextEdit::singleline(&mut export.name).margin(ROOM).desired_width(f32::INFINITY));
                let (w, h) = edit.canvas();
                let sizes: Vec<(u32, String)> = std::iter::once((0, ts("Original"))).chain([1440, 1080, 720].into_iter().filter(|s| *s < w.min(h)).map(|s| (s, format!("{s}p")))).collect();
                if sizes.len() > 1 {
                    head_line(ui, "Size");
                    let names: Vec<(u32, &str)> = sizes.iter().map(|s| (s.0, s.1.as_str())).collect();
                    segmented(ui, &mut export.how.side, &names);
                }
                let mut small = export.how.max_bytes.is_some();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(rt("Keep it under 10 MB").size(13.5));
                        ui.label(rt("The most Discord takes without Nitro").size(12.0).color(p.muted));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if toggle(ui, &mut small).changed() {
                            export.how.max_bytes = small.then_some(DISCORD_BYTES);
                        }
                    });
                });
                let out = save::sized((w, h), export.how.side);
                egui::Frame::none().fill(p.inset).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(12.0, 9.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let facts = [("Length", clock(edit.length())), ("Picture", format!("{} x {}", out.0, out.1)), ("File", tf!("about {}", megabytes(bytes)))];
                    ui.columns(3, |cols| {
                        for (ui, (name, fact)) in cols.iter_mut().zip(facts) {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(rt(name).size(11.5).color(p.muted));
                            ui.label(egui::RichText::new(fact).size(13.0).family(figures()).color(p.text));
                        }
                    });
                });
                if writing {
                    hint(ui, "The captions are still being written. A clip saved now has the ones that are there so far.");
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if art::button(ui, Icon::Clip, "Save clip", "", Coat::Main, !busy).clicked() {
                        go = Some(false);
                    }
                    if art::button(ui, Icon::Copy, "Save and copy", "Puts it on the clipboard once it is saved, to paste into a chat", Coat::Edged, !busy).clicked() {
                        go = Some(true);
                    }
                });
            });
        });
        if let Some(copy) = go {
            let name = clips::file_name(&export.name);
            let out = free_name(&clips::folder(), &name, "mp4");
            let _ = std::fs::create_dir_all(clips::folder());
            let job = Job::film(ui.ctx(), edit.clone(), out, export.how, copy);
            self.export = None;
            return Some(Ask::Make(job));
        }
        // A press anywhere else, or Escape, puts it away.
        let away = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !area.response.rect.contains(at)));
        if (away && !export.fresh) || ui.input(|i| i.key_pressed(Key::Escape)) {
            self.export = None;
        } else {
            export.fresh = false;
        }
        None
    }

    /// Gets the editor ready for a picture of the app.
    pub(super) fn pose(&mut self, ctx: &egui::Context, pose: &str) {
        self.player.pause();
        self.posed = true;
        let length = self.hist.now.clips[0].length;
        if matches!(pose, "overlay" | "keys" | "all") {
            inputs::pretend(&self.path, inputs::made_up(length));
        }
        let at = |share: f32| Spot { clip: 0, at: (length as f32 * share) as i64 };
        self.tab = match pose {
            "look" => Tab::Look,
            "text" | "all" => Tab::Words,
            "sound" | "mute" => Tab::Sound,
            "overlay" | "keys" => Tab::Overlay,
            "captions" | "speech" => Tab::Captions,
            "clips" => Tab::Clips,
            _ => Tab::Frame,
        };
        let e = &mut self.hist.now;
        match pose {
            "cut" | "export" => {
                e.trim(at(0.12), true);
                e.trim(at(0.94), false);
                e.split(at(0.4));
                e.split(at(0.55));
                e.split(at(0.75));
                e.set_keep(0, 2, false);
                e.set_speed(0, 4, 0.5);
            }
            "all" => {
                e.trim(at(0.08), true);
                e.split(at(0.3));
                e.split(at(0.42));
                e.split(at(0.62));
                e.split(at(0.8));
                e.set_keep(0, 2, false);
                e.set_speed(0, 4, 0.5);
                e.words.push(Words { text: "What a shot!".into(), clip: 0, from: at(0.62).at, to: at(0.8).at, x: 0.5, y: 0.84, size: 0.12, colour: [255, 214, 10], dress: Dress::Outline });
                self.word = Some(0);
            }
            "tall" => (e.view.shape, e.view.fill) = (Shape::Tall, Fill::Blur),
            "captions" => {
                use crate::clips::captions::{Said, lines};
                let text = "okay he's one shot, Kapkan is by the window. nice, I'll plant it now watch the stairs";
                let words = text.split(' ').enumerate().map(|(n, w)| {
                    let from = at(0.34).at + n as i64 * SECOND * 28 / 100;
                    Said { text: w.into(), from, to: from + SECOND / 4, ..Default::default() }
                }).collect();
                e.clips[0].said = Some(crate::clips::hear::Spoken { lines: lines(words), done: true });
                e.captions = Some(Default::default());
            }
            "speech" => e.captions = Some(Default::default()),
            "mute" => e.clips[0].mute.mic = true,
            "overlay" => e.overlay = Some(Overlay { size: 0.32, ..Overlay::default() }),
            "keys" => e.overlay = Some(Overlay { what: Device::Keys, x: 0.5, y: 0.9, ..Overlay::default() }),
            "crop" => e.view.shape = Shape::Tall,
            "look" => e.look = Look { bright: 0.04, contrast: 0.18, colour: 0.45, warm: 0.0 },
            "text" => {
                e.words.push(Words { text: "What a save!".into(), clip: 0, from: at(0.35).at, to: at(0.7).at, x: 0.5, y: 0.8, size: 0.11, colour: [255, 214, 10], dress: Dress::Outline });
                self.word = Some(0);
            }
            "clips" => {
                let (path, size) = (e.clips[0].path.clone(), e.clips[0].size);
                e.add(path, length, size);
            }
            _ => {}
        }
        if pose == "export" {
            self.export = Some(Export { name: format!("{} edit", stem(&self.path)), how: How::default(), guess: None, fresh: true });
        }
        self.marks.push((self.path.clone(), vec![notes::Mark { at: at(0.3).at, score: true }, notes::Mark { at: at(0.62).at, score: false }]));
        self.player.set_edit(&self.hist.now);
        let spot = at(if pose == "all" { 0.7 } else { 0.5 });
        self.go(spot);
        self.update(ctx);
        // Everything that is made in the background is waited for, for a while.
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(8) && (self.player.spot() != spot || self.strips.iter().any(|s| !s.1.ready()) || self.sounds.iter().any(|s| !s.1.done())) {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// How loud one of the sounds is, with a button that mutes it. `here` is whether the clip at the
/// playhead has it at all.
fn sound_row(ui: &mut egui::Ui, name: &str, here: bool, mute: &mut bool, loud: &mut f32) {
    let p = pal();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (icon, tip) = if *mute { (Icon::Quiet, "Muted: press to hear it again") } else { (Icon::Sound, "Mute it in this clip") };
        ui.push_id(name, |ui| {
            let b = art::button(ui, icon, "", tip, if *mute { Coat::Main } else { Coat::Edged }, here);
            b.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, here, *mute, format!("{}: {}", ts(name), ts(tip))));
            if b.clicked() {
                *mute = !*mute;
            }
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.label(rt(name).size(12.5).color(if *mute { p.faint } else { p.text }));
                let shown = if *mute { ts("Muted") } else { format!("{:.0}%", *loud * 100.0) };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(egui::RichText::new(shown).size(12.5).family(figures()).color(if *mute { p.faint } else { p.text })));
            });
            let wide = ui.available_width();
            ui.add_enabled_ui(!*mute, |ui| {
                let r = slide(ui, wide, loud, 0.0..=2.0, 1.0);
                r.widget_info(|| egui::WidgetInfo::slider(true, *loud as f64, ts(name)));
            });
        });
    });
}

/// How words are set off from the picture.
fn dress_picks(ui: &mut egui::Ui, dress: &mut Dress) {
    picks(ui, dress, 58.0, &[(Dress::Outline, "Outline"), (Dress::Box, "Box"), (Dress::Plain, "Plain")], |paint, c, dress, ink| {
        let font = FontId::new(18.0, semibold());
        match dress {
            Dress::Outline => {
                for d in [vec2(-1.3, 0.0), vec2(1.3, 0.0), vec2(0.0, -1.3), vec2(0.0, 1.3)] {
                    paint.text(c + d, Align2::CENTER_CENTER, "Aa", font.clone(), Color32::BLACK);
                }
                paint.text(c, Align2::CENTER_CENTER, "Aa", font, Color32::WHITE);
            }
            Dress::Box => {
                paint.rect_filled(Rect::from_center_size(c, vec2(34.0, 24.0)), Rounding::same(4.0), Color32::BLACK);
                paint.text(c, Align2::CENTER_CENTER, "Aa", font, Color32::WHITE);
            }
            Dress::Plain => drop(paint.text(c, Align2::CENTER_CENTER, "Aa", font, ink)),
        }
    });
}

fn colour_picks(ui: &mut egui::Ui, colour: &mut [u8; 3]) {
    const COLOURS: [([u8; 3], &str); 8] = [([255; 3], "White"), ([255, 214, 10], "Yellow"), ([255, 146, 48], "Orange"), ([255, 69, 58], "Red"), ([255, 100, 180], "Pink"), ([150, 120, 255], "Violet"), ([64, 156, 255], "Blue"), ([64, 214, 120], "Green")];
    let choices = COLOURS.map(|(c, name)| Swatch { value: c, colour: Color32::from_rgb(c[0], c[1], c[2]), name, follows: false });
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        swatches(ui, colour, &choices);
    });
}

/// A switch with its name before it.
fn switch_row(ui: &mut egui::Ui, name: &str, on: &mut bool) {
    let wide = ui.available_width();
    ui.horizontal(|ui| {
        // A long name goes on below itself, not under the switch.
        ui.allocate_ui_with_layout(vec2(wide - 50.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(wide - 50.0);
            ui.add(egui::Label::new(rt(name).size(13.5).color(pal().text)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| toggle(ui, on));
    });
}

/// A small heading in the panel.
fn head_line(ui: &mut egui::Ui, text: &str) {
    ui.label(rt(text).size(13.0).family(semibold()).color(pal().text));
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(rt(text).size(12.5).color(pal().muted)).wrap());
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::clips::save::tests::{reel, scratch};
    use egui::{Event, Modifiers, PointerButton};

    /// The editor on a page of its own, driven as a hand on the mouse and the keys would.
    pub struct Desk {
        pub ctx: egui::Context,
        pub(super) e: Editor,
        at: f64,
    }

    impl Desk {
        pub fn new(path: &Path) -> Self {
            let ctx = egui::Context::default();
            apply(&ctx);
            notes::only_in_memory();
            let e = Editor::open(&ctx, path, "Clip".into(), 0).unwrap();
            let mut d = Self { ctx, e, at: 0.0 };
            d.e.player.pause();
            // A model on this PC isn't to be put to work by a test.
            d.e.posed = true;
            d.wait(|e| e.tex.is_some() && e.strips.iter().all(|s| s.1.ready()) && e.sounds.iter().all(|s| s.1.done()));
            d
        }

        pub(super) fn frame(&mut self, events: Vec<Event>) -> Option<Ask> {
            self.at += 1.0 / 60.0;
            let modifiers = events.iter().find_map(|e| if let Event::Key { modifiers, .. } = e { Some(*modifiers) } else { None }).unwrap_or_default();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1060.0, 760.0))), time: Some(self.at), events, modifiers, ..Default::default() };
            let mut ask = None;
            let _ = self.ctx.clone().run(input, |ctx| ask = self.e.show(ctx, false, &[]));
            ask
        }

        pub(super) fn wait(&mut self, until: impl Fn(&Editor) -> bool) {
            let began = Instant::now();
            while !until(&self.e) {
                assert!(began.elapsed() < Duration::from_secs(40), "waited too long");
                self.frame(vec![]);
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        pub(super) fn key(&mut self, key: Key, modifiers: Modifiers) -> Option<Ask> {
            let press = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            let ask = self.frame(vec![press(true)]);
            self.frame(vec![press(false)]);
            ask
        }

        fn press(&mut self, at: Pos2, pressed: bool) -> Option<Ask> {
            self.frame(vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }])
        }

        pub(super) fn click(&mut self, at: Pos2) -> Option<Ask> {
            self.frame(vec![Event::PointerMoved(at)]);
            let a = self.press(at, true);
            a.or(self.press(at, false))
        }

        pub(super) fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![Event::PointerMoved(from)]);
            self.press(from, true);
            for i in 1..=8 {
                self.frame(vec![Event::PointerMoved(from + (to - from) * i as f32 / 8.0)]);
            }
            self.press(to, false);
            self.frame(vec![]);
        }

        /// Where a moment of the only clip is on the timeline: a lane's top and the way down it.
        pub(super) fn on_line(&self, secs: f32, down: f32) -> Pos2 {
            let all = self.e.area.shrink2(vec2(18.0, 12.0));
            let length = self.e.hist.now.clips[0].length as f32 / SECOND as f32;
            pos2(all.left() + 14.0 + (all.width() - 28.0) * secs / length, all.bottom() - self.e.lanes() + 6.0 + down)
        }

        /// Where the clip's picture is shown.
        pub(super) fn picture(&self) -> Rect {
            let all = self.e.area.shrink2(vec2(18.0, 12.0));
            let (left, right) = (all.left(), all.right() - (all.width() * 0.3).clamp(236.0, 300.0) - 12.0);
            let stage = Rect::from_min_max(pos2(left, all.top() + 46.0), pos2(right, all.bottom() - self.e.lanes() - 42.0 - 6.0 - 46.0)).shrink(2.0);
            let k = (stage.width() / 320.0).min(stage.height() / 180.0);
            Rect::from_center_size(stage.center(), vec2(320.0, 180.0) * k)
        }

        fn kept(&self) -> Vec<(f32, f32)> {
            let round = |t: i64| (t as f32 / SECOND as f32 * 10.0).round() / 10.0;
            self.e.hist.now.runs().iter().map(|r| (round(r.from), round(r.to))).collect()
        }
    }

    const FILM: f32 = 45.0;

    #[test]
    fn a_clip_opened_plays_and_is_edited_by_hand() {
        let path = scratch("by hand.mp4");
        reel(&path, 360, 60, 1);
        let mut d = Desk::new(&path);
        // Play, from the keyboard and by a click on the picture.
        let from = d.e.head().at;
        d.key(Key::Space, Modifiers::NONE);
        d.wait(|e| e.player.playing() && e.player.spot().at > from + SECOND / 2);
        d.click(pos2(300.0, 250.0));
        d.wait(|e| !e.player.playing());
        d.click(pos2(300.0, 250.0));
        d.wait(|e| e.player.playing());
        // A click along the timeline while it plays goes on from there.
        d.click(d.on_line(4.0, FILM));
        d.wait(|e| e.player.playing() && e.player.spot().at > 41 * SECOND / 10);
        d.key(Key::Space, Modifiers::NONE);
        d.wait(|e| !e.player.playing());

        // A click along the timeline goes there; the arrows step a picture.
        d.click(d.on_line(2.0, FILM));
        d.wait(|e| (e.player.spot().at - 2 * SECOND).abs() < SECOND / 20);
        let was = d.e.player.spot().at;
        d.key(Key::ArrowRight, Modifiers::NONE);
        d.wait(|e| e.player.spot().at > was && e.player.spot().at < was + SECOND / 25);

        // The ends are dragged in, and out again.
        d.drag(d.on_line(0.0, FILM) + vec2(4.0, 0.0), d.on_line(1.0, FILM) + vec2(4.0, 0.0));
        assert_eq!(d.kept(), [(1.0, 6.0)]);
        d.drag(d.on_line(6.0, FILM) - vec2(4.0, 0.0), d.on_line(5.0, FILM) - vec2(4.0, 0.0));
        assert_eq!(d.kept(), [(1.0, 5.0)]);
        d.drag(d.on_line(1.0, FILM) + vec2(4.0, 0.0), d.on_line(0.5, FILM) + vec2(4.0, 0.0));
        assert_eq!(d.kept(), [(0.5, 5.0)]);

        // The middle is cut out, and put back.
        d.click(d.on_line(2.0, FILM));
        d.key(Key::S, Modifiers::NONE);
        d.click(d.on_line(3.0, FILM));
        d.key(Key::S, Modifiers::NONE);
        d.click(d.on_line(2.5, FILM));
        d.key(Key::Delete, Modifiers::NONE);
        assert_eq!(d.kept(), [(0.5, 2.0), (3.0, 5.0)]);
        // Played, it goes straight from one to the other.
        d.click(d.on_line(1.6, FILM));
        d.key(Key::Space, Modifiers::NONE);
        d.wait(|e| e.player.playing() && e.player.spot().at > 32 * SECOND / 10);
        d.key(Key::Space, Modifiers::NONE);
        d.wait(|e| !e.player.playing());
        // Each of those is a change of its own to go back over, a drag counting as one.
        for left in [vec![(0.5, 2.0), (2.0, 3.0), (3.0, 5.0)], vec![(0.5, 2.0), (2.0, 5.0)], vec![(0.5, 5.0)], vec![(1.0, 5.0)], vec![(1.0, 6.0)], vec![(0.0, 6.0)]] {
            d.key(Key::Z, Modifiers::COMMAND);
            assert_eq!(d.kept(), left);
        }
        assert!(!d.e.hist.can_undo() && d.e.hist.now.untouched());
        d.key(Key::Y, Modifiers::COMMAND);
        assert_eq!(d.kept(), [(1.0, 6.0)]);

        // I and O take the ends off at the playhead.
        d.click(d.on_line(2.0, FILM));
        d.key(Key::I, Modifiers::NONE);
        d.click(d.on_line(4.0, FILM));
        d.key(Key::O, Modifiers::NONE);
        assert_eq!(d.kept(), [(2.0, 4.0)]);
        assert!(matches!(d.key(Key::Escape, Modifiers::NONE), Some(Ask::Close)));
        // It is there to go on with the next time.
        d.e.keep_edit();
        let again = Desk::new(&path);
        assert_eq!(again.kept(), [(2.0, 4.0)]);
        notes::change(&path, |a| *a = Default::default());
    }

    #[test]
    fn what_is_typed_is_not_a_command() {
        let path = scratch("typed.mp4");
        reel(&path, 120, 60, 1);
        let mut d = Desk::new(&path);
        d.e.renaming = Some("typed".into());
        d.frame(vec![]);
        d.frame(vec![]);
        assert!(d.key(Key::S, Modifiers::NONE).is_none() && d.key(Key::Delete, Modifiers::NONE).is_none());
        assert!(d.e.hist.now.untouched() && d.e.renaming.is_some());
        // Escape leaves the box, and only then the editor.
        assert!(d.key(Key::Escape, Modifiers::NONE).is_none());
        assert!(d.e.renaming.is_none());
        d.frame(vec![]);
        assert!(matches!(d.key(Key::Escape, Modifiers::NONE), Some(Ask::Close)));
    }

    #[test]
    fn a_clip_is_renamed_with_its_edit() {
        let path = scratch("before.mp4");
        reel(&path, 120, 60, 1);
        let mut d = Desk::new(&path);
        d.click(d.on_line(1.0, FILM));
        d.key(Key::I, Modifiers::NONE);
        d.wait(|e| e.want.is_none());
        let after = path.with_file_name("after.mp4");
        let _ = std::fs::remove_file(&after);
        let (e, note) = d.e.renamed(&d.ctx, "after");
        let e = e.unwrap();
        assert!(note.is_none() && after.exists() && !path.exists());
        assert_eq!((e.path.clone(), e.title.as_str()), (after, "after"));
        let run = e.hist.now.runs()[0].clone();
        assert!((run.from - SECOND).abs() < SECOND / 20 && run.to == e.hist.now.clips[0].length, "{run:?}");
    }

    #[test]
    fn words_are_put_on_and_dragged() {
        let path = scratch("words by hand.mp4");
        reel(&path, 240, 60, 2);
        let mut d = Desk::new(&path);
        d.click(d.on_line(0.5, FILM));
        d.key(Key::T, Modifiers::NONE);
        assert!(d.e.tab == Tab::Words && d.e.word == Some(0) && d.e.heard(Voice::Mic));
        d.frame(vec![]);
        let w = d.e.hist.now.words[0].clone();
        assert!((w.from - SECOND / 2).abs() < SECOND / 20 && w.to - w.from == 3 * SECOND);
        // Their end, then all of them, along their lane.
        const WORDS: f32 = 142.0;
        let end = w.to as f32 / SECOND as f32;
        d.drag(d.on_line(end, WORDS) - vec2(2.0, 0.0), d.on_line(end - 1.0, WORDS) - vec2(2.0, 0.0));
        let w = d.e.hist.now.words[0].clone();
        assert!((w.to - w.from - 2 * SECOND).abs() < SECOND / 10, "{w:?}");
        d.drag(d.on_line(1.5, WORDS), d.on_line(2.0, WORDS));
        let w = d.e.hist.now.words[0].clone();
        assert!((w.from - SECOND).abs() < SECOND / 10 && (w.to - w.from - 2 * SECOND).abs() < SECOND / 10, "{w:?}");
        // On the picture, up to its middle.
        d.click(d.on_line(1.5, FILM));
        d.wait(|e| e.want.is_none());
        let pic = d.picture();
        d.drag(pic.min + vec2(0.5, 0.8) * pic.size(), pic.min + vec2(0.3, 0.502) * pic.size());
        let w = d.e.hist.now.words[0].clone();
        assert!((w.x - 0.3).abs() < 0.02 && w.y == 0.5, "{w:?}");
        d.key(Key::Z, Modifiers::COMMAND);
        assert_eq!((d.e.hist.now.words[0].x, d.e.hist.now.words[0].y), (0.5, 0.8));
        // A shape for phones: the picture is dragged about inside it, no further than its edge.
        d.e.hist.now.view.shape = Shape::Tall;
        d.e.hist.now.words.clear();
        d.frame(vec![]);
        d.drag(pic.center(), pic.center() - vec2(2000.0, 0.0));
        let v = d.e.hist.now.view;
        assert!(v.x > 0.8 && v.x < 0.85 && v.y == 0.5, "{v:?}");
    }

    #[test]
    fn the_overlay_is_dragged_and_sized_on_the_picture() {
        let path = scratch("overlay by hand.mp4");
        reel(&path, 240, 60, 1);
        inputs::pretend(&path, inputs::made_up(4 * SECOND));
        let mut d = Desk::new(&path);
        d.e.hist.quietly(|e| e.overlay = Some(Overlay::default()));
        d.click(d.on_line(1.0, FILM));
        d.wait(|e| e.want.is_none());
        let pic = d.picture();
        let place = |o: &Overlay| {
            let [x, y, w, h] = burn::place(o, true, 320.0, 180.0);
            Rect::from_min_size(pic.min + vec2(x, y) * (pic.width() / 320.0), vec2(w, h) * (pic.width() / 320.0))
        };
        let was = d.e.hist.now.overlay();
        d.drag(place(&was).center(), pic.min + vec2(0.6, 0.35) * pic.size());
        let o = d.e.hist.now.overlay();
        assert!((o.x - 0.6).abs() < 0.02 && (o.y - 0.35).abs() < 0.02 && d.e.tab == Tab::Overlay, "{o:?}");
        assert_eq!(d.e.overlay_chosen(), Some(o));
        // It stops at the edge of the picture.
        d.drag(place(&o).center(), pic.min - vec2(300.0, 300.0));
        let at = place(&d.e.hist.now.overlay());
        assert!((at.min - pic.min).length() < 1.0, "{at:?} {pic:?}");
        // Bigger by its corner.
        let to = at.min + at.size() * 1.3;
        d.drag(at.right_bottom(), to);
        let big = d.e.hist.now.overlay();
        assert!((place(&big).right_bottom() - to).length() < 3.0 && big.size > o.size * 1.2, "{big:?}");
        for _ in 0..3 {
            d.key(Key::Z, Modifiers::COMMAND);
        }
        assert_eq!(d.e.hist.now.overlay(), was);
        inputs::forget(&path);
    }

    #[test]
    fn each_sound_has_a_mute_of_its_own() {
        use crate::clips::{edit::Mute, tag};
        let path = scratch("mutes by hand.mp4");
        reel(&path, 120, 60, 4);
        tag::write(&path, &tag::Tag { id: String::new(), sounds: vec![Voice::All, Voice::Mic, Voice::Rest, Voice::Discord] }).unwrap();
        let mut d = Desk::new(&path);
        d.e.tab = Tab::Sound;
        d.frame(vec![]);
        // Whatever there is to press down the side of the tab.
        let panel = d.e.area.right() - 18.0 - (d.e.area.width() - 36.0).mul_add(0.3, 0.0).clamp(236.0, 300.0);
        let mut found = Vec::new();
        for n in 0..32 {
            d.click(pos2(panel + 26.0, d.e.area.top() + 125.0 + 6.0 * n as f32));
            let m = std::mem::take(&mut d.e.hist.now.clips[0].mute);
            if m != Mute::default() && found.last() != Some(&m) {
                found.push(m);
            }
        }
        assert_eq!(found, [Mute { game: true, ..Default::default() }, Mute { discord: true, ..Default::default() }, Mute { mic: true, ..Default::default() }]);
    }

    #[test]
    fn places_along_the_timeline_go_both_ways() {
        let line = Line { left: 100.0, px: 50.0 / SECOND as f64, lengths: vec![10 * SECOND, 4 * SECOND] };
        assert_eq!((line.x(0, 0), line.x(0, 2 * SECOND), line.x(1, 0), line.x(1, SECOND)), (100.0, 200.0, 610.0, 660.0));
        assert_eq!(line.spot(200.0), Spot { clip: 0, at: 2 * SECOND });
        assert_eq!(line.spot(660.0), Spot { clip: 1, at: SECOND });
        // Between two clips it is the nearer one; past the ends, the ends.
        assert_eq!((line.spot(602.0).clip, line.spot(608.0).clip), (0, 1));
        assert_eq!((line.spot(0.0), line.spot(5000.0)), (Spot { clip: 0, at: 0 }, Spot { clip: 1, at: 4 * SECOND }));
    }

    #[test]
    fn the_ruler_has_room_for_its_times() {
        assert_eq!(ruler_step(70.0), SECOND);
        assert_eq!(ruler_step(7.0), 10 * SECOND);
        assert_eq!(ruler_step(700.0), SECOND / 10);
        assert_eq!(ruler_step(0.01), 1200 * SECOND);
    }
}
