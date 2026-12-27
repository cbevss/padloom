//! What was held while a clip was recorded: the controller's buttons, triggers and sticks, and
//! the keys and mouse buttons the overlay shows. It is kept in a small file of its own beside
//! Padloom's settings and drawn over the clip in the editor, wherever it is put. Nothing of it is
//! on screen while playing, and nothing of it is in the clip's file unless it is saved with it.

use super::video::SECOND;
use super::{Piece, tag};
use crate::kbm::{WHEEL_DOWN, WHEEL_UP};
use crate::mapping::PadSnapshot;
use crate::model::{BTN_COUNT, Btn, ControllerKind, KbmSize};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Which of the two is shown.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Device {
    /// Whichever is being used.
    #[default]
    Auto,
    Pad,
    Keys,
}

/// How the overlay sits in the finished picture.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Overlay {
    pub on: bool,
    pub what: Device,
    /// Where its middle is in the frame, 0 to 1 across and down.
    pub x: f32,
    pub y: f32,
    /// How tall it is, as a share of the frame's shorter side.
    pub size: f32,
    /// How solid it is, up to 1.
    pub solid: f32,
    pub keys: KbmSize,
}

impl Default for Overlay {
    fn default() -> Self {
        Self { on: true, what: Device::Auto, x: 0.18, y: 0.82, size: 0.26, solid: 1.0, keys: KbmSize::Gaming }
    }
}

/// How big the overlay can be made.
pub const SIZES: std::ops::RangeInclusive<f32> = 0.1..=0.8;

/// Keys and mouse buttons held, one bit each; the wheel's two turns have the last ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Keys([u64; 5]);

impl Keys {
    pub fn has(&self, vk: u16) -> bool {
        self.0.get(vk as usize / 64).is_some_and(|w| w >> (vk % 64) & 1 == 1)
    }

    pub fn add(&mut self, vk: u16) {
        if let Some(w) = self.0.get_mut(vk as usize / 64) {
            *w |= 1 << (vk % 64);
        }
    }

    pub fn any(&self) -> bool {
        *self != Self::default()
    }

    fn list(&self) -> impl Iterator<Item = u16> + '_ {
        (0..320).filter(|vk| self.has(*vk))
    }
}

/// Everything held at one moment.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Pose {
    /// Which controller: 0 is none, the rest as in [`KINDS`].
    kind: u8,
    buttons: u32,
    triggers: [u8; 2],
    sticks: [[i8; 2]; 2],
    pub keys: Keys,
}

const KINDS: [(ControllerKind, bool); 5] = [(ControllerKind::Xbox, false), (ControllerKind::PlayStation, false), (ControllerKind::PlayStation, true), (ControllerKind::PlayStation4, false), (ControllerKind::Nintendo, false)];

impl Pose {
    pub fn new(pad: Option<(&PadSnapshot, ControllerKind, bool)>, keys: Keys) -> Self {
        let Some((s, kind, edge)) = pad else { return Self { keys, ..Self::default() } };
        Self {
            kind: KINDS.iter().position(|k| *k == (kind, edge)).unwrap_or(0) as u8 + 1,
            buttons: s.buttons.iter().enumerate().fold(0, |all, (i, on)| all | (*on as u32) << i),
            triggers: s.triggers.map(|t| (t.clamp(0.0, 1.0) * 255.0).round() as u8),
            sticks: s.sticks.map(|s| s.map(|v| (v.clamp(-1.0, 1.0) * 127.0).round() as i8)),
            keys,
        }
    }

    /// The controller, and whether it is a DualSense Edge.
    pub fn pad(&self) -> Option<(ControllerKind, bool)> {
        KINDS.get((self.kind as usize).checked_sub(1)?).copied()
    }

    pub fn snapshot(&self) -> PadSnapshot {
        let mut s = PadSnapshot { triggers: self.triggers.map(|t| t as f32 / 255.0), sticks: self.sticks.map(|s| s.map(|v| v as f32 / 127.0)), ..PadSnapshot::default() };
        for (i, b) in s.buttons.iter_mut().enumerate() {
            *b = self.buttons >> i & 1 == 1;
        }
        s
    }

