//! A clip's sound, opened up once and kept in a temporary file, and mixed as an edit asks: the
//! game, the microphone and music, each as loud as it is set, slowed or sped up with its parts
//! and without changing how high voices are. What is heard and what is saved are the same.

use super::audio::{RATE, Resampler, to_stereo};
use super::edit::Edit;
use super::tag::{self, Voice};
use super::video::SECOND;
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{HSTRING, Result};

/// How many samples one point of the drawn wave stands for: a hundredth of a second.
pub const POINT: usize = RATE as usize / 100;

/// One sound track, opened up: left and right in turn, 48,000 of each a second.
pub struct Track {
    file: File,
    /// How many there are so far.
    ready: AtomicU64,
    /// The loudest sample in each hundredth of a second.
    wave: Mutex<Vec<u8>>,
}

impl Track {
    fn new() -> std::io::Result<Self> {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join("Padloom-clip-sound");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}-{}.pcm", std::process::id(), NUMBER.fetch_add(1, Ordering::Relaxed)));
        // Windows deletes it by itself when Padloom lets go of it, however Padloom ends.
        const DELETE_ON_CLOSE: u32 = 0x0400_0000;
        let file = File::options().read(true).write(true).create_new(true).custom_flags(DELETE_ON_CLOSE).open(path)?;
        Ok(Self { file, ready: AtomicU64::new(0), wave: Mutex::new(Vec::new()) })
    }

    pub fn frames(&self) -> u64 {
        self.ready.load(Ordering::Acquire)
    }

    /// The loudest sample, 0 to 1, from one moment to another.
    pub fn peak(&self, from: i64, to: i64) -> f32 {
        let wave = self.wave.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = ((from.max(0) / (SECOND / 100)) as usize, (to.max(0) / (SECOND / 100)) as usize);
        wave.get(a..(b.max(a) + 1).min(wave.len())).and_then(|w| w.iter().max()).map_or(0.0, |v| *v as f32 / 255.0)
    }

    /// Reads samples from a place on; silence before the beginning and past the end.
    fn read(&self, from: i64, out: &mut [[i16; 2]]) {
        out.fill([0; 2]);
        let have = self.frames() as i64;
        let first = from.max(0);
        let last = (from + out.len() as i64).min(have);
        if first >= last {
            return;
        }
        let into = &mut out[(first - from) as usize..(last - from) as usize];
        // Two 16-bit numbers side by side are four bytes, whatever they say.
        let bytes = unsafe { std::slice::from_raw_parts_mut(into.as_mut_ptr().cast::<u8>(), into.len() * 4) };
        let mut done = 0;
        while done < bytes.len() {
            match self.file.seek_read(&mut bytes[done..], first as u64 * 4 + done as u64) {
                Ok(n) if n > 0 => done += n,
                _ => break,
            }
        }
    }

    /// How loud each hundredth of a second is, 0 to 255.
    pub fn wave(&self) -> Vec<u8> {
        self.wave.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// What is said from one moment to another, as speech is listened to: one side, 16,000
    /// samples a second.
    pub fn speech(&self, from: i64, to: i64) -> Vec<f32> {
        // What is too high for that rate is taken out first, or it would come back as noise.
        const REACH: usize = 24;
        static SOFT: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
        let soft = SOFT.get_or_init(|| {
            let each = |i: i32| {
                let (x, k) = (i as f32, std::f32::consts::PI);
                let sinc = if i == 0 { 1.0 } else { (k * x * 0.31).sin() / (k * x * 0.31) };
                sinc * (0.5 + 0.5 * (k * x / (REACH as f32 + 1.0)).cos())
            };
            let all: Vec<f32> = (-(REACH as i32)..=REACH as i32).map(each).collect();
            let sum: f32 = all.iter().sum();
            all.iter().map(|v| v / sum / 65536.0).collect()
        });
        let count = (frames(to.max(from)) - frames(from)) as usize / 3;
        let mut got = vec![[0i16; 2]; count * 3 + REACH * 2 + 1];
        self.read(frames(from) - REACH as i64, &mut got);
        let one: Vec<f32> = got.iter().map(|s| s[0] as f32 + s[1] as f32).collect();
        (0..count).map(|n| one[n * 3..].iter().zip(soft).map(|(s, k)| s * k).sum()).collect()
    }

    fn push(&self, buffer: &mut std::io::BufWriter<&File>, pcm: &[i16]) -> std::io::Result<()> {
        let bytes = unsafe { std::slice::from_raw_parts(pcm.as_ptr().cast::<u8>(), pcm.len() * 2) };
        buffer.write_all(bytes)?;
        buffer.flush()?;
        let mut at = self.ready.load(Ordering::Relaxed) as usize;
        let mut wave = self.wave.lock().unwrap_or_else(|e| e.into_inner());
        for f in pcm.chunks_exact(2) {
            let loud = (f[0].unsigned_abs().max(f[1].unsigned_abs()) >> 7).min(255) as u8;
            let i = at / POINT;
            if i >= wave.len() {
                wave.push(loud);
            } else {
                wave[i] = wave[i].max(loud);
            }
            at += 1;
        }
        self.ready.store(at as u64, Ordering::Release);
        Ok(())
    }
}

