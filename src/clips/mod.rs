//! Clips: the game recorded as it is played, and the last stretch of it saved at a key press.
//!
//! While a game is in front, its screen is recorded in short pieces kept in the temporary
//! folder; only the newest pieces are kept, enough for one clip. Saving a clip joins those
//! pieces into a video in the clips folder. Nothing is recorded while no game is in front, and
//! nothing leaves this PC.

pub mod audio;
pub mod join;
pub mod play;
pub mod video;

use crate::model::{ClipQuality, ClipsCfg};
use crate::scripts::Inputs;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};
use video::SECOND;

/// How long each piece of the recording is.
const PIECE: Duration = Duration::from_secs(4);

/// What the recorder is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Doing {
    /// Clips are switched off.
    #[default]
    Off,
    /// On, with no game running.
    NoGame,
    /// A game is running but is not the window in front.
    Paused,
    Recording,
}

/// The recorder's state, for the Clips page.
#[derive(Clone, Default, Debug)]
pub struct State {
    pub doing: Doing,
    pub game: Option<String>,
    /// How many seconds a clip saved now would hold.
    pub ready: f32,
    /// Since when everything is being kept for one long recording.
    pub long_since: Option<Instant>,
    /// The clip saved last, and when.
    pub saved: Option<(PathBuf, Instant)>,
    pub trouble: Option<String>,
    /// Counts up whenever the clips folder gains a video.
    pub changes: u64,
}

static WANT: Mutex<Option<ClipsCfg>> = Mutex::new(None);
static STATE: Mutex<Option<State>> = Mutex::new(None);
static SAVE: AtomicBool = AtomicBool::new(false);
static LONG: AtomicBool = AtomicBool::new(false);
static KEYS_WAS: Mutex<[Option<bool>; 2]> = Mutex::new([None; 2]);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tells the recorder the settings. Called often; costs next to nothing.
pub fn sync(cfg: &ClipsCfg) {
    let mut want = lock(&WANT);
    if !cfg.enabled {
        if want.is_some() {
            *want = None;
        }
        return;
    }
    if want.as_ref() != Some(cfg) {
        *want = Some(cfg.clone());
    }
    drop(want);
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-clips".into()).spawn(run);
    });
}

pub fn state() -> State {
    lock(&STATE).clone().unwrap_or_default()
}

/// Saves the last stretch of the game as a clip.
pub fn save() {
    SAVE.store(true, Ordering::Release);
}

/// Starts keeping everything for one long recording, or ends it and saves it.
pub fn toggle_long() {
    LONG.store(true, Ordering::Release);
}

pub fn has_keys(cfg: &ClipsCfg) -> bool {
    cfg.enabled && (cfg.save_key.is_some() || cfg.record_key.is_some())
}

/// The clip keys, looked at by the engine on every pass. `quiet` presses nothing.
pub fn poll_keys(cfg: &ClipsCfg, inp: &Inputs, quiet: bool) {
    let mut was = lock(&KEYS_WAS);
    for (i, key) in [&cfg.save_key, &cfg.record_key].into_iter().enumerate() {
        match key {
            Some(k) if crate::scripts::just_pressed(k, inp, quiet, &mut was[i]) => {
                if i == 0 { save() } else { toggle_long() }
            }
            Some(_) => {}
            None => was[i] = None,
        }
    }
}

/// Whether going from one score to the next is your side scoring. A score that jumps, or whose
/// other side drops, is a new game or a misread, not a point.
fn scored(was: [u32; 2], now: [u32; 2]) -> bool {
    now[0] > was[0] && now[0] - was[0] <= 3 && now[1] >= was[1]
}

/// Clips by themselves: told the score as Padloom reads it (yours, then theirs), it saves a clip
/// a few seconds after yours goes up, so the clip holds the moment and what came just after.
pub fn watch_score(cfg: &ClipsCfg, score: Option<[u32; 2]>) {
    static SCORE: Mutex<(Option<[u32; 2]>, Option<Instant>)> = Mutex::new((None, None));
    let mut s = lock(&SCORE);
    if !cfg.enabled || !cfg.on_score {
        *s = (None, None);
        return;
    }
    if let Some(now) = score {
        if s.0.is_some_and(|was| scored(was, now)) {
            s.1 = Some(Instant::now() + Duration::from_secs(3));
        }
        s.0 = Some(now);
    }
    if s.1.is_some_and(|at| Instant::now() >= at) {
        s.1 = None;
        save();
    }
}