    /// Whether each button, and then each trigger, is held.
    fn parts(&self) -> [bool; PARTS] {
        std::array::from_fn(|i| if i < BTN_COUNT { self.buttons >> i & 1 == 1 } else { self.triggers[i - BTN_COUNT] > 0 })
    }

    fn pad_used(&self) -> bool {
        self.pad().is_some() && crate::engine::in_use(&self.snapshot())
    }

    /// The same buttons and keys: only a stick or a trigger is somewhere else.
    fn only_moved(&self, was: &Self) -> bool {
        (self.kind, self.buttons, self.keys) == (was.kind, was.buttons, was.keys)
    }
}

/// The buttons and the two triggers.
pub const PARTS: usize = BTN_COUNT + 2;

/// How long a press goes on flashing, counted in sixtieths of a second.
pub const FLASH: u8 = 11;

/// What the overlay shows at one moment.
#[derive(Clone, PartialEq, Debug)]
pub struct Held {
    pub kbm: bool,
    pub pose: Pose,
    /// How long each part of the controller has been held, in sixtieths of a second, up to
    /// [`FLASH`]: a press begins with a flash.
    pub since: [u8; PARTS],
}

// While recording.

static LIVE: AtomicBool = AtomicBool::new(false);

struct Tape {
    /// The keys that are kept, and the layout they are of.
    watch: Vec<u16>,
    size: KbmSize,
    steps: VecDeque<(Instant, Pose)>,
    /// How far back is still wanted.
    keep: Duration,
}

static TAPE: Mutex<Tape> = Mutex::new(Tape { watch: Vec::new(), size: KbmSize::Gaming, steps: VecDeque::new(), keep: Duration::ZERO });

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The keys and mouse buttons a layout shows. Only these are ever kept.
pub fn shown_keys(size: KbmSize) -> Vec<u16> {
    let mut keys: Vec<u16> = crate::ui::overlay_keys(size);
    keys.extend([0x01, 0x02, 0x04, 0x05, 0x06, WHEEL_UP, WHEEL_DOWN]);
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// The layouts whose keys are all among those of `most`, smallest first.
pub fn layouts(most: KbmSize) -> &'static [KbmSize] {
    const ALL: [KbmSize; 4] = [KbmSize::Small, KbmSize::Gaming, KbmSize::Full, KbmSize::Complete];
    &ALL[..=ALL.iter().position(|s| *s == most).unwrap_or(1)]
}

/// Told by the recorder: whether a game is being recorded now with what is held, which keys are
/// to be kept, and how far back clips go.
pub fn record(on: Option<(KbmSize, Duration)>) {
    let Some((size, keep)) = on else {
        if LIVE.swap(false, Ordering::AcqRel) {
            // Nothing is held while nothing is looked at.
            put(&mut lock(&TAPE), Instant::now(), Pose::default());
        }
        return;
    };
    let mut tape = lock(&TAPE);
    if !LIVE.load(Ordering::Acquire) || (tape.keep, tape.size) != (keep, size) {
        (tape.watch, tape.size, tape.keep) = (shown_keys(size), size, keep);
        LIVE.store(true, Ordering::Release);
    }
}

fn put(tape: &mut Tape, now: Instant, pose: Pose) {
    if let Some((at, was)) = tape.steps.back() {
        // Sticks are looked at as often as there are pictures; presses always.
        if *was == pose || (pose.only_moved(was) && now.duration_since(*at) < Duration::from_millis(15)) {
            return;
        }
    }
    tape.steps.push_back((now, pose));
    // The last one from before still says what was held then.
    while tape.steps.get(1).is_some_and(|s| now.duration_since(s.0) > tape.keep) {
        tape.steps.pop_front();
    }
}