/// Every sound track of a file, opened up in the background.
pub struct Sound {
    pub tracks: Vec<Track>,
    /// What each of them holds.
    pub voices: Vec<Voice>,
    done: AtomicBool,
    dropped: AtomicBool,
}

impl Sound {
    /// Opens a file's sound, or gives it as already open.
    pub fn of(path: &Path) -> Arc<Sound> {
        static OPEN: Mutex<Option<HashMap<PathBuf, Weak<Sound>>>> = Mutex::new(None);
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        let open = open.get_or_insert_with(HashMap::new);
        open.retain(|_, s| s.strong_count() > 0);
        if let Some(s) = open.get(path).and_then(Weak::upgrade) {
            return s;
        }
        let _ = super::video::start_media();
        let streams = streams(path).unwrap_or_default();
        let tracks: Vec<Track> = streams.iter().filter_map(|_| Track::new().ok()).collect();
        let voices = voices(path, tracks.len());
        let s = Arc::new(Sound { tracks, voices, done: AtomicBool::new(false), dropped: AtomicBool::new(false) });
        open.insert(path.to_path_buf(), Arc::downgrade(&s));
        let (weak, path) = (Arc::downgrade(&s), path.to_path_buf());
        let _ = std::thread::Builder::new().name("padloom-clip-sound-open".into()).spawn(move || {
            let _ = super::video::start_media();
            for (n, stream) in streams.iter().enumerate() {
                let _ = open_up(&path, *stream, n, &weak);
            }
            if let Some(s) = weak.upgrade() {
                s.done.store(true, Ordering::Release);
            }
        });
        s
    }

    /// Whether all of it has been opened up.
    pub fn done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
    }
}

fn reader(path: &Path) -> Result<IMFSourceReader> {
    unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None) }
}

/// Which of a file's streams are sound.
fn streams(path: &Path) -> Result<Vec<u32>> {
    let r = reader(path)?;
    let mut out = Vec::new();
    let mut i = 0;
    while let Ok(kind) = unsafe { r.GetNativeMediaType(i, 0) } {
        if unsafe { kind.GetGUID(&MF_MT_MAJOR_TYPE) }.is_ok_and(|g| g == MFMediaType_Audio) {
            out.push(i);
        }
        i += 1;
    }
    Ok(out)
}

/// What each of a file's sound tracks holds. A clip Padloom recorded says so itself; in any
/// other the first is taken to be the game, and what comes after it a voice.
pub fn voices(path: &Path, count: usize) -> Vec<Voice> {
    tag::read(path).map(|t| t.sounds).filter(|s| s.len() == count).unwrap_or_else(|| (0..count).map(|n| if n == 0 { Voice::All } else { Voice::Mic }).collect())
}

