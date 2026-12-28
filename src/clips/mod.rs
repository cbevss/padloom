//! Clips: the game recorded as it is played, and the last stretch of it saved at a key press.
//!
//! While a game is in front, its screen is recorded in short pieces kept in the temporary
//! folder; only the newest pieces are kept, enough for one clip. Saving a clip joins those
//! pieces into a video in the clips folder. Nothing is recorded while no game is in front, and
//! nothing leaves this PC.

pub mod audio;
pub mod captions;
pub mod edit;
pub mod hear;
pub mod inputs;
pub mod join;
pub mod look;
pub mod notes;
pub mod play;
pub mod read;
pub mod save;
pub mod sound;
pub mod tag;
pub mod tape;
pub mod video;
pub mod voice;
pub mod whisper;

use crate::model::{ClipQuality, ClipsCfg};
use crate::scripts::Inputs;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tag::Voice;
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
    if !cfg.enabled {
        *s = (None, None);
        return;
    }
    if let Some(now) = score {
        if s.0.is_some_and(|was| scored(was, now)) {
            // Remembered either way: the editor shows where in a clip it was.
            mark(true);
            s.1 = cfg.on_score.then(|| Instant::now() + Duration::from_secs(3));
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
    // Dev aid: PADLOOM_SNAPSHOT_CLIPS is a folder of clips to show in a picture of the app.
    if let Some(dir) = std::env::var_os("PADLOOM_SNAPSHOT_CLIPS").map(PathBuf::from).filter(|d| d.is_dir()) {
        return dir;
    }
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

/// A piece of the recording on disk: its pictures, and its sound beside them. The files go
/// when nothing needs them any more.
struct Scrap {
    video: PathBuf,
    /// The PC's sound and the microphone's, as plain samples.
    sounds: Vec<PathBuf>,
    /// Whether the video has been closed, and came out whole.
    closed: Mutex<Option<bool>>,
    told: Condvar,
}

impl Scrap {
    fn new(dir: &Path, id: u64, sounds: usize) -> Self {
        Self { video: dir.join(format!("{id}.mp4")), sounds: (0..sounds).map(|n| dir.join(format!("{id}-{n}.pcm"))).collect(), closed: Mutex::new(None), told: Condvar::new() }
    }

    fn close(&self, good: bool) {
        *lock(&self.closed) = Some(good);
        self.told.notify_all();
    }

    /// Waits for the video to be closed. False when it can't be used.
    fn settled(&self) -> bool {
        let closed = lock(&self.closed);
        let (closed, _) = self.told.wait_timeout_while(closed, Duration::from_secs(10), |c| c.is_none()).unwrap_or_else(|e| e.into_inner());
        *closed == Some(true)
    }
}

impl Drop for Scrap {
    fn drop(&mut self) {
        // Dev aid: PADLOOM_CLIP_KEEP leaves the pieces to be looked at.
        if std::env::var("PADLOOM_CLIP_KEEP").is_err() {
            for p in self.sounds.iter().chain([&self.video]) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[derive(Clone)]
struct Piece {
    id: u64,
    files: Arc<Scrap>,
    began: Instant,
    length: i64,
}

/// The moments that mattered lately: when, and whether your side scored.
static MARKS: Mutex<VecDeque<(Instant, bool)>> = Mutex::new(VecDeque::new());

fn mark(score: bool) {
    let mut marks = lock(&MARKS);
    marks.push_back((Instant::now(), score));
    if marks.len() > 2000 {
        marks.pop_front();
    }
}

/// Where those moments are in a video made of these pieces, which begins `from` into the first.
fn marks_in(pieces: &[Piece], from: i64, marks: &[(Instant, bool)]) -> Vec<notes::Mark> {
    let mut out = Vec::new();
    let mut before = -from;
    for p in pieces {
        let nanos = |m: &Instant| m.checked_duration_since(p.began).map(|d| (d.as_nanos() / 100) as i64);
        out.extend(marks.iter().filter_map(|(m, score)| nanos(m).filter(|t| *t < p.length && before + t >= 0).map(|t| notes::Mark { at: before + t, score: *score })));
        before += p.length;
    }
    out
}

/// A piece being written.
struct Open {
    id: u64,
    files: Arc<Scrap>,
    writer: video::Writer,
    began: Instant,
    frames: i64,
}

/// The next piece, with its file being made ready.
struct Next {
    id: u64,
    files: Arc<Scrap>,
    making: JoinHandle<windows::core::Result<video::Writer>>,
}

/// Everything open while a game is being recorded.
struct Rec {
    screen: video::Screen,
    shape: video::Shape,
    /// Listening to the PC's sound and to the microphone, and what has been heard: one for each
    /// of the sounds in the recorder's `shape`.
    sounds: Vec<(audio::Listener, tape::Tape)>,
    open: Option<Open>,
    next: Option<Next>,
    /// When the piece closed last was over: the next one carries on from there.
    ended: Option<Instant>,
}

impl Rec {
    /// Keeps the sound that has arrived.
    fn hear(&mut self) {
        for (listener, tape) in &mut self.sounds {
            listener.chunks.try_iter().for_each(|c| tape.put(&c));
        }
    }
}

/// A video being put together from pieces, away from the recording so none of that is missed.
struct Job {
    made: JoinHandle<windows::core::Result<PathBuf>>,
    long: bool,
    beep: bool,
}

/// The least a clip holds. Asked for sooner than this, it is saved once there is this much:
/// a clip saved as the recording begins would otherwise hold a single picture.
const LEAST: i64 = 3 * SECOND;

/// What to do about a clip that was asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Answer {
    Save,
    /// Recording has only just begun: a little longer.
    Wait,
    /// Nothing has been recorded, and nothing is being.
    Nothing,
}

/// `ready` is how much is recorded; `front`, whether the game is in front and so being recorded;
/// `waited`, how long ago the clip was asked for.
fn answer(ready: i64, front: bool, waited: Duration) -> Answer {
    match (ready, front) {
        (r, _) if r >= LEAST => Answer::Save,
        (_, true) if waited < Duration::from_secs(8) => Answer::Wait,
        // The game was left, or won't be recorded: what there is, if it is worth having.
        (r, _) if r >= SECOND / 2 => Answer::Save,
        _ => Answer::Nothing,
    }
}

struct Recorder {
    tmp: PathBuf,
    pieces: VecDeque<Piece>,
    next_id: u64,
    /// The first piece of the long recording, while one is being made.
    long_from: Option<(u64, Instant)>,
    rec: Option<Rec>,
    /// What the pieces there are were recorded as: ones of another shape can't be joined to them.
    shape: Option<(video::Shape, Vec<Voice>)>,
    jobs: Vec<Job>,
    /// How many times in a row recording broke off.
    broke: u32,
    state: State,
}

impl Recorder {
    fn new(tmp: PathBuf) -> Self {
        Self { tmp, pieces: VecDeque::new(), next_id: 0, long_from: None, rec: None, shape: None, jobs: Vec::new(), broke: 0, state: State::default() }
    }

    fn open(&mut self, cfg: &ClipsCfg, game: &str) -> windows::core::Result<()> {
        let screen = video::Screen::open(screen_in_front())?;
        let to = video::fit(screen.w, screen.h, cfg.max_height);
        let fps = if cfg.fps <= 30 { 30 } else { 60 };
        let origin = Instant::now();
        // All there is to hear comes first: other players play the first sound track alone.
        // Discord, and everything but Discord, come after it for the editor to choose from.
        let voices: Vec<Voice> = [(cfg.sound, Voice::All), (cfg.mic, Voice::Mic), (cfg.sound, Voice::Rest), (cfg.sound, Voice::Discord)].into_iter().filter(|v| v.0).map(|v| v.1).collect();
        let sounds = voices.iter().map(|v| (audio::Listener::start(*v), tape::Tape::new(origin))).collect();
        let shape = video::Shape { from: (screen.w, screen.h), to, fps, bits_per_second: bit_rate(cfg.quality, to, fps) };
        let now = Some((shape, voices));
        if self.shape.is_some() && self.shape != now {
            // The screen's size changed: what there is of a long recording is saved, and a new one begun.
            if self.long_from.is_some() {
                self.end_long(cfg, game);
                self.long_from = Some((self.next_id, Instant::now()));
            }
            self.pieces.clear();
        }
        self.shape = now;
        self.rec = Some(Rec { screen, shape, sounds, open: None, next: None, ended: None });
        Ok(())
    }

    /// Closes the piece being written and keeps it. Closing a file takes a moment, so that is
    /// done on the side and the next piece's pictures aren't missed.
    fn close_piece(&mut self) {
        let Some(rec) = self.rec.as_mut() else { return };
        rec.hear();
        let Some(open) = rec.open.take().filter(|o| o.frames > 0) else { return };
        let length = open.frames * SECOND / rec.shape.fps as i64;
        rec.ended = Some(open.began + Duration::from_nanos(length as u64 * 100));
        let (writer, files) = (open.writer, open.files.clone());
        let _ = std::thread::Builder::new().name("padloom-clip-close".into()).spawn(move || files.close(writer.finish().is_ok()));
        self.pieces.push_back(Piece { id: open.id, files: open.files, began: open.began, length });
    }

    /// Stops recording: the screen and the sound are let go of. Pieces already made are kept.
    fn close(&mut self) {
        if self.rec.is_none() {
            return;
        }
        self.close_piece();
        // The last of the sound is still on its way.
        std::thread::sleep(Duration::from_millis(40));
        if let Some(mut rec) = self.rec.take() {
            rec.hear();
            if let Some(next) = rec.next.take() {
                drop(next.making.join());
            }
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
            }
        }
    }

    fn ready(&self) -> i64 {
        let open = self.rec.as_ref().and_then(|r| r.open.as_ref().map(|o| o.frames * SECOND / r.shape.fps as i64)).unwrap_or(0);
        self.pieces.iter().map(|p| p.length).sum::<i64>() + open
    }

    /// Joins pieces into a video in the clips folder, in the background.
    fn write_out(&mut self, pieces: Vec<Piece>, from: i64, game: &str, long: bool, beep: bool) {
        if pieces.is_empty() {
            return;
        }
        let dir = folder();
        let _ = std::fs::create_dir_all(&dir);
        let voices = self.shape.as_ref().map(|s| s.1.clone()).unwrap_or_default();
        // What was held goes with it, taken now: the recorder soon lets go of the oldest.
        let held = inputs::so_far();
        let out = dir.join(format!("{} {}{}.mp4", file_name(game), stamp(), if long { " recording" } else { "" }));
        let made = std::thread::Builder::new().name("padloom-clip-save".into()).spawn(move || {
            // The last of the sound arrives a moment after it was heard.
            std::thread::sleep(Duration::from_millis(80));
            let (length, sounds) = put_together(&pieces, &voices, from, &out).inspect_err(|_| {
                let _ = std::fs::remove_file(&out);
            })?;
            // A clip begins at a picture a video can start from, a little before it was asked to.
            let whole: i64 = pieces.iter().map(|p| p.length).sum();
            let from = (whole - length).clamp(0, from);
            let marks = marks_in(&pieces, from, Vec::from(lock(&MARKS).clone()).as_slice());
            if !marks.is_empty() {
                notes::change(&out, |a| a.marks = marks);
            }
            let id = tag::new_id();
            inputs::keep(&out, &id, &inputs::taken(&held, &pieces, from));
            let _ = tag::write(&out, &tag::Tag { id, sounds });
            inputs::forget(&out);
            Ok(out)
        });
        self.jobs.extend(made.ok().map(|made| Job { made, long, beep }));
    }

    /// Hears what came of the videos being put together. `wait` waits for them all.
    fn finish_jobs(&mut self, wait: bool) {
        for i in (0..self.jobs.len()).rev() {
            if !wait && !self.jobs[i].made.is_finished() {
                continue;
            }
            let Job { made, long, beep } = self.jobs.remove(i);
            match made.join().unwrap_or_else(|_| Err(windows::core::Error::empty())) {
                Ok(out) => {
                    self.state.saved = Some((out, Instant::now()));
                    self.state.changes += 1;
                    self.state.trouble = None;
                    crate::toast::show(if long { "Recording saved" } else { "Clip saved" });
                    if beep {
                        unsafe { windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0) };
                    }
                }
                Err(e) => {
                    self.state.trouble = Some(tf!("The clip could not be saved: {}", e.message()));
                    crate::toast::show("The clip could not be saved");
                }
            }
        }
    }

    fn save_clip(&mut self, cfg: &ClipsCfg, game: &str) {
        self.close_piece();
        let lengths: Vec<i64> = self.pieces.iter().map(|p| p.length).collect();
        let (first, into) = last_stretch(&lengths, cfg.seconds as i64 * SECOND);
        let pieces = self.pieces.iter().skip(first).cloned().collect();
        self.write_out(pieces, into, game, false, cfg.beep);
    }

    fn end_long(&mut self, cfg: &ClipsCfg, game: &str) {
        let Some((from, _)) = self.long_from.take() else { return };
        self.close_piece();
        let pieces = self.pieces.iter().filter(|p| p.id >= from).cloned().collect();
        self.write_out(pieces, 0, game, true, cfg.beep);
    }

    /// Names the next piece and has its file made ready.
    fn prepare(&mut self) {
        let (id, tmp) = (self.next_id, self.tmp.clone());
        let Some(rec) = self.rec.as_mut() else { return };
        let files = Arc::new(Scrap::new(&tmp, id, rec.sounds.len()));
        let (card, shape, to) = (rec.screen.card(), rec.shape, files.video.clone());
        if let Ok(making) = std::thread::Builder::new().name("padloom-clip-next".into()).spawn(move || video::Writer::create(&to, &card, shape)) {
            rec.next = Some(Next { id, files, making });
            self.next_id += 1;
        }
    }

    /// One frame's worth of recording: waits for its moment, then writes the picture and any sound.
    fn frame(&mut self) -> windows::core::Result<()> {
        if self.rec.as_ref().is_some_and(|r| r.open.as_ref().is_some_and(|o| o.began.elapsed() >= PIECE)) {
            self.close_piece();
        }
        let (opening, preparing) = match &self.rec {
            // Making a file ready takes a few pictures' time, so the next one is made well ahead.
            Some(r) => (r.open.is_none(), r.next.is_none() && r.open.as_ref().is_none_or(|o| o.began.elapsed() >= PIECE / 8)),
            None => return Ok(()),
        };
        if preparing {
            self.prepare();
        }
        let Some(rec) = self.rec.as_mut() else { return Ok(()) };
        if opening {
            let Some(Next { id, files, making }) = rec.next.take() else { return Err(windows::core::Error::empty()) };
            let writer = making.join().unwrap_or_else(|_| Err(windows::core::Error::empty()))?;
            // The sound runs on from one piece to the next, so their times must too.
            let now = Instant::now();
            let began = rec.ended.take().filter(|e| now.saturating_duration_since(*e) < Duration::from_millis(250)).unwrap_or(now);
            for ((_, tape), path) in rec.sounds.iter_mut().zip(&files.sounds) {
                let first = tape.at(began);
                let _ = tape.turn(path, first);
            }
            rec.open = Some(Open { id, files, writer, began, frames: 0 });
        }
        let fps = rec.shape.fps as i64;
        let step = SECOND / fps;
        let Some(open) = rec.open.as_mut() else { return Ok(()) };
        // The next picture's own moment. Waiting for the one after it, as this once did, left
        // out one in every few.
        let due = open.began + Duration::from_nanos(open.frames as u64 * 1_000_000_000 / fps as u64);
        rec.screen.look(due.saturating_duration_since(Instant::now()).as_millis() as u32)?;
        let now = Instant::now();
        if now < due {
            std::thread::sleep(due - now);
        }
        if rec.screen.has_picture() {
            // Frames are numbered by the clock, so a slow moment leaves a gap and not a drift.
            // The first is always the piece's beginning.
            let n = if open.frames == 0 { 0 } else { (open.began.elapsed().as_nanos() as i64 * fps / 1_000_000_000).max(open.frames) };
            open.writer.picture(&rec.screen, n * step, step)?;
            open.frames = n + 1;
        }
        rec.hear();
        Ok(())
    }
}

/// Whether there is anything to hear in a file of plain samples.
fn heard(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|b| b.chunks_exact(2).any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 24))
}