/// The controller as it is now, given by the engine on every pass. Costs next to nothing while
/// no game is being recorded.
pub fn feed(pad: Option<(&PadSnapshot, ControllerKind, bool)>) {
    if !LIVE.load(Ordering::Acquire) {
        return;
    }
    crate::kbm::observe();
    let mut tape = lock(&TAPE);
    let mut keys = Keys::default();
    tape.watch.iter().filter(|vk| crate::kbm::pressed(**vk)).for_each(|vk| keys.add(*vk));
    put(&mut tape, Instant::now(), Pose::new(pad, keys));
}

/// Everything still kept of what was held lately, and the layout whose keys were looked at.
pub fn so_far() -> (Vec<(Instant, Pose)>, KbmSize) {
    let tape = lock(&TAPE);
    (tape.steps.iter().copied().collect(), tape.size)
}

/// What was held during a video made of these pieces, which begins `from` into the first.
pub(super) fn taken((steps, most): &(Vec<(Instant, Pose)>, KbmSize), pieces: &[Piece], from: i64) -> Log {
    let pieces: Vec<(Instant, i64)> = pieces.iter().map(|p| (p.began, p.length)).collect();
    Log::new(in_clip(&pieces, from, steps), *most)
}

/// `pieces` are when each began and how long it is.
fn in_clip(pieces: &[(Instant, i64)], from: i64, steps: &[(Instant, Pose)]) -> Vec<(i64, Pose)> {
    let mut out: Vec<(i64, Pose)> = Vec::new();
    let mut before = -from;
    for (began, length) in pieces {
        // What was held already as the piece began.
        let first = steps.partition_point(|s| s.0 <= *began);
        let was = first.checked_sub(1).map_or(Pose::default(), |i| steps[i].1);
        let inside = steps[first..].iter().map(|(at, pose)| ((at.duration_since(*began).as_nanos() / 100) as i64, *pose)).take_while(|s| s.0 < *length);
        for (t, pose) in std::iter::once((0, was)).chain(inside) {
            let t = (before + t).max(0);
            match out.last_mut() {
                // Before the video begins, only the last counts.
                Some(last) if last.0 == t => last.1 = pose,
                Some(last) if last.1 == pose => {}
                _ => out.push((t, pose)),
            }
        }
        before += length;
    }
    out
}

/// What was held through a whole clip.
#[derive(PartialEq, Debug, Default)]
pub struct Log {
    /// The layout whose keys were kept: a bigger one would have keys that never light up.
    most: KbmSize,
    /// Each change, and when in the clip it was.
    steps: Vec<(i64, Pose)>,
    /// When the keyboard and mouse were taken up (true), or the controller.
    turns: Vec<(i64, bool)>,
}

impl Log {
    pub fn new(steps: Vec<(i64, Pose)>, most: KbmSize) -> Self {
        let turns = turns(&steps);
        Self { most, steps, turns }
    }

    /// Whether anything was ever pressed.
    pub fn any(&self) -> bool {
        !self.turns.is_empty()
    }

    pub fn has(&self, kbm: bool) -> bool {
        self.steps.iter().any(|s| if kbm { s.1.keys.any() } else { s.1.pad().is_some() })
    }