fn open_up(path: &Path, stream: u32, n: usize, to: &Weak<Sound>) -> Result<()> {
    unsafe {
        let r = reader(path)?;
        r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        r.SetStreamSelection(stream, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        want.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        r.SetCurrentMediaType(stream, None, &want)?;
        let kind = r.GetCurrentMediaType(stream)?;
        let (rate, channels) = (kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize);
        let mut resample = Resampler::new(rate);
        let mut pcm: Vec<i16> = Vec::new();
        let mut count = 0u32;
        loop {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            r.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            // Nobody wants it any more.
            let Some(sound) = to.upgrade() else { return Ok(()) };
            let track = &sound.tracks[n];
            if let Some(sample) = sample {
                let mut got = Vec::new();
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                to_stereo(std::slice::from_raw_parts(data, len as usize), channels, 2, false, &mut got);
                buffer.Unlock()?;
                let mut got = resample.run(&got);
                // Sound is put where its time says: a gap is silence, an overlap is left out.
                let have = track.frames() as i64 + pcm.len() as i64 / 2;
                let off = (at as f64 * RATE as f64 / SECOND as f64) as i64 - have;
                if off > RATE as i64 / 50 && off < 600 * RATE as i64 {
                    pcm.resize(pcm.len() + off as usize * 2, 0);
                } else if off < -(RATE as i64) / 50 {
                    got.drain(..(-off as usize * 2).min(got.len()));
                }
                pcm.extend(got);
            }
            let ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
            count += 1;
            if !pcm.is_empty() && (ended || count % 24 == 0) {
                let mut buffer = std::io::BufWriter::new(&track.file);
                if track.push(&mut buffer, &pcm).is_err() {
                    return Ok(());
                }
                pcm.clear();
            }
            if ended {
                return Ok(());
            }
        }
    }
}

fn frames(t: i64) -> i64 {
    (t as f64 * RATE as f64 / SECOND as f64).round() as i64
}

/// Slowed or sped-up sound is laid down in short overlapping grains, this far apart.
const HOP: usize = 960;
/// How far a grain may be moved to fall in step with the one before.
const REACH: i64 = 480;

/// One kept part, as the mixer plays it.
struct Lane {
    clip: usize,
    /// Its place in the clip and in the video, counted in samples.
    from: i64,
    to: i64,
    starts: i64,
    ends: i64,
    speed: f64,
    /// For each of the clip's tracks, how far each grain is moved.
    moved: Vec<Vec<i16>>,
}

/// An edit's sound, ready to be mixed from any moment.
pub struct Mix {
    clips: Vec<Arc<Sound>>,
    lanes: Vec<Lane>,
    /// How loud each track of each clip is.
    loud: Vec<Vec<f32>>,
    music: Option<(Arc<Sound>, i64, f32)>,
    fade: [i64; 2],
    length: i64,
}

impl Mix {
    /// Works out an edit's sound. Slowed parts are matched up as far as their sound is open.
    pub fn new(edit: &Edit) -> Self {
        let clips: Vec<Arc<Sound>> = edit.clips.iter().map(|c| Sound::of(&c.path)).collect();
        let lanes: Vec<Lane> = edit.runs().iter().map(|r| {
            let mut lane = Lane { clip: r.clip, from: frames(r.from), to: frames(r.to), starts: frames(r.starts), ends: frames(r.ends()), speed: r.speed as f64, moved: Vec::new() };
            if r.speed != 1.0 {
                lane.moved = clips[r.clip].tracks.iter().map(|t| in_step(t, &lane)).collect();
            }
            lane
        }).collect();
        let music = edit.music.as_ref().map(|m| (Sound::of(&m.path), frames(m.from), m.loud));
        let loud = clips.iter().enumerate().map(|(n, c)| edit.gains(n, &c.voices)).collect();
        Self { clips, loud, music, fade: edit.fade.map(frames), length: lanes.last().map_or(0, |l| l.ends), lanes }
    }

    /// How many samples the video's sound is.
    pub fn length(&self) -> i64 {
        self.length
    }

    /// Whether every sound in it has been opened up.
    pub fn done(&self) -> bool {
        self.clips.iter().chain(self.music.iter().map(|m| &m.0)).all(|s| s.done())
    }

    pub fn silent(&self) -> bool {
        self.music.is_none() && self.clips.iter().all(|c| c.tracks.is_empty())
    }

    /// Mixes the sound from a place in the video on.
    pub fn run(&self, at: i64, out: &mut [[i16; 2]]) {
        let mut sum = vec![[0f32; 2]; out.len()];
        let end = at + out.len() as i64;
        let mut got = Vec::new();
        for lane in self.lanes.iter().filter(|l| l.starts < end && l.ends > at) {
            let (a, b) = (lane.starts.max(at), lane.ends.min(end));
            for (n, track) in self.clips[lane.clip].tracks.iter().enumerate() {
                let loud = self.loud[lane.clip].get(n).copied().unwrap_or(0.0);
                if loud <= 0.0 {
                    continue;
                }
                got.resize((b - a) as usize, [0i16; 2]);
                if lane.speed == 1.0 {
                    track.read(lane.from + a - lane.starts, &mut got);
                } else {
                    grains(track, lane, lane.moved.get(n).map_or(&[], |m| m), a - lane.starts, &mut got);
                }
                // The very ends of a part are softened, so a cut doesn't click.
                for (i, g) in got.iter().enumerate() {
                    let t = a + i as i64;
                    let edge = ((t - lane.starts).min(lane.ends - 1 - t) as f32 / 120.0).min(1.0);
                    let s = &mut sum[(t - at) as usize];
                    s[0] += g[0] as f32 * loud * edge;
                    s[1] += g[1] as f32 * loud * edge;
                }
            }
        }
        if let Some((sound, from, loud)) = &self.music {
            for track in sound.tracks.iter().take(1) {
                got.resize(out.len(), [0i16; 2]);
                track.read(from + at, &mut got);
                for (i, (s, g)) in sum.iter_mut().zip(&got).enumerate() {
                    // Music that goes on past the video goes out over its last second.
                    let left = ((self.length - at - i as i64) as f32 / RATE as f32).clamp(0.0, 1.0);
                    s[0] += g[0] as f32 * loud * left;
                    s[1] += g[1] as f32 * loud * left;
                }
            }
        }
        for (i, (o, s)) in out.iter_mut().zip(&sum).enumerate() {
            let t = at + i as i64;
            let part = |of: i64, long: i64| if long > 0 { (of as f32 / long as f32).clamp(0.0, 1.0) } else { 1.0 };
            let fade = part(t, self.fade[0]).min(part(self.length - t, self.fade[1]));
            *o = s.map(|v| soft(v * fade));
        }
    }
}

/// Keeps loud sounds mixed together from cracking: the last fifth is bent over rather than cut.
fn soft(v: f32) -> i16 {
    const KNEE: f32 = 26_000.0;
    const ROOM: f32 = 32_767.0 - KNEE;
    let a = v.abs();
    let a = if a <= KNEE { a } else { KNEE + ROOM * (1.0 - (-(a - KNEE) / ROOM).exp()) };
    (a.min(32_767.0) * v.signum()) as i16
}

/// Finds, for each grain, the small move that makes it carry on smoothly from the one before.
fn in_step(track: &Track, lane: &Lane) -> Vec<i16> {
    let count = ((lane.ends - lane.starts) as usize).div_ceil(HOP) + 1;
    if (track.frames() as i64) < lane.to.min(lane.from + 1) {
        return Vec::new();
    }
    let mut out: Vec<i16> = vec![0; count];
    // One in four samples is plenty to match a wave by.
    const SKIP: usize = 4;
    const LONG: usize = HOP / SKIP;
    let mut want = vec![[0i16; 2]; HOP];
    let mut around = vec![[0i16; 2]; HOP + 2 * REACH as usize];
    for k in 1..count {
        let near = |k: usize| lane.from + (k as f64 * HOP as f64 * lane.speed) as i64;
        track.read(near(k - 1) + out[k - 1] as i64 + HOP as i64, &mut want);
        track.read(near(k) - REACH, &mut around);
        let mono = |f: &[i16; 2]| f[0] as f32 + f[1] as f32;
        let w: Vec<f32> = want.iter().step_by(SKIP).map(mono).collect();
        let s: Vec<f32> = around.iter().step_by(SKIP).map(mono).collect();
        let mut best = (f32::MIN, REACH as usize / SKIP);
        for off in 0..=2 * REACH as usize / SKIP {
            let part = &s[off..off + LONG];
            let (mut same, mut power) = (0.0, 1.0);
            for (a, b) in w.iter().zip(part) {
                same += a * b;
                power += b * b;
            }
            let score = same / power.sqrt();
            if score > best.0 {
                best = (score, off);
            }
        }
        out[k] = (best.1 as i64 * SKIP as i64 - REACH) as i16;
    }
    out
}

/// Lays down slowed or sped-up sound from a place in a part on.
fn grains(track: &Track, lane: &Lane, moved: &[i16], at: i64, out: &mut [[i16; 2]]) {
    let mut sum = vec![[0f32; 2]; out.len()];
    let mut grain = vec![[0i16; 2]; 2 * HOP];
    let end = at + out.len() as i64;
    // A grain is two hops long and centred on its place, so two overlap everywhere.
    let first = (at / HOP as i64).max(0);
    let last = end / HOP as i64 + 1;
    for k in first..=last {
        let from = lane.from + (k as f64 * HOP as f64 * lane.speed) as i64 + moved.get(k as usize).copied().unwrap_or(0) as i64;
        track.read(from - HOP as i64, &mut grain);
        let begins = k * HOP as i64 - HOP as i64;
        for (i, g) in grain.iter().enumerate() {
            let t = begins + i as i64 - at;
            if t >= 0 && t < out.len() as i64 {
                let w = 0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / HOP as f32).cos();
                sum[t as usize][0] += g[0] as f32 * w;
                sum[t as usize][1] += g[1] as f32 * w;
            }
        }
    }
    for (o, s) in out.iter_mut().zip(&sum) {
        *o = s.map(|v| v.clamp(-32_768.0, 32_767.0) as i16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = SECOND;

    /// A sound of one track made up on the spot.
    fn made(wave: impl Fn(usize) -> i16, seconds: usize) -> Arc<Sound> {
        let t = Track::new().unwrap();
        let pcm: Vec<i16> = (0..seconds * RATE as usize).flat_map(|i| [wave(i); 2]).collect();
        t.push(&mut std::io::BufWriter::new(&t.file), &pcm).unwrap();
        Arc::new(Sound { tracks: vec![t], voices: vec![Voice::All], done: AtomicBool::new(true), dropped: AtomicBool::new(false) })
    }

    fn tone(hz: f64, loud: f64) -> impl Fn(usize) -> i16 {
        move |i| ((i as f64 * hz * std::f64::consts::TAU / RATE as f64).sin() * loud) as i16
    }

    fn mix(edit: &Edit, sound: Arc<Sound>, music: Option<(Arc<Sound>, i64, f32)>) -> Mix {
        let lanes: Vec<Lane> = edit.runs().iter().map(|r| {
            let mut lane = Lane { clip: 0, from: frames(r.from), to: frames(r.to), starts: frames(r.starts), ends: frames(r.ends()), speed: r.speed as f64, moved: Vec::new() };
            if r.speed != 1.0 {
                lane.moved = vec![in_step(&sound.tracks[0], &lane)];
            }
            lane
        }).collect();
        Mix { loud: vec![edit.gains(0, &sound.voices)], clips: vec![sound], music, fade: edit.fade.map(frames), length: lanes.last().map_or(0, |l| l.ends), lanes }
    }

    fn run(m: &Mix, from: f64, seconds: f64) -> Vec<i16> {
        let mut out = vec![[0; 2]; (seconds * RATE as f64) as usize];
        m.run((from * RATE as f64) as i64, &mut out);
        out.iter().map(|f| f[0]).collect()
    }

    /// How often a sound swings up through nothing each second: how high it is.
    fn pitch(pcm: &[i16]) -> f64 {
        pcm.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as f64 * RATE as f64 / pcm.len() as f64
    }

    fn loudest(pcm: &[i16]) -> i16 {
        pcm.iter().map(|v| v.saturating_abs()).max().unwrap_or(0)
    }

    fn edit() -> Edit {
        Edit::new("x".into(), 4 * S, (16, 9))
    }

    #[test]
    fn sound_comes_out_as_it_went_in() {
        let m = mix(&edit(), made(tone(440.0, 9000.0), 4), None);
        let out = run(&m, 1.0, 1.0);
        let want: Vec<i16> = (RATE as usize..2 * RATE as usize).map(tone(440.0, 9000.0)).collect();
        assert_eq!(out, want);
        // The same whichever way it is cut into runs.
        let mut pieces = run(&m, 1.0, 0.37);
        pieces.extend(run(&m, 1.37, 0.63));
        assert_eq!(pieces, want);
        // Nothing past the end.
        assert_eq!(loudest(&run(&m, 4.0, 0.5)), 0);
    }

    #[test]
    fn slowed_sound_stays_as_high_as_it_was() {
        for speed in [0.25, 0.5, 0.75, 1.5, 2.0, 4.0] {
            let mut e = edit();
            e.set_speed(0, 0, speed);
            let m = mix(&e, made(tone(300.0, 9000.0), 4), None);
            assert_eq!(m.length(), (4.0 / speed as f64 * RATE as f64) as i64);
            let out = run(&m, 0.2, 4.0 / speed as f64 - 0.4);
            assert!((pitch(&out) - 300.0).abs() < 8.0, "at {speed}: {}", pitch(&out));
            // No holes and no doubling: every hundredth of a second is about as loud.
            for w in out.chunks_exact(480) {
                assert!((6500..=11_000).contains(&loudest(w)), "at {speed}: {}", loudest(w));
            }
            // In pieces or all at once, the same.
            let mut pieces = run(&m, 0.2, 0.1);
            pieces.extend(run(&m, 0.3, 0.1));
            assert_eq!(pieces[..], out[..9600]);
        }
    }

    #[test]
    fn what_is_taken_out_is_not_heard() {
        // Quiet, then loud, then quiet.
        let sound = made(|i| if (RATE as usize..2 * RATE as usize).contains(&i) { tone(200.0, 20_000.0)(i) } else { tone(200.0, 1000.0)(i) }, 4);
        let mut e = edit();
        e.split(super::super::edit::Spot { clip: 0, at: S });
        e.split(super::super::edit::Spot { clip: 0, at: 2 * S });
        e.set_keep(0, 1, false);
        let m = mix(&e, sound, None);
        assert_eq!(m.length(), 3 * RATE as i64);
        assert!(loudest(&run(&m, 0.0, 3.0)) < 1100);
    }

    #[test]
    fn it_is_as_loud_as_it_is_set_and_never_cracks() {
        let mut e = edit();
        e.loud = [0.5, 1.0];
        let half = loudest(&run(&mix(&e, made(tone(440.0, 10_000.0), 4), None), 1.0, 0.5));
        assert!((4900..=5000).contains(&half), "{half}");
        e.loud = [2.0, 1.0];
        let loud = run(&mix(&e, made(tone(440.0, 30_000.0), 4), None), 1.0, 0.5);
        assert!(loudest(&loud) > 31_000 && loud.windows(2).all(|w| (w[0] as i32 - w[1] as i32).abs() < 12_000));
        e.loud = [0.0, 1.0];
        assert_eq!(loudest(&run(&mix(&e, made(tone(440.0, 10_000.0), 4), None), 1.0, 0.5)), 0);
    }

    #[test]
    fn music_plays_under_it_and_goes_out_at_the_end() {
        let mut e = edit();
        e.loud = [0.0, 0.0];
        let m = mix(&e, made(tone(440.0, 10_000.0), 4), Some((made(tone(100.0, 8000.0), 9), 2 * RATE as i64, 1.0)));
        assert!((7900..=8000).contains(&loudest(&run(&m, 0.0, 1.0))));
        assert!(loudest(&run(&m, 3.9, 0.1)) < 1000);
        e.fade = [2 * S, 0];
        let m = mix(&e, made(tone(440.0, 10_000.0), 4), Some((made(tone(100.0, 8000.0), 9), 0, 1.0)));
        assert!(loudest(&run(&m, 0.0, 0.2)) < 900);
    }

    #[test]
    fn the_wave_shows_where_it_is_loud() {
        let s = made(|i| if i < RATE as usize { 0 } else { 16_000 }, 2);
        assert_eq!(s.tracks[0].peak(0, S / 2), 0.0);
        assert!((s.tracks[0].peak(S + S / 10, S + S / 5) - 0.49).abs() < 0.02);
        assert_eq!(s.tracks[0].peak(9 * S, 10 * S), 0.0);
    }
}