/// Where clips are kept: "Padloom Clips" in the user's Videos folder.
pub fn folder() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join("Videos").join("Padloom Clips")
}

/// A saved clip.
#[derive(Clone, PartialEq, Debug)]
pub struct Clip {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub modified: std::time::SystemTime,
}

/// The clips saved, newest first.
pub fn library() -> Vec<Clip> {
    let mut clips: Vec<Clip> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4")))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some(Clip { name: e.path().file_stem()?.to_string_lossy().into_owned(), path: e.path(), bytes: meta.len(), modified: meta.modified().ok()? })
        })
        .collect();
    clips.sort_by(|a, b| b.modified.cmp(&a.modified));
    clips
}

/// Moves a clip to the Recycle Bin, where it can be got back from.
pub fn bin(path: &Path) -> bool {
    use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    // The name ends with two nothings, as the call wants a list.
    let mut from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    from.extend([0, 0]);
    unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
        SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0
    }
}

/// Opens the folder a clip is in, with the clip picked out.
pub fn reveal(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
}

/// A name a file can have, made of a game's name: no \ / : * ? " < > | and no odd signs.
pub fn file_name(game: &str) -> String {
    let clean: String = game.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '\'' | '&' | '.')).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() { "Clip".into() } else { clean.chars().take(60).collect() }
}

/// The date and time now, as a file name can hold it: "2026-12-22 21.04.33".
fn stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// How many bits a second a video is given.
pub fn bit_rate(quality: ClipQuality, size: (u32, u32), fps: u32) -> u32 {
    let at_1080p60: f64 = match quality {
        ClipQuality::Low => 8e6,
        ClipQuality::Medium => 14e6,
        ClipQuality::High => 24e6,
    };
    let share = (size.0 as f64 * size.1 as f64) / (1920.0 * 1080.0) * (fps as f64 / 60.0).sqrt();
    (at_1080p60 * share).clamp(1e6, 60e6) as u32
}

/// The pieces to join for a clip of `want` from the end of the pieces given (their lengths,
/// oldest first): which piece to start with, and how far into it.
pub fn last_stretch(lengths: &[i64], want: i64) -> (usize, i64) {
    let mut have = 0;
    for (i, len) in lengths.iter().enumerate().rev() {
        have += len;
        if have >= want {
            return (i, have - want);
        }
    }
    (0, 0)
}

/// The screen the window in front is on, as Windows names it.
pub fn screen_in_front() -> isize {
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromWindow};
    // Dev aid: PADLOOM_CLIP_MAIN records the main screen whatever is in front.
    let window = if std::env::var("PADLOOM_CLIP_MAIN").is_ok() { std::ptr::null_mut() } else { unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } };
    unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY) as isize }
}

struct Piece {
    id: u64,
    path: PathBuf,
    length: i64,
}

/// A piece being written.
struct Open {
    id: u64,
    path: PathBuf,
    writer: video::Writer,
    began: Instant,
    frames: i64,
}

/// Everything open while a game is being recorded.
struct Rec {
    screen: video::Screen,
    shape: video::Shape,
    /// Listening to the PC's sound, and to the microphone.
    listeners: [Option<audio::Listener>; 2],
    /// Sound that has arrived and not been written yet, for each.
    waiting: [Vec<audio::Chunk>; 2],
    open: Option<Open>,
}

struct Recorder {
    tmp: PathBuf,
    pieces: VecDeque<Piece>,
    next_id: u64,
    /// The first piece of the long recording, while one is being made.
    long_from: Option<(u64, Instant)>,
    rec: Option<Rec>,
    state: State,
}