    /// The layouts it can be shown in, smallest first.
    pub fn layouts(&self) -> &'static [KbmSize] {
        layouts(self.most)
    }

    /// The overlay as it is shown on this clip.
    pub fn fitted(&self, o: Overlay) -> Overlay {
        Overlay { keys: if self.layouts().contains(&o.keys) { o.keys } else { self.most }, ..o }
    }

    /// What is shown at a moment of the clip.
    pub fn at(&self, t: i64, what: Device) -> Option<Held> {
        let kbm = match what {
            Device::Pad => false,
            Device::Keys => true,
            Device::Auto => {
                let n = self.turns.partition_point(|x| x.0 <= t);
                // Before either was touched, the one that is touched first.
                self.turns.get(n.saturating_sub(1))?.1
            }
        };
        let n = self.steps.partition_point(|s| s.0 <= t).max(1);
        let mut pose = self.steps.get(n - 1)?.1;
        if kbm {
            // Only what shows is told apart, so nothing is drawn again for the other's sake.
            return Some(Held { kbm, pose: Pose { keys: pose.keys, ..Pose::default() }, since: [0; PARTS] });
        }
        pose.keys = Keys::default();
        if pose.kind == 0 {
            // The controller was away just then: it is still the one shown.
            pose.kind = self.steps.iter().map(|s| s.1.kind).find(|k| *k > 0)?;
        }
        let mut since = pose.parts().map(|on| if on { FLASH } else { 0 });
        let mut open: Vec<usize> = (0..PARTS).filter(|i| since[*i] > 0).collect();
        const TICK: i64 = SECOND / 60;
        for i in (0..n).rev() {
            if open.is_empty() {
                break;
            }
            let was = i.checked_sub(1).map(|i| self.steps[i].1.parts());
            let ago = ((t - self.steps[i].0) / TICK).clamp(0, FLASH as i64) as u8;
            open.retain(|part| {
                let before = was.is_some_and(|w| w[*part]);
                if !before {
                    since[*part] = ago.max(1);
                }
                before && ago < FLASH
            });
        }
        Some(Held { kbm, pose, since })
    }

    fn write(&self) -> Vec<u8> {
        let mut out = HEAD.to_vec();
        out.push(layouts(self.most).len() as u8);
        out.extend((self.steps.len() as u32).to_le_bytes());
        for (t, p) in &self.steps {
            // A ten-thousandth of a second is close enough, and four bytes hold days of them.
            out.extend(((t / 1000) as u32).to_le_bytes());
            out.push(p.kind);
            out.extend(p.buttons.to_le_bytes());
            out.extend(p.triggers);
            out.extend(p.sticks.as_flattened().iter().map(|v| *v as u8));
            let keys: Vec<u16> = p.keys.list().collect();
            out.push(keys.len() as u8);
            out.extend(keys.iter().flat_map(|k| k.to_le_bytes()));
        }
        out
    }

    fn read(data: &[u8]) -> Option<Self> {
        fn take<const N: usize>(rest: &mut &[u8]) -> Option<[u8; N]> {
            let (first, after) = rest.split_first_chunk::<N>()?;
            *rest = after;
            Some(*first)
        }
        let mut rest = data.strip_prefix(HEAD)?;
        let [most] = take(&mut rest)?;
        let most = *layouts(KbmSize::Complete).get((most as usize).checked_sub(1)?)?;
        let count = u32::from_le_bytes(take(&mut rest)?);
        let mut steps = Vec::new();
        for _ in 0..count {
            let t = u32::from_le_bytes(take(&mut rest)?) as i64 * 1000;
            let [kind] = take(&mut rest)?;
            let buttons = u32::from_le_bytes(take(&mut rest)?);
            let triggers = take(&mut rest)?;
            let [a, b, c, d] = take::<4>(&mut rest)?.map(|v| v as i8);
            let mut keys = Keys::default();
            let [many] = take(&mut rest)?;
            for _ in 0..many {
                keys.add(u16::from_le_bytes(take(&mut rest)?));
            }
            steps.push((t, Pose { kind, buttons, triggers, sticks: [[a, b], [c, d]], keys }));
        }
        steps.is_sorted_by_key(|s| s.0).then(|| Self::new(steps, most))
    }
}

const HEAD: &[u8] = b"Padloom inputs 1\n";

/// When the one in use changed over: the same rule the overlay on screen goes by.
fn turns(steps: &[(i64, Pose)]) -> Vec<(i64, bool)> {
    // A short pause after a change stops it flickering.
    const PAUSE: i64 = SECOND * 6 / 10;
    let mut out: Vec<(i64, bool)> = Vec::new();
    for (i, (t, pose)) in steps.iter().enumerate() {
        let (pad, keys) = (pose.pad_used(), pose.keys.any());
        // Both at once says nothing.
        if pad == keys || out.last().is_some_and(|o| o.1 == keys) {
            continue;
        }
        let t = out.last().map_or(*t, |o| (*t).max(o.0 + PAUSE));
        // Still so once the pause is over.
        if steps.get(i + 1).is_none_or(|next| next.0 > t) {
            out.push((t, keys));
        }
    }
    out
}

