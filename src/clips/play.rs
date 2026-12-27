//! Playing an edit inside Padloom: its pictures, one at a time or at their own pace, and its
//! sound, just as it will be saved. The player reads and draws on threads of its own and hands
//! the window the picture to show, so the window never waits on the disk or the decoder.

use super::audio::RATE;
use super::edit::{Edit, Spot};
use super::look::{Order, Painter, Scene};
use super::read::Reel;
use super::sound::Mix;
use super::video::SECOND;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::Result;

/// A picture to show: red, green, blue, alpha for each dot.
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

enum Cmd {
    Show(Spot),
    Step(i32),
    Play,
    Pause,
}

struct Shared {
    cmds: Mutex<Vec<Cmd>>,
    edit: Mutex<Arc<Edit>>,
    /// Counts up with each change to the edit.
    edits: AtomicU64,
    frame: Mutex<Option<Frame>>,
    /// The moment on screen.
    spot: Mutex<Spot>,
    /// The most dots a picture is drawn with, across and down.
    room: Mutex<(usize, usize)>,
    playing: AtomicBool,
    /// How loud it plays here, out of 100. The saved clip is as loud as the edit says.
    loud: AtomicU32,
    stop: AtomicBool,
    /// Sound follows these: a new number means "start again from `sound_from`".
    sound_run: AtomicU64,
    sound_from: Mutex<i64>,
    /// When the window last drew this player, in milliseconds since it opened.
    seen: AtomicU64,
    opened: Instant,
    trouble: Mutex<Option<String>>,
    repaint: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn edit(&self) -> Arc<Edit> {
        lock(&self.edit).clone()
    }