impl Recorder {
    fn open(&mut self, cfg: &ClipsCfg) -> windows::core::Result<()> {
        let screen = video::Screen::open(screen_in_front())?;
        let to = video::fit(screen.w, screen.h, cfg.max_height);
        let fps = if cfg.fps <= 30 { 30 } else { 60 };
        let mut listeners = [cfg.sound.then(|| audio::Listener::start(false)), cfg.mic.then(|| audio::Listener::start(true))];
        let mut waiting = [Vec::new(), Vec::new()];
        let mut rates = [None, None];
        for i in 0..2 {
            // The first sound to arrive says how many samples a second there are. With none
            // (no speakers, no microphone) that track is left out.
            rates[i] = listeners[i].as_ref().and_then(|l| l.chunks.recv_timeout(Duration::from_millis(700)).ok()).map(|c| {
                let rate = c.rate;
                waiting[i].push(c);
                rate
            });
            if rates[i].is_none() {
                listeners[i] = None;
            }
        }
        let shape = video::Shape { from: (screen.w, screen.h), to, fps, bits_per_second: bit_rate(cfg.quality, to, fps), sound_rate: rates[0], mic_rate: rates[1] };
        self.rec = Some(Rec { screen, shape, listeners, waiting, open: None });
        Ok(())
    }

    /// Closes the piece being written and keeps it.
    fn close_piece(&mut self) {
        let Some(open) = self.rec.as_mut().and_then(|r| r.open.take()) else { return };
        let fps = self.rec.as_ref().map_or(60, |r| r.shape.fps) as i64;
        if open.frames > 0 && open.writer.finish().is_ok() {
            self.pieces.push_back(Piece { id: open.id, path: open.path, length: open.frames * SECOND / fps });
        } else {
            let _ = std::fs::remove_file(&open.path);
        }
    }

    /// Stops recording: the screen and the sound are let go of. Pieces already made are kept.
    fn close(&mut self) {
        self.close_piece();
        self.rec = None;
    }

    fn forget_pieces(&mut self) {
        for p in self.pieces.drain(..) {
            let _ = std::fs::remove_file(p.path);
        }
    }

    /// Lets go of pieces older than a clip needs, unless a long recording is keeping them.
    fn prune(&mut self, seconds: u32) {
        if self.long_from.is_some() {
            return;
        }
        let keep = seconds as i64 * SECOND;
        let mut have: i64 = self.pieces.iter().map(|p| p.length).sum();
        while self.pieces.len() > 1 && have - self.pieces[0].length >= keep {
            if let Some(p) = self.pieces.pop_front() {
                have -= p.length;
                let _ = std::fs::remove_file(p.path);
            }
        }
    }

    fn ready(&self) -> i64 {
        let open = self.rec.as_ref().and_then(|r| r.open.as_ref().map(|o| o.frames * SECOND / r.shape.fps as i64)).unwrap_or(0);
        self.pieces.iter().map(|p| p.length).sum::<i64>() + open
    }