// Kept on disk.

/// Where they are kept; a test has a folder of its own.
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn dir() -> PathBuf {
    lock(&DIR).clone().unwrap_or_else(|| crate::storage::root().join("clip inputs"))
}

#[cfg(test)]
pub fn keep_in(folder: PathBuf) {
    *lock(&DIR) = Some(folder);
}

fn file(id: &str) -> Option<PathBuf> {
    // The number comes out of a video file, which anyone can have made.
    (!id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| dir().join(format!("{id}.inputs")))
}

type Read = HashMap<PathBuf, Option<Arc<Log>>>;
static READ: Mutex<Option<Read>> = Mutex::new(None);

/// Keeps what was held during a clip, by the number in its tag.
pub fn keep(clip: &Path, id: &str, log: &Log) {
    if let Some(file) = file(id).filter(|_| log.any()) {
        let _ = crate::storage::write_atomic(&file, &log.write());
    }
    forget(clip);
}

/// What was held during a clip, if that was recorded with it. Read once and remembered.
pub fn of(clip: &Path) -> Option<Arc<Log>> {
    if let Some(found) = lock(&READ).get_or_insert_default().get(clip) {
        return found.clone();
    }
    let log = tag::read(clip).and_then(|t| file(&t.id)).and_then(|f| std::fs::read(f).ok()).and_then(|d| Log::read(&d)).filter(Log::any).map(Arc::new);
    lock(&READ).get_or_insert_default().insert(clip.to_path_buf(), log.clone());
    log
}

/// Has a clip show made-up presses: for pictures of the app.
pub fn pretend(clip: &Path, log: Log) {
    lock(&READ).get_or_insert_default().insert(clip.to_path_buf(), Some(Arc::new(log)));
}

/// The file was written, renamed or taken away: what was known about it no longer holds.
pub fn forget(clip: &Path) {
    lock(&READ).get_or_insert_default().remove(clip);
}

/// Takes away what was kept for clips that are gone. One in the Recycle Bin can still come back,
/// so nothing newer than Windows keeps those for is touched.
pub fn tidy(clips: &[PathBuf]) {
    let Ok(all) = std::fs::read_dir(dir()) else { return };
    let old = |p: &Path| p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(60 * 86_400));
    let old: Vec<PathBuf> = all.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "inputs") && old(p)).collect();
    if old.is_empty() {
        return;
    }
    let there: std::collections::HashSet<PathBuf> = clips.iter().filter_map(|c| file(&tag::read(c)?.id)).collect();
    for p in old.iter().filter(|p| !there.contains(*p)) {
        let _ = std::fs::remove_file(p);
    }
}

/// How the overlay is shown on clips nothing was chosen for: None when it is switched off.
static USUAL: Mutex<Option<Overlay>> = Mutex::new(None);

pub fn set_usual(o: Option<Overlay>) {
    *lock(&USUAL) = o;
}

pub fn usual() -> Overlay {
    lock(&USUAL).unwrap_or(Overlay { on: false, ..Overlay::default() })
}

/// The names of the controller's parts, in the order of [`Held::since`].
pub fn part(i: usize) -> crate::model::Element {
    use crate::model::{Element, Side};
    match i {
        i if i < BTN_COUNT => Element::Button(Btn::ALL[i]),
        i if i == BTN_COUNT => Element::Trigger(Side::Left),
        _ => Element::Trigger(Side::Right),
    }
}