    fn see(&self) {
        self.seen.store(self.opened.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// An edit open for playing. Dropping it closes the files.
pub struct Player {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Player {
    /// Opens an edit and shows its first picture. `repaint` is called whenever there is a new one.
    pub fn open(edit: Edit, loud: u32, repaint: impl Fn() + Send + Sync + 'static) -> Self {
        let first = edit.spot(0);
        let shared = Arc::new(Shared {
            cmds: Mutex::new(vec![Cmd::Show(first)]),
            edit: Mutex::new(Arc::new(edit)),
            edits: AtomicU64::new(1),
            frame: Mutex::new(None),
            spot: Mutex::new(first),
            room: Mutex::new((1280, 720)),
            playing: AtomicBool::new(false),
            loud: AtomicU32::new(loud),
            stop: AtomicBool::new(false),
            sound_run: AtomicU64::new(0),
            sound_from: Mutex::new(0),
            seen: AtomicU64::new(0),
            opened: Instant::now(),
            trouble: Mutex::new(None),
            repaint: Box::new(repaint),
        });
        let mut threads = Vec::new();
        for (name, sound) in [("padloom-play", false), ("padloom-play-sound", true)] {
            let s = shared.clone();
            threads.extend(std::thread::Builder::new().name(name.into()).spawn(move || {
                let _ = super::video::start_media();
                if sound {
                    let _ = sounds(&s);
                } else if let Err(e) = pictures(&s) {
                    *lock(&s.trouble) = Some(e.message());
                    s.playing.store(false, Ordering::Release);
                    (s.repaint)();
                }
            }));
        }
        Self { shared, threads }
    }

    fn send(&self, cmd: Cmd) {
        lock(&self.shared.cmds).push(cmd);
    }

    /// Plays the edit as it is now from here on.
    pub fn set_edit(&self, edit: &Edit) {
        if **lock(&self.shared.edit) != *edit {
            *lock(&self.shared.edit) = Arc::new(edit.clone());
            self.shared.edits.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// Shows the picture at a moment, and stops there. It can be one that was taken out.
    pub fn show(&self, spot: Spot) {
        self.send(Cmd::Show(spot));
    }

    /// Moves one picture on (1) or back (-1), and stops there.
    pub fn step(&self, by: i32) {
        self.send(Cmd::Step(by));
    }

    pub fn play(&self) {
        self.shared.see();
        self.send(Cmd::Play);
    }

    pub fn pause(&self) {
        self.send(Cmd::Pause);
    }

    pub fn playing(&self) -> bool {
        self.shared.playing.load(Ordering::Acquire)
    }

    pub fn spot(&self) -> Spot {
        *lock(&self.shared.spot)
    }

    pub fn set_loud(&self, loud: u32) {
        self.shared.loud.store(loud, Ordering::Relaxed);
    }

    /// Says how many dots there is room for on screen, so no more are drawn.
    pub fn set_room(&self, w: usize, h: usize) {
        let mut room = lock(&self.shared.room);
        if *room != (w, h) {
            *room = (w, h);
            drop(room);
            self.shared.edits.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn trouble(&self) -> Option<String> {
        lock(&self.shared.trouble).clone()
    }

    /// The newest picture, if there is one the window hasn't taken yet. Asking also tells the
    /// player it is still on show: one nobody has drawn for a second stops playing, so a clip
    /// doesn't play on unseen after its page is left.
    pub fn take_frame(&self) -> Option<Frame> {
        self.shared.see();
        lock(&self.shared.frame).take()
    }

    /// Closes the files, and waits until they are.
    pub fn close(mut self) {
        self.shared.stop.store(true, Ordering::Release);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}

/// What was held at a moment, if the overlay is shown and it was recorded.
pub fn held(edit: &Edit, spot: Spot) -> Option<(super::inputs::Held, super::inputs::Overlay)> {
    let o = edit.overlay();
    let log = super::inputs::of(&edit.clips.get(spot.clip).filter(|_| o.on)?.path)?;
    Some((log.at(spot.at, o.what)?, log.fitted(o)))
}

/// What the edit makes of a moment, but for its dots.
pub fn scene(edit: &Edit, spot: Spot) -> Scene {
    Scene {
        view: edit.view,
        look: edit.look,
        light: edit.light(edit.when(spot)),
        words: edit.words.iter().filter(|w| w.clip == spot.clip && (w.from..w.to).contains(&spot.at)).cloned().collect(),
        held: held(edit, spot),
        said: Some(edit.captions()).filter(|s| s.on).and_then(|s| edit.caption(spot).map(|(line, word)| super::captions::drawn(line, word, &s))),
    }
}

/// The size to draw at: the finished picture's, or smaller where there is no room for it.
fn fit(canvas: (u32, u32), room: (usize, usize)) -> (usize, usize) {
    let (w, h) = (canvas.0 as f32, canvas.1 as f32);
    let k = (room.0 as f32 / w).min(room.1 as f32 / h).min(1.0);
    ((w * k).round().max(2.0) as usize, (h * k).round().max(2.0) as usize)
}

struct Stage<'a> {
    s: &'a Shared,
    painter: Painter,
    /// The clips open now, by their file.
    reels: Vec<(PathBuf, Reel)>,
}

impl Stage<'_> {
    fn reel(&mut self, path: &PathBuf) -> Result<&mut Reel> {
        let i = match self.reels.iter().position(|r| r.0 == *path) {
            Some(i) => i,
            None => {
                if self.reels.len() >= 3 {
                    self.reels.remove(0);
                }
                self.reels.push((path.clone(), Reel::open(path)?));
                self.reels.len() - 1
            }
        };
        Ok(&mut self.reels[i].1)
    }

    /// Draws the picture at a moment and hands it to the window. Gives when it is from and how
    /// long it lasts. `hurry` says something else has been asked for meanwhile.
    fn show(&mut self, edit: &Edit, spot: Spot, told: Spot, hurry: &dyn Fn() -> bool) -> Result<Option<(i64, i64)>> {
        let Some(clip) = edit.clips.get(spot.clip) else { return Ok(None) };
        let room = *lock(&self.s.room);
        let reel = self.reel(&clip.path)?;
        if !reel.go(spot.at, hurry)? {
            return Ok(None);
        }
        let when = reel.at();
        let (w, h) = fit(edit.canvas(), room);
        let scene = scene(edit, spot);
        let mut rgba = Vec::new();
        let i = self.reels.iter().position(|r| r.0 == clip.path).unwrap_or(0);
        let painter = &mut self.painter;
        self.reels[i].1.look(|dots| painter.draw(&dots, &scene, w, h, Order::Rgba, &mut rgba))?;
        *lock(&self.s.frame) = Some(Frame { w, h, rgba });
        *lock(&self.s.spot) = told;
        (self.s.repaint)();
        Ok(when)
    }
}

fn pictures(s: &Shared) -> Result<()> {
    let mut stage = Stage { s, painter: Painter::default(), reels: Vec::new() };
    // While playing: the clock's time and the video's time when playing began.
    let mut run: Option<(Instant, i64)> = None;
    let mut known = 0;
    // The next kept part's first picture, being found ahead of time so the cut is seamless.
    let mut cue: Option<(PathBuf, i64, JoinHandle<Option<Reel>>)> = None;
    let mut last_run = usize::MAX;
    while !s.stop.load(Ordering::Acquire) {
        let edits = s.edits.load(Ordering::Acquire);
        let edit = s.edit();
        let mut cmds = std::mem::take(&mut *lock(&s.cmds));
        // Dragging along the bar asks for many moments: only the last one matters.
        if let Some(last) = cmds.iter().rposition(|c| matches!(c, Cmd::Show(_))) {
            cmds.drain(..last);
        }
        let hurry = || s.stop.load(Ordering::Relaxed) || lock(&s.cmds).iter().any(|c| matches!(c, Cmd::Show(_)));
        let mut start: Option<i64> = None;
        if edits != known {
            known = edits;
            if run.is_some() {
                // Goes on from the moment on screen, which may now be reached at another time.
                start = Some(edit.when(*lock(&s.spot)));
            } else if cmds.is_empty() {
                let spot = *lock(&s.spot);
                stage.show(&edit, spot, spot, &hurry)?;
            }
        }
        for cmd in cmds {
            let stop_playing = |run: &mut Option<(Instant, i64)>| {
                *run = None;
                s.playing.store(false, Ordering::Release);
            };
            match cmd {
                Cmd::Show(spot) => {
                    start = None;
                    stop_playing(&mut run);
                    stage.show(&edit, spot, spot, &hurry)?;
                }
                Cmd::Step(by) => {
                    start = None;
                    stop_playing(&mut run);
                    let spot = *lock(&s.spot);
                    let step = edit.clips.get(spot.clip).map(|c| c.path.clone()).and_then(|p| stage.reel(&p).ok().map(|r| r.at().unwrap_or((spot.at, r.step))));
                    let (at, lasts) = step.unwrap_or((spot.at, SECOND / 60));
                    let to = if by > 0 { at + lasts } else { (at - 1).max(0) };
                    let most = edit.clips.get(spot.clip).map_or(0, |c| c.length - 1).max(0);
                    let to = Spot { at: to.min(most), ..spot };
                    if let Some((at, _)) = stage.show(&edit, to, to, &hurry)? {
                        *lock(&s.spot) = Spot { at, ..to };
                    }
                }
                Cmd::Pause => {
                    start = None;
                    stop_playing(&mut run);
                }
                Cmd::Play => {
                    let from = edit.when(*lock(&s.spot));
                    // Play at the end starts again from the beginning.
                    start = Some(if from + SECOND / 20 >= edit.length() { 0 } else { from });
                }
            }
        }
        if let Some(from) = start {
            // The first picture is found before the clock starts, so nothing is skipped.
            let spot = edit.spot(from);
            stage.show(&edit, spot, spot, &hurry)?;
            *lock(&s.sound_from) = from;
            s.sound_run.fetch_add(1, Ordering::AcqRel);
            s.playing.store(true, Ordering::Release);
            run = Some((Instant::now(), from));
            last_run = usize::MAX;
        }
        let Some((began, from)) = run else {
            std::thread::sleep(Duration::from_millis(6));
            continue;
        };
        if (s.opened.elapsed().as_millis() as u64).saturating_sub(s.seen.load(Ordering::Relaxed)) > 1000 {
            run = None;
            s.playing.store(false, Ordering::Release);
            continue;
        }
        let runs = edit.runs();
        let now = from + (began.elapsed().as_nanos() / 100) as i64;
        let Some((n, r)) = runs.iter().enumerate().find(|(_, r)| now < r.ends()) else {
            // The end: its last picture stays, and Play begins again.
            run = None;
            if let Some(r) = runs.last() {
                *lock(&s.spot) = Spot { clip: r.clip, at: r.to };
            }
            s.playing.store(false, Ordering::Release);
            (s.repaint)();
            continue;
        };
        let spot = Spot { clip: r.clip, at: r.at(now) };
        if n != last_run {
            last_run = n;
            if let Some((path, at, finding)) = cue.take() {
                if let (true, Ok(Some(reel))) = (path == edit.clips[r.clip].path && at == r.from, finding.join()) {
                    stage.reels.retain(|x| x.0 != path);
                    stage.reels.push((path, reel));
                }
            }
        }
        // The next part is looked up a second and a half before it is needed.
        if let Some(next) = runs.get(n + 1).filter(|_| cue.is_none() && r.ends() - now < SECOND * 3 / 2) {
            let (path, at) = (edit.clips[next.clip].path.clone(), next.from);
            let find = path.clone();
            if let Ok(finding) = std::thread::Builder::new().name("padloom-play-next".into()).spawn(move || {
                let mut reel = Reel::open(&find).ok()?;
                reel.go(at, &|| false).ok()?;
                Some(reel)
            }) {
                cue = Some((path, at, finding));
            }
        }
        let shown = stage.show(&edit, spot, spot, &hurry)?;
        // Until the next picture is due, or this part is over.
        let next = shown.map_or(now + SECOND / 60, |(at, lasts)| r.when((at + lasts).min(r.to)).max(now + SECOND / 480)).min(r.ends());
        let due = began + Duration::from_nanos((next - from).max(0) as u64 * 100);
        let wait = due.saturating_duration_since(Instant::now());
        std::thread::sleep(wait.min(Duration::from_millis(40)));
    }
    Ok(())
}

/// Plays the edit's sound through the PC's speakers or headset, in step with the pictures: it
/// starts again from wherever the pictures say whenever they start playing.
fn sounds(s: &Shared) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // Opened up at once, so the wave can be drawn and Play has something to play.
        let mut known = s.edits.load(Ordering::Acquire);
        let mut mix = Mix::new(&s.edit());
        let mut whole = mix.done();
        let format = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let mut speaker: Option<(IAudioClient, IAudioRenderClient, u32)> = None;
        let mut run = 0u64;
        let mut at = 0i64;
        while !s.stop.load(Ordering::Acquire) {
            let edits = s.edits.load(Ordering::Acquire);
            if edits != known || (!whole && mix.done()) {
                known = edits;
                mix = Mix::new(&s.edit());
                whole = mix.done();
            }
            if !s.playing.load(Ordering::Acquire) {
                // Let go of while it isn't needed, so a headset that comes along later is used.
                if let Some((client, ..)) = speaker.take() {
                    let _ = client.Stop();
                }
                std::thread::sleep(Duration::from_millis(8));
                continue;
            }
            let asked = s.sound_run.load(Ordering::Acquire);
            if speaker.is_none() {
                let open = || -> Result<_> {
                    let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
                    // Windows turns the sound into whatever the speakers take.
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 1_200_000, 0, &format, None)?;
                    let room = client.GetBufferSize()?;
                    let render = client.GetService()?;
                    Ok((client, render, room))
                };
                match open() {
                    Ok(o) => speaker = Some(o),
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(300));
                        continue;
                    }
                }
                run = asked.wrapping_sub(1);
            }
            let Some((client, render, room)) = &speaker else { continue };
            let mut fill = || -> Result<()> {
                if asked != run {
                    run = asked;
                    let _ = client.Stop();
                    let _ = client.Reset();
                    at = (*lock(&s.sound_from) as f64 * RATE as f64 / SECOND as f64) as i64;
                }
                let held = client.GetCurrentPadding()?;
                let free = room.saturating_sub(held);
                if free > 0 {
                    let mut got = vec![[0i16; 2]; free as usize];
                    mix.run(at, &mut got);
                    let loud = s.loud.load(Ordering::Relaxed) as i32;
                    let to = render.GetBuffer(free)?.cast::<i16>();
                    for (i, f) in got.iter().enumerate() {
                        to.add(i * 2).write((f[0] as i32 * loud / 100) as i16);
                        to.add(i * 2 + 1).write((f[1] as i32 * loud / 100) as i16);
                    }
                    render.ReleaseBuffer(free, 0)?;
                    at += free as i64;
                }
                if held == 0 {
                    let _ = client.Start();
                }
                Ok(())
            };
            // The speakers can go away (a headset switched off): they are opened again.
            if fill().is_err() {
                speaker = None;
                // From where the pictures are by then.
                *lock(&s.sound_from) = s.edit().when(*lock(&s.spot));
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        if let Some((client, ..)) = &speaker {
            let _ = client.Stop();
        }
        Ok(())
    }
}

/// How a moment in a clip reads to the hundredth of a second: "0:04.25".
pub fn clock(at: i64) -> String {
    let hundredths = (at.max(0) + SECOND / 200) / (SECOND / 100);
    format!("{}:{:02}.{:02}", hundredths / 6000, hundredths / 100 % 60, hundredths % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_reads_to_the_hundredth() {
        assert_eq!(clock(0), "0:00.00");
        assert_eq!(clock(42_500_000), "0:04.25");
        assert_eq!(clock(725 * SECOND + SECOND / 2), "12:05.50");
    }

    #[test]
    fn a_picture_is_drawn_no_bigger_than_there_is_room_for() {
        assert_eq!(fit((1920, 1080), (960, 960)), (960, 540));
        assert_eq!(fit((1080, 1920), (900, 400)), (225, 400));
        assert_eq!(fit((640, 360), (1280, 720)), (640, 360));
    }
}