    /// Joins pieces into a video in the clips folder.
    fn write_out(&mut self, parts: Vec<join::Part>, game: &str, what: &str, beep: bool) {
        if parts.is_empty() {
            return;
        }
        let dir = folder();
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join(format!("{} {}{what}.mp4", file_name(game), stamp()));
        match join::join(&parts, &out) {
            Ok(_) => {
                self.state.saved = Some((out, Instant::now()));
                self.state.changes += 1;
                self.state.trouble = None;
                crate::toast::show(if what.is_empty() { "Clip saved" } else { "Recording saved" });
                if beep {
                    unsafe { windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0) };
                }
            }
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                self.state.trouble = Some(tf!("The clip could not be saved: {}", e.message()));
            }
        }
    }

    fn save_clip(&mut self, cfg: &ClipsCfg, game: &str) {
        self.close_piece();
        let lengths: Vec<i64> = self.pieces.iter().map(|p| p.length).collect();
        let (first, into) = last_stretch(&lengths, cfg.seconds as i64 * SECOND);
        let parts = self.pieces.iter().enumerate().skip(first).map(|(i, p)| join::Part { path: p.path.clone(), from: if i == first { into } else { 0 }, to: i64::MAX }).collect();
        self.write_out(parts, game, "", cfg.beep);
    }

    fn end_long(&mut self, cfg: &ClipsCfg, game: &str) {
        let Some((from, _)) = self.long_from.take() else { return };
        self.close_piece();
        let parts = self.pieces.iter().filter(|p| p.id >= from).map(|p| join::Part::whole(p.path.clone())).collect();
        self.write_out(parts, game, " recording", cfg.beep);
    }

    /// One frame's worth of recording: waits for its moment, then writes the picture and any sound.
    fn frame(&mut self) -> windows::core::Result<()> {
        let id = self.next_id;
        let tmp = self.tmp.clone();
        let Some(rec) = self.rec.as_mut() else { return Ok(()) };
        if rec.open.as_ref().is_some_and(|o| o.began.elapsed() >= PIECE) {
            self.close_piece();
        }
        let Some(rec) = self.rec.as_mut() else { return Ok(()) };
        if rec.open.is_none() {
            let path = tmp.join(format!("{id}.mp4"));
            let writer = video::Writer::create(&path, &rec.screen, rec.shape)?;
            rec.open = Some(Open { id, path, writer, began: Instant::now(), frames: 0 });
            self.next_id += 1;
        }
        let shape = rec.shape;
        let step = SECOND / shape.fps as i64;
        let Some(open) = rec.open.as_mut() else { return Ok(()) };
        let due = open.began + Duration::from_nanos((open.frames + 1) as u64 * 1_000_000_000 / shape.fps as u64);
        rec.screen.look(due.saturating_duration_since(Instant::now()).as_millis() as u32)?;
        let now = Instant::now();
        if now < due {
            std::thread::sleep(due - now);
        }
        if rec.screen.has_picture() {
            // Frames are numbered by the clock, so a slow moment leaves a gap and not a drift.
            let n = (open.began.elapsed().as_nanos() as i64 * shape.fps as i64 / 1_000_000_000).max(open.frames);
            open.writer.picture(&rec.screen, n * step, step)?;
            open.frames = n + 1;
        }
        for (track, rate) in [shape.sound_rate, shape.mic_rate].into_iter().enumerate() {
            if let Some(l) = &rec.listeners[track] {
                rec.waiting[track].extend(l.chunks.try_iter());
            }
            for c in rec.waiting[track].drain(..) {
                if Some(c.rate) != rate {
                    continue;
                }
                // Sound from before this piece began belongs to the piece before, or to nothing.
                let early = open.began.saturating_duration_since(c.when);
                let skip = ((early.as_nanos() as u64 * c.rate as u64 / 1_000_000_000) as usize * 2).min(c.pcm.len());
                let at = c.when.saturating_duration_since(open.began).as_nanos() as i64 / 100;
                open.writer.sound(track, &c.pcm[skip..], c.rate, at)?;
            }
        }
        Ok(())
    }
}