/// A made-up go at a game, for tests and pictures of the app: the keyboard and mouse at first,
/// and the controller from the middle on.
pub fn made_up(length: i64) -> Log {
    let mut steps = Vec::new();
    let half = length / 2;
    let step = SECOND / 60;
    for n in 0..length / step {
        let t = n * step;
        let s = t as f32 / SECOND as f32;
        let beat = |every: f32, from: f32, long: f32| (from..from + long).contains(&(s % every));
        if t < half {
            let mut keys = Keys::default();
            for (vk, on) in [(0x57, beat(2.0, 0.1, 1.5)), (0x41, beat(1.4, 0.5, 0.4)), (0x44, beat(1.4, 0.0, 0.35)), (0xA0, beat(3.0, 0.6, 1.2)), (0x01, beat(0.5, 0.2, 0.15)), (0x02, beat(2.0, 0.3, 1.2)), (0x52, beat(4.0, 2.2, 0.2))] {
                if on {
                    keys.add(vk);
                }
            }
            steps.push((t, Pose::new(None, keys)));
        } else {
            let mut pad = PadSnapshot { triggers: [beat(2.0, 0.2, 1.4) as u8 as f32, beat(0.5, 0.2, 0.2) as u8 as f32], sticks: [[(s * 2.0).sin() * 0.9, 0.6], [(s * 3.1).cos() * 0.5, (s * 2.3).sin() * 0.4]], ..PadSnapshot::default() };
            pad.buttons[Btn::A.index()] = beat(1.1, 0.0, 0.2);
            pad.buttons[Btn::RB.index()] = beat(2.7, 0.4, 0.3);
            pad.buttons[Btn::DUp.index()] = beat(3.3, 1.0, 0.2);
            steps.push((t, Pose::new(Some((&pad, ControllerKind::PlayStation, false)), Keys::default())));
        }
    }
    steps.dedup_by(|b, a| a.1 == b.1);
    Log::new(steps, KbmSize::Gaming)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(vks: &[u16]) -> Pose {
        let mut k = Keys::default();
        vks.iter().for_each(|v| k.add(*v));
        Pose::new(None, k)
    }

    fn pad(buttons: &[Btn]) -> Pose {
        let mut s = PadSnapshot::default();
        buttons.iter().for_each(|b| s.buttons[b.index()] = true);
        Pose::new(Some((&s, ControllerKind::PlayStation, true)), Keys::default())
    }

    #[test]
    fn a_pose_keeps_what_was_held() {
        let mut s = PadSnapshot { triggers: [1.0, 0.5], sticks: [[-1.0, 0.25], [0.0, 1.0]], ..PadSnapshot::default() };
        s.buttons[Btn::Misc1.index()] = true;
        let p = Pose::new(Some((&s, ControllerKind::Nintendo, false)), Keys::default());
        let back = p.snapshot();
        assert_eq!((back.buttons, p.pad()), (s.buttons, Some((ControllerKind::Nintendo, false))));
        assert!((back.triggers[1] - 0.5).abs() < 0.01 && (back.sticks[0][1] - 0.25).abs() < 0.01 && back.sticks[0][0] == -1.0);
        let k = keys(&[0x57, WHEEL_DOWN]).keys;
        assert!(k.has(0x57) && k.has(WHEEL_DOWN) && !k.has(WHEEL_UP) && !k.has(0x58) && !k.has(999));
        assert_eq!(k.list().collect::<Vec<_>>(), [0x57, WHEEL_DOWN]);
        assert_eq!(keys(&[]).pad(), None);
    }

    #[test]
    fn presses_land_where_they_were_in_the_clip() {
        let t = Instant::now();
        let after = |s: f32| t + Duration::from_secs_f32(s);
        let steps = [(after(0.5), keys(&[0x57])), (after(1.5), keys(&[0x57, 0x01])), (after(2.0), keys(&[])), (after(20.5), keys(&[0x20])), (after(21.0), keys(&[]))];
        // Four seconds, then sixteen away from the game, then four more; the clip begins at one.
        let got = in_clip(&[(t, 4 * SECOND), (after(20.0), 4 * SECOND)], SECOND, &steps);
        let near = |a: i64, b: f32| (a - (b * SECOND as f32) as i64).abs() < 100;
        assert_eq!(got.len(), 5, "{got:?}");
        assert!(got[0] == (0, keys(&[0x57])), "held already as it begins");
        assert!(near(got[1].0, 0.5) && got[1].1 == keys(&[0x57, 0x01]) && near(got[2].0, 1.0) && got[2].1 == keys(&[]));
        assert!(near(got[3].0, 3.5) && got[3].1 == keys(&[0x20]) && near(got[4].0, 4.0));
        // Nothing was recorded.
        assert_eq!(in_clip(&[(t, SECOND)], 0, &[]), [(0, Pose::default())]);
        assert!(!Log::new(in_clip(&[(t, SECOND)], 0, &[]), KbmSize::Full).any());
    }

    #[test]
    fn the_device_in_use_is_the_one_shown() {
        let s = |s: f32| (s * SECOND as f32) as i64;
        let log = Log::new(vec![(0, pad(&[])), (s(1.0), keys(&[0x57])), (s(1.2), pad(&[Btn::A])), (s(1.3), pad(&[])), (s(5.0), pad(&[Btn::A])), (s(5.1), pad(&[]))], KbmSize::Gaming);
        // From the beginning, the one used first. A touch of the other right after changes nothing.
        assert_eq!(log.turns, [(s(1.0), true), (s(5.0), false)]);
        let kbm = |t: f32, what| log.at(s(t), what).unwrap().kbm;
        assert!(kbm(0.0, Device::Auto) && kbm(3.0, Device::Auto) && !kbm(5.05, Device::Auto) && !kbm(9.0, Device::Auto));
        assert!(!kbm(3.0, Device::Pad) && kbm(9.0, Device::Keys));
        // One taken up during the pause, and kept in hand, is shown once it is over.
        assert_eq!(turns(&[(0, keys(&[0x57])), (s(0.2), pad(&[Btn::A])), (s(2.0), pad(&[]))]), [(0, true), (s(0.6), false)]);
        // Nothing pressed: nothing to show by itself.
        assert_eq!(Log::new(vec![(0, pad(&[]))], KbmSize::Gaming).at(0, Device::Auto), None);
    }

    #[test]
    fn a_press_flashes_and_settles() {
        let tick = SECOND / 60;
        let log = Log::new(vec![(0, pad(&[Btn::B])), (60 * tick, pad(&[Btn::B, Btn::A])), (62 * tick, pad(&[Btn::B, Btn::A, Btn::X])), (100 * tick, pad(&[]))], KbmSize::Gaming);
        let since = |t: i64, b: Btn| log.at(t * tick, Device::Pad).unwrap().since[b.index()];
        assert_eq!((since(60, Btn::A), since(63, Btn::A), since(63, Btn::X), since(63, Btn::B)), (1, 3, 1, FLASH));
        assert_eq!((since(75, Btn::A), since(100, Btn::A), since(50, Btn::A)), (FLASH, 0, 0));
        // Which keys are held is no business of the controller's picture, nor the other way round.
        assert!(!log.at(60 * tick, Device::Pad).unwrap().pose.keys.any());
        assert_eq!(log.at(60 * tick, Device::Keys).unwrap().pose, Pose::default());
    }

    #[test]
    fn what_was_held_is_read_back_as_it_was_kept() {
        let log = made_up(6 * SECOND);
        let back = Log::read(&log.write()).unwrap();
        assert_eq!(back.steps.len(), log.steps.len());
        assert!(back.steps.iter().zip(&log.steps).all(|(a, b)| a.1 == b.1 && (a.0 - b.0).abs() < 1000));
        assert!(log.has(true) && log.has(false) && back.most == KbmSize::Gaming);
        // A layout with keys that weren't kept isn't offered.
        assert_eq!(log.fitted(Overlay { keys: KbmSize::Complete, x: 0.3, ..Overlay::default() }), Overlay { keys: KbmSize::Gaming, x: 0.3, ..Overlay::default() });
        assert_eq!(log.fitted(Overlay { keys: KbmSize::Small, ..Overlay::default() }).keys, KbmSize::Small);
        // A file cut short or of something else is no log.
        let all = log.write();
        assert!(Log::read(&all[..all.len() - 3]).is_none() && Log::read(b"nonsense").is_none() && Log::read(&[]).is_none());
        // The number is only ever a file's name.
        assert!(file("../config").is_none() && file("").is_none() && file("a1B2").is_some());
    }

    #[test]
    fn it_is_found_by_the_clips_own_number_whatever_the_file_is_called() {
        let dir = std::env::temp_dir().join(format!("padloom-inputs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        keep_in(dir.join("kept"));
        std::fs::create_dir_all(dir.join("kept")).unwrap();
        let (clip, moved) = (dir.join("a.mp4"), dir.join("b.mp4"));
        std::fs::write(&clip, [0, 0, 0, 8, b'f', b't', b'y', b'p']).unwrap();
        assert!(of(&clip).is_none(), "not one of ours");
        let id = tag::new_id();
        tag::write(&clip, &tag::Tag { id: id.clone(), sounds: vec![] }).unwrap();
        keep(&clip, &id, &made_up(2 * SECOND));
        assert!(of(&clip).is_some_and(|l| l.any()));
        std::fs::rename(&clip, &moved).unwrap();
        forget(&clip);
        assert!(of(&moved).is_some() && of(&clip).is_none());
        // Nothing pressed: nothing kept.
        keep(&moved, "abc", &Log::default());
        assert!(!dir.join("kept").join("abc.inputs").exists());
        // Kept for a clip that is gone, but only lately: it could be in the Recycle Bin.
        tidy(&[]);
        assert!(dir.join("kept").join(format!("{id}.inputs")).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_keys_that_show_are_kept() {
        let half = shown_keys(KbmSize::Gaming);
        assert!(half.contains(&0x57) && half.contains(&0x01) && half.contains(&WHEEL_UP));
        // The right side of the keyboard, where most of a word is typed.
        assert!(![0x4Fu16, 0x4C, 0x4E, 0x0D, 0x08].iter().any(|k| half.contains(k)));
        assert!(shown_keys(KbmSize::Full).contains(&0x4F));
        assert_eq!(layouts(KbmSize::Gaming), [KbmSize::Small, KbmSize::Gaming]);
        assert_eq!(layouts(KbmSize::Complete).len(), 4);
        // Each layout shows all the one before it does.
        for w in layouts(KbmSize::Complete).windows(2) {
            let more = shown_keys(w[1]);
            assert!(shown_keys(w[0]).iter().all(|k| more.contains(k)), "{w:?}");
        }
    }

    #[test]
    fn changes_are_kept_and_old_ones_let_go() {
        let mut tape = Tape { watch: Vec::new(), size: KbmSize::Gaming, steps: VecDeque::new(), keep: Duration::from_secs(10) };
        let t = Instant::now();
        let after = |ms: u64| t + Duration::from_millis(ms);
        let stick = |x: f32| Pose::new(Some((&PadSnapshot { sticks: [[x, 0.0]; 2], ..PadSnapshot::default() }, ControllerKind::Xbox, false)), Keys::default());
        put(&mut tape, after(0), stick(0.0));
        put(&mut tape, after(1), stick(0.0));
        put(&mut tape, after(2), stick(0.1));
        assert_eq!(tape.steps.len(), 1, "a stick is looked at sixty times a second");
        put(&mut tape, after(3), pad(&[Btn::A]));
        assert_eq!(tape.steps.len(), 2, "a press at once");
        put(&mut tape, after(5_000), pad(&[]));
        put(&mut tape, after(14_000), pad(&[Btn::B]));
        assert_eq!(tape.steps.len(), 3);
        assert_eq!(tape.steps[0].1, pad(&[Btn::A]), "it was still held ten seconds ago");
    }
}