/// Joins pieces into one video that begins `from` into the first of them. Gives its length and
/// what its sound tracks hold: Discord has one only where it was heard.
fn put_together(pieces: &[Piece], voices: &[Voice], from: i64, out: &Path) -> windows::core::Result<(i64, Vec<Voice>)> {
    video::start_media()?;
    let good: Vec<(usize, &Piece)> = pieces.iter().enumerate().filter(|(_, p)| p.files.settled()).collect();
    let videos: Vec<join::Part> = good.iter().map(|(i, p)| join::Part { path: p.files.video.clone(), from: if *i == 0 { from } else { 0 }, to: i64::MAX }).collect();
    let of = |v: Voice| voices.iter().position(|x| *x == v);
    let talk = of(Voice::Discord).is_some_and(|n| good.iter().any(|(_, p)| p.files.sounds.get(n).is_some_and(|s| heard(s))));
    let kept: Vec<usize> = (0..voices.len()).filter(|n| talk || !matches!(voices[*n], Voice::Rest | Voice::Discord)).collect();
    let sounds: Vec<Vec<PathBuf>> = good.iter().map(|(_, p)| kept.iter().filter_map(|n| p.files.sounds.get(*n).cloned()).collect()).collect();
    let length = join::join_with_sound(&videos, &sounds, out)?;
    Ok((length, kept.iter().map(|n| voices[*n]).collect()))
}