fn run() {
    let tmp = std::env::temp_dir().join("Padloom-clips");
    // Pieces left by a run that was cut short.
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    let mut r = Recorder { tmp, pieces: VecDeque::new(), next_id: 0, long_from: None, rec: None, state: State::default() };
    if let Err(e) = video::start_media() {
        r.state.trouble = Some(tf!("Windows' video parts could not be started: {}", e.message()));
        *lock(&STATE) = Some(r.state);
        return;
    }
    let mut checked = Instant::now() - Duration::from_secs(1);
    let (mut game, mut front): (Option<String>, bool) = (None, false);
    let mut was: Option<ClipsCfg> = None;
    let mut told = Instant::now();
    loop {
        let want = lock(&WANT).clone();
        if checked.elapsed() >= Duration::from_millis(500) {
            checked = Instant::now();
            game = want.as_ref().and_then(|_| crate::platform::running_game());
            front = game.is_some() && crate::platform::foreground_is_game();
            // Dev aid: PADLOOM_CLIP_ANY records whatever is in front, as a game called "Padloom test".
            if want.is_some() && std::env::var("PADLOOM_CLIP_ANY").is_ok() {
                (game, front) = (Some("Padloom test".into()), true);
            }
        }
        // New settings: what was recorded with the old ones can't be joined to what comes next.
        let same = |a: &ClipsCfg, b: &ClipsCfg| (a.fps, a.max_height, a.quality, a.sound, a.mic) == (b.fps, b.max_height, b.quality, b.sound, b.mic);
        if let (Some(a), Some(b)) = (&was, &want) {
            if !same(a, b) && r.long_from.is_none() {
                r.close();
                r.forget_pieces();
            }
        }
        let name = game.clone().unwrap_or_else(|| "Clip".into());
        // The game was closed, or clips switched off: a long recording ends there, and the rest goes.
        if game.is_none() && (r.rec.is_some() || !r.pieces.is_empty()) {
            let cfg = want.clone().or(was.clone()).unwrap_or_default();
            r.close();
            r.end_long(&cfg, r.state.game.clone().as_deref().unwrap_or("Clip"));
            r.forget_pieces();
        }
        was = want.clone().or(was);
        r.state.game = game.clone().or(r.state.game.take().filter(|_| false));
        let save = SAVE.swap(false, Ordering::AcqRel);
        let long = LONG.swap(false, Ordering::AcqRel);
        match (&want, game.is_some()) {
            (Some(cfg), true) => {
                if save {
                    r.save_clip(cfg, &name);
                }
                if long {
                    if r.long_from.is_some() {
                        r.end_long(cfg, &name);
                    } else {
                        r.close_piece();
                        r.long_from = Some((r.next_id, Instant::now()));
                        crate::toast::show("Recording in full");
                    }
                }
                if front {
                    if r.rec.is_none() {
                        if let Err(e) = r.open(cfg) {
                            r.state.trouble = Some(tf!("The screen could not be recorded: {}", e.message()));
                            std::thread::sleep(Duration::from_secs(1));
                        }
                    }
                    if r.rec.is_some() {
                        match r.frame() {
                            Ok(()) => r.state.trouble = None,
                            // The screen changed under it (a new size, full screen on or off): open it again.
                            Err(_) => {
                                r.close();
                                std::thread::sleep(Duration::from_millis(300));
                            }
                        }
                    }
                    r.prune(cfg.seconds);
                    r.state.doing = Doing::Recording;
                } else {
                    r.close();
                    r.state.doing = Doing::Paused;
                    std::thread::sleep(Duration::from_millis(200));
                }
                r.state.ready = (r.ready() as f32 / SECOND as f32).min(if r.long_from.is_some() { f32::MAX } else { cfg.seconds as f32 });
            }
            (Some(_), false) => {
                r.state.doing = Doing::NoGame;
                r.state.ready = 0.0;
                std::thread::sleep(Duration::from_millis(300));
            }
            (None, _) => {
                r.state.doing = Doing::Off;
                r.state.ready = 0.0;
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        r.state.long_since = r.long_from.map(|l| l.1);
        if told.elapsed() >= Duration::from_millis(200) {
            told = Instant::now();
            *lock(&STATE) = Some(r.state.clone());
        }
    }
}

/// Dev aid: records the screen in front for `secs` with its sound, as the recorder does, saves
/// the last `secs` of it as a clip into `out`'s folder, and says what came of it.
pub fn test_record(secs: f32, out: &Path) -> String {
    let run = || -> windows::core::Result<String> {
        video::start_media()?;
        let tmp = out.with_extension("pieces");
        let _ = std::fs::create_dir_all(&tmp);
        let mut r = Recorder { tmp: tmp.clone(), pieces: VecDeque::new(), next_id: 0, long_from: None, rec: None, state: State::default() };
        let knob = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u32>().ok());
        let cfg = ClipsCfg { enabled: true, seconds: (secs * 0.75) as u32, max_height: knob("PADLOOM_CLIP_H").unwrap_or(1080), mic: std::env::var("PADLOOM_CLIP_MIC").is_ok(), fps: knob("PADLOOM_CLIP_FPS").unwrap_or(60), ..Default::default() };
        r.open(&cfg)?;
        let shape = r.rec.as_ref().map(|x| x.shape);
        let began = Instant::now();
        while began.elapsed().as_secs_f32() < secs {
            r.frame()?;
        }
        r.close_piece();
        let lengths: Vec<i64> = r.pieces.iter().map(|p| p.length).collect();
        let (first, into) = last_stretch(&lengths, cfg.seconds as i64 * SECOND);
        let parts: Vec<join::Part> = r.pieces.iter().enumerate().skip(first).map(|(i, p)| join::Part { path: p.path.clone(), from: if i == first { into } else { 0 }, to: i64::MAX }).collect();
        let t = Instant::now();
        let length = join::join(&parts, out)?;
        let mut said = format!("{shape:?}\npieces {lengths:?}, from piece {first} at {into}\njoined: {} in {:?}, {:?}, {} bytes\n", join::clock(length), t.elapsed(), join::info(out)?, std::fs::metadata(out).map(|m| m.len()).unwrap_or(0));
        let (w, h, rgba) = join::picture(out, length * 3 / 4)?;
        said += &format!("picture {w}x{h} saved: {}", image::RgbaImage::from_raw(w as u32, h as u32, rgba).is_some_and(|i| i.save(out.with_extension("png")).is_ok()));
        r.rec = None;
        if std::env::var("PADLOOM_CLIP_KEEP").is_err() {
            r.forget_pieces();
            let _ = std::fs::remove_dir_all(tmp);
        }
        Ok(said)
    };
    run().unwrap_or_else(|e| format!("failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_for_your_side_is_a_score_and_a_new_game_or_a_misread_is_not() {
        assert!(scored([0, 0], [1, 0]) && scored([2, 5], [3, 5]) && scored([1, 1], [3, 2]));
        // Theirs going up, nothing changing, a new game, a misread jump.
        assert!(!scored([1, 1], [1, 2]) && !scored([2, 2], [2, 2]) && !scored([5, 3], [0, 0]) && !scored([1, 0], [11, 0]) && !scored([1, 4], [2, 0]));
    }

    #[test]
    fn a_clip_takes_the_end_of_the_pieces() {
        let s = SECOND;
        // Thirty seconds out of four-second pieces: the last eight, starting two seconds into the first of them.
        assert_eq!(last_stretch(&[4 * s; 10], 30 * s), (2, 2 * s));
        assert_eq!(last_stretch(&[4 * s, 4 * s, s], 5 * s), (1, 0));
        // Less recorded than asked for: all of it.
        assert_eq!(last_stretch(&[4 * s, 2 * s], 30 * s), (0, 0));
        assert_eq!(last_stretch(&[], 30 * s), (0, 0));
    }

    #[test]
    fn a_clip_is_named_after_its_game() {
        assert_eq!(file_name("Tom Clancy's Rainbow Six® Siege"), "Tom Clancy's Rainbow Six Siege");
        assert_eq!(file_name("A/B: C?"), "AB C");
        assert_eq!(file_name("***"), "Clip");
    }

    #[test]
    fn bigger_and_better_videos_get_more_bits() {
        let hd = bit_rate(ClipQuality::Medium, (1920, 1080), 60);
        assert_eq!(hd, 14_000_000);
        assert!(bit_rate(ClipQuality::High, (1920, 1080), 60) > hd);
        assert!(bit_rate(ClipQuality::Medium, (1280, 720), 60) < hd);
        assert!(bit_rate(ClipQuality::Medium, (1920, 1080), 30) < hd);
    }

    /// Works on real files in the clips folder, so it is run by hand:
    /// `cargo test -- --ignored test_clips_are_cut`. Cuts every "Padloom test" clip, checks the
    /// cut, and moves both to the Recycle Bin.
    #[test]
    #[ignore]
    fn test_clips_are_cut_and_binned() {
        video::start_media().unwrap();
        let mine: Vec<Clip> = library().into_iter().filter(|c| c.name.starts_with("Padloom test")).collect();
        assert!(!mine.is_empty(), "no test clip to work on");
        for clip in mine {
            let whole = join::info(&clip.path).unwrap();
            let out = clip.path.with_file_name(format!("{} cut.mp4", clip.name));
            let length = join::join(&[join::Part { path: clip.path.clone(), from: 2 * SECOND, to: 6 * SECOND }], &out).unwrap();
            let cut = join::info(&out).unwrap();
            println!("whole {whole:?}, cut {cut:?} ({})", join::clock(length));
            assert!((3 * SECOND..=5 * SECOND + SECOND / 2).contains(&cut.length), "{cut:?}");
            assert_eq!((cut.w, cut.h), (whole.w, whole.h));
            assert!(join::picture(&out, SECOND).is_ok());
            assert!(bin(&out) && bin(&clip.path));
            assert!(!out.exists() && !clip.path.exists());
        }
    }
}