fn run() {
    let tmp = std::env::temp_dir().join("Padloom-clips");
    // Pieces left by a run that was cut short.
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    // What was kept for clips long gone, looked for once each time Padloom starts.
    let _ = std::thread::Builder::new().name("padloom-clip-tidy".into()).spawn(|| inputs::tidy(&library().into_iter().map(|c| c.path).collect::<Vec<_>>()));
    let mut r = Recorder::new(tmp);
    // Waits as short as a picture need a finer clock than Windows keeps by itself.
    unsafe { windows::Win32::Media::timeBeginPeriod(1) };
    if let Err(e) = video::start_media() {
        r.state.trouble = Some(tf!("Windows' video parts could not be started: {}", e.message()));
        *lock(&STATE) = Some(r.state);
        return;
    }
    let mut checked = Instant::now() - Duration::from_secs(1);
    let (mut game, mut front): (Option<String>, bool) = (None, false);
    let mut was: Option<ClipsCfg> = None;
    let mut told = Instant::now();
    // When a clip was asked for that hasn't been saved yet.
    let mut asked: Option<Instant> = None;
    loop {
        let want = lock(&WANT).clone();
        if checked.elapsed() >= Duration::from_millis(500) {
            checked = Instant::now();
            game = want.as_ref().and_then(|_| crate::platform::running_game());
            // Looking at the scoreboard with the mouse is a part of the game.
            front = game.is_some() && (crate::platform::foreground_is_game() || crate::siege::hand::in_front());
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
                r.pieces.clear();
            }
        }
        r.finish_jobs(false);
        let name = game.clone().unwrap_or_else(|| "Clip".into());
        // The game was closed, or clips switched off: a long recording ends there, and the rest goes.
        if game.is_none() && (r.rec.is_some() || !r.pieces.is_empty()) {
            let cfg = want.clone().or(was.clone()).unwrap_or_default();
            r.close();
            r.end_long(&cfg, r.state.game.clone().as_deref().unwrap_or("Clip"));
            r.pieces.clear();
        }
        was = want.clone().or(was);
        r.state.game = game.clone().or(r.state.game.take().filter(|_| false));
        if SAVE.swap(false, Ordering::AcqRel) {
            asked = Some(asked.unwrap_or_else(Instant::now));
        }
        let long = LONG.swap(false, Ordering::AcqRel);
        match (&want, game.is_some()) {
            (Some(cfg), true) => {
                if let Some(since) = asked {
                    match answer(r.ready(), front, since.elapsed()) {
                        Answer::Save => {
                            asked = None;
                            // In a recording in full, the moment is marked too.
                            if r.long_from.is_some() {
                                mark(false);
                            }
                            r.save_clip(cfg, &name);
                        }
                        Answer::Wait => {}
                        Answer::Nothing => {
                            asked = None;
                            crate::toast::show("Nothing to clip yet: go to your game first");
                        }
                    }
                }
                if long {
                    if r.long_from.is_some() {
                        r.end_long(cfg, &name);
                    } else {
                        r.close_piece();
                        let first = r.rec.as_ref().and_then(|x| x.next.as_ref()).map_or(r.next_id, |n| n.id);
                        r.long_from = Some((first, Instant::now()));
                        crate::toast::show("Recording in full");
                    }
                }
                if front {
                    if r.rec.is_none() {
                        if let Err(e) = r.open(cfg, &name) {
                            r.state.trouble = Some(tf!("The screen could not be recorded: {}", e.message()));
                            std::thread::sleep(Duration::from_secs(1));
                        }
                    }
                    if r.rec.is_some() {
                        match r.frame() {
                            Ok(()) => {
                                if r.rec.as_ref().and_then(|x| x.open.as_ref()).is_some_and(|o| o.frames > 60) {
                                    r.broke = 0;
                                    r.state.trouble = None;
                                }
                            }
                            // The screen changed under it (a new size, full screen on or off): open
                            // it again. If that goes on, say so rather than look as if it records.
                            Err(e) => {
                                r.close();
                                r.broke += 1;
                                if r.broke >= 4 {
                                    r.state.trouble = Some(tf!("The screen could not be recorded: {}", e.message()));
                                }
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
                if asked.take().is_some() {
                    crate::toast::show("No game is running to clip");
                }
                r.state.doing = Doing::NoGame;
                r.state.ready = 0.0;
                std::thread::sleep(Duration::from_millis(300));
            }
            (None, _) => {
                asked = None;
                r.state.doing = Doing::Off;
                r.state.ready = 0.0;
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        // What is held is kept for as far back as the pieces go, and only while one is being made.
        let back = |cfg: &ClipsCfg| if r.long_from.is_some() { Duration::MAX } else { Duration::from_secs(cfg.seconds as u64 + 15) };
        inputs::record(want.as_ref().filter(|cfg| cfg.overlay && r.rec.is_some()).map(|cfg| (cfg.overlay_keys, back(cfg))));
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
        let mut r = Recorder::new(tmp.clone());
        let knob = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u32>().ok());
        let cfg = ClipsCfg { enabled: true, seconds: (secs * 0.75) as u32, max_height: knob("PADLOOM_CLIP_H").unwrap_or(1080), mic: std::env::var("PADLOOM_CLIP_MIC").is_ok(), fps: knob("PADLOOM_CLIP_FPS").unwrap_or(60), ..Default::default() };
        r.open(&cfg, "test")?;
        let shape = r.rec.as_ref().map(|x| x.shape);
        let began = Instant::now();
        while began.elapsed().as_secs_f32() < secs {
            r.frame()?;
        }
        r.close();
        let lengths: Vec<i64> = r.pieces.iter().map(|p| p.length).collect();
        let (first, into) = last_stretch(&lengths, cfg.seconds as i64 * SECOND);
        let parts: Vec<Piece> = r.pieces.iter().skip(first).cloned().collect();
        let t = Instant::now();
        let voices = r.shape.as_ref().map(|s| s.1.clone()).unwrap_or_default();
        let (length, sounds) = put_together(&parts, &voices, into, out)?;
        let mut said = format!("{shape:?}\nsounds {sounds:?} of {voices:?}\npieces {lengths:?}, from piece {first} at {into}\njoined: {} in {:?}, {:?}, {} bytes\n", join::clock(length), t.elapsed(), join::info(out)?, std::fs::metadata(out).map(|m| m.len()).unwrap_or(0));
        let (w, h, rgba) = join::picture(out, length * 3 / 4)?;
        said += &format!("picture {w}x{h} saved: {}", image::RgbaImage::from_raw(w as u32, h as u32, rgba).is_some_and(|i| i.save(out.with_extension("png")).is_ok()));
        drop((r, parts));
        // Only once it is empty.
        let _ = std::fs::remove_dir(tmp);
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
    fn moments_are_found_again_in_the_clip() {
        let t = Instant::now();
        let after = |s: f32| t + Duration::from_secs_f32(s);
        let piece = |n: u64| Piece { id: n, files: Arc::new(Scrap::new(&std::env::temp_dir().join("Padloom-none"), n, 0)), began: after(4.0 * n as f32), length: 4 * SECOND };
        let marks = [(after(0.5), true), (after(1.5), true), (after(5.0), false), (after(9.0), true)];
        // A clip that begins a second into the first piece, of two pieces.
        let found = marks_in(&[piece(0), piece(1)], SECOND, &marks);
        let near = |a: i64, b: f32| (a - (b * SECOND as f32) as i64).abs() < 10;
        assert!(found.len() == 2 && near(found[0].at, 0.5) && found[0].score && near(found[1].at, 4.0) && !found[1].score, "{found:?}");
    }

    #[test]
    fn a_clip_asked_for_too_soon_waits_for_something_to_hold() {
        let now = Duration::ZERO;
        // The recording has only just begun: one picture is no clip.
        assert_eq!(answer(SECOND / 60, true, now), Answer::Wait);
        assert_eq!(answer(0, true, now), Answer::Wait);
        assert_eq!(answer(LEAST, true, now), Answer::Save);
        assert_eq!(answer(30 * SECOND, false, now), Answer::Save);
        // The game was left meanwhile: a second is worth keeping, a picture isn't.
        assert_eq!(answer(SECOND, false, now), Answer::Save);
        assert_eq!(answer(SECOND / 60, false, now), Answer::Nothing);
        // It doesn't wait for ever where the screen can't be recorded.
        assert_eq!(answer(0, true, Duration::from_secs(9)), Answer::Nothing);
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

    #[test]
    fn discord_has_a_track_only_where_it_was_heard() {
        use save::tests::{reel, scratch};
        let voices = [Voice::All, Voice::Mic, Voice::Rest, Voice::Discord];
        let pieces = |talk: i16| -> Vec<Piece> {
            (0..2u64).map(|n| {
                let dir = scratch(&format!("pieces {talk}")).with_extension("");
                std::fs::create_dir_all(&dir).unwrap();
                let files = Scrap::new(&dir, n, voices.len());
                reel(&files.video, 30, 30, 0);
                for (v, path) in voices.iter().zip(&files.sounds) {
                    let loud = if *v == Voice::Discord { if n == 1 { talk } else { 0 } } else { 4000 };
                    std::fs::write(path, (0..96_000).flat_map(|i| (if i / 100 % 2 == 0 { loud } else { -loud }).to_le_bytes()).collect::<Vec<u8>>()).unwrap();
                }
                files.close(true);
                Piece { id: n, files: Arc::new(files), began: Instant::now(), length: SECOND }
            }).collect()
        };
        for (talk, want) in [(0, vec![Voice::All, Voice::Mic]), (3000, voices.to_vec())] {
            let out = scratch(&format!("put together {talk}.mp4"));
            let (length, had) = put_together(&pieces(talk), &voices, 0, &out).unwrap();
            assert_eq!((had.clone(), join::info(&out).unwrap().sounds as usize), (want, had.len()));
            assert!((length - 2 * SECOND).abs() < SECOND / 10, "{length}");
        }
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
