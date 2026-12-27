//! Writes down what was said in a clip. The microphone's own track is listened to on this PC, by
//! a speech model that is brought in once when captions are first wanted; no sound is sent
//! anywhere. Only the stretches where someone talks are gone through, a little under half a
//! minute at a time, and each is shown as soon as it is written.

use super::captions::{self, Fix, Line, Said, plain};
use super::sound::{POINT, Sound, Track};
use super::tag::Voice;
use super::video::SECOND;
use super::voice::{self, RATE, Talk};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What was written down for a clip.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Spoken {
    pub lines: Vec<Line>,
    /// All of the clip was gone through. Otherwise it is begun again.
    pub done: bool,
}

/// The speech models there are to choose from.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Model {
    Quick,
    #[default]
    Careful,
}

impl Model {
    pub const ALL: [Model; 2] = [Model::Careful, Model::Quick];

    pub fn file(self) -> &'static str {
        match self {
            Model::Quick => "ggml-base-q5_1.bin",
            Model::Careful => "ggml-small-q5_1.bin",
        }
    }

    pub fn bytes(self) -> u64 {
        match self {
            Model::Quick => 59_707_625,
            Model::Careful => 190_085_487,
        }
    }

    fn sha(self) -> &'static str {
        match self {
            Model::Quick => "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
            Model::Careful => "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        }
    }

    pub fn path(self) -> PathBuf {
        crate::storage::root().join("speech").join(self.file())
    }

    /// Whether it is on this PC. It is given its name only once all of it was there and right.
    pub fn here(self) -> bool {
        std::fs::metadata(self.path()).is_ok_and(|m| m.len() == self.bytes())
    }

    /// This one, or the other where only that is on this PC.
    pub fn ready(self) -> Option<Model> {
        [self].into_iter().chain(Self::ALL).find(|m| m.here())
    }
}

/// A model on its way here.
#[derive(Default)]
struct Coming {
    model: Mutex<Option<Model>>,
    got: AtomicU64,
    stop: AtomicBool,
    trouble: Mutex<Option<String>>,
}

static COMING: Coming = Coming { model: Mutex::new(None), got: AtomicU64::new(0), stop: AtomicBool::new(false), trouble: Mutex::new(None) };

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The model being brought in, and how much of it is here, 0 to 1.
pub fn coming() -> Option<(Model, f32)> {
    let model = (*lock(&COMING.model))?;
    Some((model, COMING.got.load(Ordering::Relaxed) as f32 / model.bytes() as f32))
}

/// Why the last one didn't come.
pub fn trouble() -> Option<String> {
    lock(&COMING.trouble).clone()
}

pub fn stop_bringing() {
    COMING.stop.store(true, Ordering::Relaxed);
}

/// Brings a model in from where it is published. `wake` is called as it goes and at the end.
pub fn bring(model: Model, wake: impl Fn() + Send + 'static) {
    {
        let mut now = lock(&COMING.model);
        if now.is_some() {
            return;
        }
        *now = Some(model);
    }
    COMING.got.store(0, Ordering::Relaxed);
    COMING.stop.store(false, Ordering::Relaxed);
    *lock(&COMING.trouble) = None;
    let done = std::thread::Builder::new().name("padloom-speech-model".into()).spawn(move || {
        let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}", model.file());
        let r = crate::updater::stream(&url).and_then(|from| fetch(from, model.bytes(), model.sha(), &model.path(), &wake));
        *lock(&COMING.trouble) = r.err().filter(|_| !COMING.stop.load(Ordering::Relaxed));
        *lock(&COMING.model) = None;
        wake();
    });
    if done.is_err() {
        *lock(&COMING.model) = None;
    }
}

/// Writes what comes in to a file that gets its name once all of it is there and is what it
/// should be.
fn fetch(mut from: impl Read, bytes: u64, sha: &str, to: &Path, wake: &dyn Fn()) -> Result<(), String> {
    let part = to.with_extension("part");
    let unwritten = |e: std::io::Error| tf!("The speech model could not be saved: {e}");
    let mut run = || -> Result<(), String> {
        std::fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).map_err(unwritten)?;
        let mut file = std::fs::File::create(&part).map_err(unwritten)?;
        let (mut hash, mut block, mut got) = (Sha256::new(), vec![0; 256 * 1024], 0u64);
        loop {
            let n = match from.read(&mut block) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(tf!("Download failed: {e}")),
            };
            got += n as u64;
            if COMING.stop.load(Ordering::Relaxed) || got > bytes {
                break;
            }
            hash.update(&block[..n]);
            file.write_all(&block[..n]).map_err(unwritten)?;
            COMING.got.store(got, Ordering::Relaxed);
            wake();
        }
        file.sync_all().map_err(unwritten)?;
        drop(file);
        let is: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != bytes || is != sha {
            return Err("The download didn't come through whole. Try it again".into());
        }
        std::fs::rename(&part, to).map_err(unwritten)
    };
    let r = run();
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r
}

/// A piece of a word as a speech model writes it, with its times counted from where the sound
/// it was given begins.
#[derive(Clone, PartialEq, Debug)]
pub struct Token {
    /// Not always whole letters: some are written in two pieces.
    pub text: Vec<u8>,
    pub from: i64,
    pub to: i64,
    /// How sure it is, 0 to 1.
    pub sure: f32,
}

/// What a speech model wrote for a stretch of sound.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Sentence {
    pub tokens: Vec<Token>,
    /// How likely it is that nobody said anything there.
    pub silent: f32,
}

/// Something that writes down speech.
pub trait Ear {
    /// `hint` is text that may come up. `going` is told how far along it is, and says whether to
    /// go on.
    fn hear(&mut self, pcm: &[f32], hint: &str, going: &mut dyn FnMut(f32) -> bool) -> Result<Vec<Sentence>, String>;
}

/// Where in a microphone's track someone talks, from how loud each hundredth of a second is.
fn talking(wave: &[u8]) -> Vec<(i64, i64)> {
    // What is there all the time is the room.
    let mut sorted = wave.to_vec();
    sorted.sort_unstable();
    let room = sorted.get(sorted.len() / 5).copied().unwrap_or(0) as u32;
    let enough = (room * 5 / 2 + 1).clamp(3, 60) as u8;
    // People get quieter towards the end of what they say, so what is just above the room belongs
    // to it as well, as long as some of it is loud.
    let some = (room + (enough as u32).saturating_sub(room).div_ceil(3).max(1)).min(enough as u32) as u8;
    // A little before and after belongs to it, and short pauses are part of talking.
    const ROUND: usize = 22;
    const APART: usize = 50;
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for (i, v) in wave.iter().enumerate().filter(|(_, v)| **v >= some) {
        let loud = (*v >= enough) as usize;
        match out.last_mut() {
            Some(l) if i <= l.1 + APART => (l.1, l.2) = (i, l.2 + loud),
            _ => out.push((i, i, loud)),
        }
    }
    // A click is not a word.
    let time = |n: usize| n as i64 * SECOND / 100;
    out.into_iter().filter(|(.., loud)| *loud >= 8).map(|(a, b, _)| (time(a.saturating_sub(ROUND)), time((b + ROUND).min(wave.len())))).collect()
}

/// Whether there is a voice in a stretch of sound, and not only keys, breath or knocks: a vowel
/// hums at one pitch for a while, and those don't.
fn voiced(pcm: &[f32]) -> bool {
    // Half the detail is plenty, and leaves the clatter out.
    let low: Vec<f32> = pcm.chunks_exact(2).map(|c| c[0] + c[1]).collect();
    const RATE_LOW: usize = RATE / 2;
    const LONG: usize = RATE_LOW * 32 / 1000;
    const STEP: usize = RATE_LOW / 100;
    // As low as a deep voice, and as high as a shout.
    const LAGS: std::ops::Range<usize> = RATE_LOW / 450..RATE_LOW / 70;
    let frames = low.len().saturating_sub(LONG + LAGS.end) / STEP;
    let power = |at: usize| low[at..at + LONG].iter().map(|v| v * v).sum::<f32>();
    let mut loud: Vec<f32> = (0..frames).map(|f| power(f * STEP)).collect();
    let powers = loud.clone();
    loud.sort_by(f32::total_cmp);
    let enough = loud.get(loud.len() * 9 / 10).copied().unwrap_or(0.0) * 0.04;
    let (mut run, mut missed) = (0, 0);
    for (f, own) in powers.iter().enumerate() {
        let at = f * STEP;
        let hums = *own > enough.max(1e-7) && LAGS.clone().any(|lag| {
            let with: f32 = low[at..at + LONG].iter().zip(&low[at + lag..]).map(|(a, b)| a * b).sum();
            with > 0.0 && with * with > 0.4 * own * power(at + lag)
        });
        (run, missed) = if hums { (run + 1, 0) } else if missed == 0 && run > 0 { (run, 1) } else { (0, 0) };
        if run >= 9 {
            return true;
        }
    }
    false
}

/// The most that is listened to at once: a speech model takes in half a minute.
const AT_ONCE: i64 = 28 * SECOND;
/// The quiet put between two stretches.
const BETWEEN: i64 = SECOND * 3 / 10;

/// Puts stretches together into as few goes as they fit in. One that is too long by itself is
/// parted where it is quietest near the end of what fits.
fn goes(stretches: &[(i64, i64)], wave: &[u8]) -> Vec<Vec<(i64, i64)>> {
    let mut out: Vec<Vec<(i64, i64)>> = Vec::new();
    let mut long = 0;
    for &(mut from, to) in stretches {
        while to - from > AT_ONCE {
            let at = |t: i64| ((t / (SECOND / 100)) as usize).min(wave.len());
            let (a, b) = (at(from + AT_ONCE * 2 / 3), at(from + AT_ONCE));
            let loud = |i: usize| wave[i.saturating_sub(5)..(i + 5).min(wave.len())].iter().map(|v| *v as u32).sum::<u32>();
            let cut = (a..b).min_by_key(|i| loud(*i)).map_or(from + AT_ONCE, |i| i as i64 * SECOND / 100);
            out.push(vec![(from, cut)]);
            from = cut;
            long = AT_ONCE;
        }
        match out.last_mut() {
            Some(go) if long + BETWEEN + to - from <= AT_ONCE => {
                go.push((from, to));
                long += BETWEEN + to - from;
            }
            _ => {
                out.push(vec![(from, to)]);
                long = to - from;
            }
        }
    }
    out
}

/// The sound of a go: its stretches one after another with a little quiet between them.
fn sound_of(track: &Track, go: &[(i64, i64)]) -> Vec<f32> {
    let mut pcm = Vec::new();
    for (n, (from, to)) in go.iter().enumerate() {
        if n > 0 {
            pcm.resize(pcm.len() + (BETWEEN as usize * RATE).div_ceil(SECOND as usize), 0.0);
        }
        pcm.extend(track.speech(*from, *to));
    }
    pcm
}

/// When in the clip a moment of a go is.
fn in_clip(go: &[(i64, i64)], at: i64) -> i64 {
    let mut before = 0;
    for (n, (from, to)) in go.iter().enumerate() {
        let long = to - from;
        if at < before + long + BETWEEN / 2 || n + 1 == go.len() {
            return from + (at - before).clamp(0, long);
        }
        before += long + BETWEEN;
    }
    at
}

/// Puts the pieces a speech model writes together into words.
fn words(tokens: &[Token]) -> Vec<Said> {
    let mut out: Vec<Said> = Vec::new();
    let mut open: Vec<u8> = Vec::new();
    let mut began = 0;
    for t in tokens {
        if open.is_empty() {
            began = t.from;
        }
        open.extend(&t.text);
        // Half a letter waits for its other half.
        let Ok(text) = std::str::from_utf8(&open) else {
            if open.len() > 8 {
                open.clear();
            }
            continue;
        };
        let new = text.starts_with(' ') || out.is_empty();
        for (n, w) in captions::words_of(text).into_iter().enumerate() {
            match out.last_mut() {
                // The rest of a word, or the mark after it.
                Some(last) if n == 0 && !new && captions::words_of(&format!("{}{w}", last.text)).len() == 1 => {
                    last.text.push_str(&w);
                    if w.chars().any(char::is_alphanumeric) {
                        last.to = last.to.max(t.to);
                    }
                }
                _ => out.push(Said { text: w, from: began, to: t.to.max(began), ..Default::default() }),
            }
        }
        open.clear();
    }
    // One begins no sooner than the one before, and lasts long enough to be seen.
    for i in 0..out.len() {
        let next = out.get(i + 1).map_or(i64::MAX, |w| w.from);
        let w = &mut out[i];
        w.to = w.to.clamp(w.from + SECOND / 20, next.max(w.from + SECOND / 20));
        let end = w.to;
        if let Some(n) = out.get_mut(i + 1) {
            n.from = n.from.max(end.min(n.from + SECOND / 10));
        }
    }
    out
}

/// What a speech model wrote, without what nobody said: it is made to write, and does so over
/// noise too.
pub(super) fn sensible(sentences: Vec<Sentence>) -> Vec<Said> {
    let mut out = Vec::new();
    let mut was = String::new();
    let mut again = 0;
    for s in sentences {
        let sure = s.tokens.iter().map(|t| t.sure).sum::<f32>() / s.tokens.len().max(1) as f32;
        if sure < 0.32 || s.silent > 0.6 && sure < 0.55 {
            continue;
        }
        let mut words = words(&s.tokens);
        // "[music]", "(laughs)" and the like are about the sound, not in it.
        let mut within = false;
        words.retain(|w| {
            within |= w.text.starts_with(['[', '(', '*', '♪']);
            let keep = !within && w.text.chars().any(char::is_alphanumeric);
            within &= !w.text.trim_end_matches(['.', ',', '!', '?']).ends_with([']', ')', '*', '♪']);
            keep
        });
        let text = plain(&captions::joined(words.iter().map(|w| w.text.as_str())));
        again = if text == was { again + 1 } else { 0 };
        // Stuck on one sentence.
        if again >= 2 || text.is_empty() {
            continue;
        }
        // What it learned to put under films with nobody talking. Said for real, it is surer of it.
        const PHANTOM: [&str; 12] = ["thank you", "thanks", "you", "bye", "thanks for watching", "thank you for watching", "thank you very much", "the end", "please subscribe", "subtitles by", "music by", "amara org"];
        let first = s.tokens.first().map_or(0.0, |t| t.sure);
        if first < 0.45 && PHANTOM.iter().any(|p| text == *p || p.contains(' ') && text.starts_with(p)) {
            continue;
        }
        was = text;
        out.extend(words);
    }
    out
}

/// Names people say in Siege that a speech model doesn't expect. The ones that are everyday words
/// ("Smoke", "Castle") need no help.
const SIEGE: &str = "Kapkan, Tachanka, Glaz, Fuze, Jäger, Caveira, Capitão, Hibana, Valkyrie, Mira, Lesion, Ela, Zofia, Dokkaebi, Maestro, Alibi, Kaid, Mozzie, Nøkk, Wamai, Goyo, Amaru, Kali, Iana, Oryx, Melusi, Aruni, Azami, Solis, Fenrir, Tubarão, defuser";

/// What may come up in a clip: the game, what its players say, and the words learned. The last
/// ones count the most.
fn hint(game: Option<&str>) -> String {
    let known = voice::known(|l| l.names().into_iter().take(40).map(str::to_string).collect::<Vec<_>>());
    let own = game.filter(|g| crate::replay::is_siege(g)).map(|_| SIEGE.to_string());
    let all: Vec<String> = game.map(str::to_string).into_iter().chain(own).chain(known.into_iter().rev()).collect();
    if all.is_empty() { String::new() } else { format!("{}.", all.join(", ")) }
}

/// Goes through a microphone's track and hands on the lines of each go as they are written.
fn listen(track: &Track, ear: &mut dyn Ear, game: Option<&str>, going: &mut dyn FnMut(f32) -> bool, give: &mut dyn FnMut(Vec<Line>)) -> Result<(), String> {
    let wave = track.wave();
    let mut talk = talking(&wave);
    talk.retain(|(from, to)| voiced(&track.speech(*from, *to)));
    let goes = goes(&talk, &wave);
    let all = goes.len().max(1) as f32;
    for (n, go) in goes.iter().enumerate() {
        let pcm = sound_of(track, go);
        let wrote = ear.hear(&pcm, &hint(game), &mut |part| going((n as f32 + part.clamp(0.0, 1.0)) / all))?;
        if !going((n + 1) as f32 / all) {
            return Ok(());
        }
        let mut words = sensible(wrote);
        voice::known(|l| l.put_right(&Talk::new(&pcm), &mut words));
        for w in &mut words {
            (w.from, w.to) = (in_clip(go, w.from), in_clip(go, w.to));
            w.to = w.to.max(w.from + 1);
        }
        give(captions::lines(words));
    }
    Ok(())
}

/// Where the microphone is among a clip's sound tracks.
pub fn mic(sound: &Sound) -> Option<&Track> {
    sound.voices.iter().position(|v| *v == Voice::Mic).and_then(|n| sound.tracks.get(n))
}

#[derive(Default)]
struct Shared {
    lines: Mutex<Vec<Line>>,
    /// How far along it is, as the bits of an f32.
    part: AtomicU32,
    done: AtomicBool,
    stop: AtomicBool,
    trouble: Mutex<Option<String>>,
}

/// A clip being listened to. It stops when this is let go of.
pub struct Job {
    s: Arc<Shared>,
}

impl Job {
    pub fn start(path: &Path, game: Option<String>, model: Model, wake: impl Fn() + Send + 'static) -> Self {
        Self::with(path, game, move || super::whisper::open(model, &model.path()), wake)
    }

    pub fn with(path: &Path, game: Option<String>, open: impl FnOnce() -> Result<Box<dyn Ear>, String> + Send + 'static, wake: impl Fn() + Send + 'static) -> Self {
        let s = Arc::new(Shared::default());
        let (t, sound) = (s.clone(), Sound::of(path));
        let made = std::thread::Builder::new().name("padloom-captions".into()).spawn(move || {
            // Playing the clip, and anything else going on, comes first.
            crate::platform::go_quietly();
            let stopped = || t.stop.load(Ordering::Relaxed);
            while !sound.done() {
                if stopped() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let r = match mic(&sound) {
                Some(track) => open().and_then(|mut ear| {
                    let mut going = |part: f32| {
                        t.part.store(part.to_bits(), Ordering::Relaxed);
                        wake();
                        !stopped()
                    };
                    listen(track, &mut *ear, game.as_deref(), &mut going, &mut |lines| lock(&t.lines).extend(lines))
                }),
                None => Ok(()),
            };
            *lock(&t.trouble) = r.err();
            t.done.store(true, Ordering::Release);
            wake();
        });
        if made.is_err() {
            s.done.store(true, Ordering::Release);
        }
        Self { s }
    }

    /// How far along it is, 0 to 1.
    pub fn part(&self) -> f32 {
        f32::from_bits(self.s.part.load(Ordering::Relaxed))
    }

    pub fn done(&self) -> bool {
        self.s.done.load(Ordering::Acquire)
    }

    pub fn trouble(&self) -> Option<String> {
        lock(&self.s.trouble).clone()
    }

    /// The lines written since the last time.
    pub fn take(&self) -> Vec<Line> {
        std::mem::take(&mut *lock(&self.s.lines))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.s.stop.store(true, Ordering::Relaxed);
    }
}

/// A line that says something else now that a word is known: as it was, and as it is.
pub type Turned = (Line, Line);

/// Learns from what was put right in a clip, and goes over the rest of it for the same words.
/// Gives how many words were learned, and the lines that say something else for it.
fn lesson(track: &Track, fixes: &[Fix], lines: &[Line]) -> (usize, Vec<Turned>) {
    let round = |from: i64, to: i64| {
        let began = (from - voice::ROUND).max(0);
        (began, Talk::new(&track.speech(began, to + voice::ROUND)))
    };
    let mut learned = 0;
    for f in fixes {
        let (began, talk) = round(f.from, f.to);
        learned += voice::known(|l| l.learn(&talk, began, f)) as usize;
    }
    if learned == 0 {
        return (0, Vec::new());
    }
    let mut out = Vec::new();
    for line in lines {
        // What was put right by hand is as it should be.
        if fixes.iter().any(|f| f.from < line.to() && line.from() < f.to) || line.words.iter().any(|w| !w.heard.is_empty() && !w.known) {
            continue;
        }
        let (began, talk) = round(line.from(), line.to());
        let mut words: Vec<Said> = line.words.iter().map(|w| Said { from: w.from - began, to: w.to - began, ..w.clone() }).collect();
        voice::known(|l| l.put_right(&talk, &mut words));
        for w in &mut words {
            (w.from, w.to) = (w.from + began, w.to + began);
        }
        if words != line.words {
            out.push((line.clone(), Line { words }));
        }
    }
    (learned, out)
}

/// Does that in the background.
pub struct Lesson {
    got: Arc<Mutex<Option<(usize, Vec<Turned>)>>>,
    pub path: PathBuf,
}

impl Lesson {
    pub fn start(path: &Path, fixes: Vec<Fix>, lines: Vec<Line>, wake: impl Fn() + Send + 'static) -> Self {
        let got = Arc::new(Mutex::new(None));
        let (to, sound) = (got.clone(), Sound::of(path));
        let _ = std::thread::Builder::new().name("padloom-voice".into()).spawn(move || {
            crate::platform::go_quietly();
            while !sound.done() {
                std::thread::sleep(Duration::from_millis(20));
            }
            let r = mic(&sound).map(|t| lesson(t, &fixes, &lines)).unwrap_or_default();
            *lock(&to) = Some(r);
            wake();
        });
        Self { got, path: path.to_path_buf() }
    }

    pub fn take(&self) -> Option<(usize, Vec<Turned>)> {
        lock(&self.got).take()
    }
}

const _: () = assert!(POINT == super::audio::RATE as usize / 100);

#[cfg(test)]
pub mod tests {
    use super::super::save::tests::scratch;
    use super::*;

    /// Writes down whatever it is told to for each go, whatever it is given.
    pub struct Made(pub Vec<Vec<Sentence>>);

    impl Ear for Made {
        fn hear(&mut self, _: &[f32], _: &str, going: &mut dyn FnMut(f32) -> bool) -> Result<Vec<Sentence>, String> {
            going(0.5);
            if self.0.is_empty() { Err("Nothing more".into()) } else { Ok(self.0.remove(0)) }
        }
    }

    /// A sentence said at a steady pace from a moment on, three words a second.
    pub fn sentence(text: &str, from: i64) -> Sentence {
        let each = SECOND * 3 / 10;
        Sentence { tokens: text.split_inclusive(' ').enumerate().map(|(n, w)| Token { text: format!(" {}", w.trim()).into_bytes(), from: from + n as i64 * each, to: from + n as i64 * each + each * 9 / 10, sure: 0.9 }).collect(), silent: 0.0 }
    }

    fn token(text: &[u8], from: i64, to: i64) -> Token {
        Token { text: text.to_vec(), from: from * SECOND / 10, to: to * SECOND / 10, sure: 0.8 }
    }

    /// All of it with a real clip, a real speech model and a computer's voices. Set `PADLOOM_SPEECH`
    /// and `PADLOOM_SAY` as for `whisper::tests::it_writes_what_is_said`.
    #[test]
    #[ignore = "needs a speech model"]
    fn a_clip_is_heard_and_learned_from() {
        use super::super::{save::Film, tag, video};
        let (models, say) = (std::env::var("PADLOOM_SPEECH").unwrap(), std::env::var("PADLOOM_SAY").unwrap());
        let voice = std::env::var("PADLOOM_VOICE").unwrap_or("zira_0".into());
        let path = scratch("spoken.mp4");
        // Sentences with quiet between them, in a room that hums a little, over a game's sound.
        let (mut mic, mut truth) = (vec![0f32; 48_000], Vec::new());
        for c in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            let wav = std::fs::read(format!("{say}/{voice}_{c}.wav")).unwrap();
            let from = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            let pcm: Vec<f32> = wav[from..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32).collect();
            let began = mic.len() as i64 * SECOND / 48_000;
            truth.extend(std::fs::read_to_string(format!("{say}/{voice}_{c}.txt")).unwrap().lines().map(|l| l.trim_start_matches('\u{feff}').split_once(' ').unwrap()).map(|(t, w)| (began + t.parse::<i64>().unwrap(), plain(w))));
            mic.extend(pcm.windows(2).flat_map(|w| [w[0], w[0] + (w[1] - w[0]) / 3.0, w[0] + (w[1] - w[0]) * 2.0 / 3.0]).map(|v| v * 0.5));
            mic.resize(mic.len() + 96_000, 0.0);
        }
        truth.sort();
        let mut seed = 7u32;
        for (i, v) in mic.iter_mut().enumerate() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v += (i as f32 * 0.0065).sin() * 30.0 + (seed >> 16) as f32 / 65_536.0 * 60.0 - 30.0;
        }
        video::start_media().unwrap();
        let film = Film::create(&path, (320, 180), (10, 1), 400_000, 2).unwrap();
        for (n, part) in mic.chunks(4800).enumerate() {
            let at = n as i64 * SECOND / 10;
            film.picture(&[90; 320 * 180 * 3 / 2], at, SECOND / 10).unwrap();
            let own: Vec<[i16; 2]> = part.iter().map(|v| [*v as i16; 2]).collect();
            film.sound(0, &own.iter().enumerate().map(|(i, v)| [v[0] / 2 + ((i / 40 % 2) as i16 * 3000 - 1500); 2]).collect::<Vec<_>>(), at).unwrap();
            film.sound(1, &own, at).unwrap();
        }
        film.finish().unwrap();
        tag::write(&path, &tag::Tag { id: tag::new_id(), sounds: vec![Voice::All, Voice::Mic] }).unwrap();

        let model = if std::env::var_os("PADLOOM_CAREFUL").is_some() { Model::Careful } else { Model::Quick };
        let file = Path::new(&models).join(model.file());
        let listened = |game: Option<&str>| {
            let (began, file) = (std::time::Instant::now(), file.clone());
            let job = Job::with(&path, game.map(str::to_string), move || super::super::whisper::open(model, &file), || ());
            while !job.done() {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(job.trouble(), None);
            let lines = job.take();
            eprintln!("{} s heard in {:.1?}", mic.len() / 48_000, began.elapsed());
            lines.iter().for_each(|l| eprintln!("  {:5.1} {}", l.from() as f32 / 1e7, l.text()));
            lines
        };
        let right = |lines: &[Line]| {
            let words: Vec<(i64, String)> = lines.iter().flat_map(|l| &l.words).map(|w| (w.from, plain(&w.text))).collect();
            let found = truth.iter().filter(|(t, w)| words.iter().any(|(at, x)| x == w && (at - t).abs() < SECOND / 2)).count();
            eprintln!("{found} of {} words; Kapkan is said {} times and written {}", truth.len(), truth.iter().filter(|t| t.1 == "kapkan").count(), words.iter().filter(|w| w.1 == "kapkan").count());
            found
        };
        let game = std::env::var("PADLOOM_GAME").ok();
        let mut lines = listened(game.as_deref());
        let before = right(&lines);
        assert!(before * 100 > truth.len() * 85);
        // The first name it got wrong is typed over.
        let names: Vec<i64> = truth.iter().filter(|(_, w)| w == "kapkan").map(|(t, _)| *t).collect();
        let at = lines.iter().position(|l| l.from() <= names[0] + SECOND / 4 && l.to() > names[0]).unwrap();
        let now = lines[at].words.iter().filter(|w| (w.from..w.to).contains(&(names[0] + SECOND / 5))).map(|w| w.text.clone()).collect::<Vec<_>>().join(" ");
        eprintln!("it wrote {now:?} for the first name");
        let after = std::env::var("PADLOOM_TYPED").unwrap_or_else(|_| lines[at].text().replace(&now, "Kapkan"));
        let fixes = lines[at].change(&after);
        eprintln!("{fixes:?}");
        let lesson = Lesson::start(&path, fixes, lines.clone(), || ());
        let (learned, turned) = loop {
            match lesson.take() {
                Some(l) => break l,
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        eprintln!("learned {learned}, put right:");
        for (was, is) in turned {
            eprintln!("  {} -> {}", was.text(), is.text());
            *lines.iter_mut().find(|l| **l == was).unwrap() = is;
        }
        right(&lines);
        // And the next time, it is known from the start.
        right(&listened(game.as_deref()));
    }

    /// Keys, breath and hum with nobody talking: nothing is to be written, whatever the hint is.
    #[test]
    #[ignore = "needs a speech model"]
    fn nothing_is_made_of_noise() {
        let models = std::env::var("PADLOOM_SPEECH").unwrap();
        for model in Model::ALL {
            let mut ear = super::super::whisper::open(model, &Path::new(&models).join(model.file())).unwrap();
            for kind in ["keys", "thocks", "breath", "silence"] {
                let pcm = noise(kind);
                let wrote = ear.hear(&pcm, &hint(Some("Rainbow Six Siege")), &mut |_| true).unwrap();
                let raw: Vec<String> = wrote.iter().map(|s| format!("{:.2} {:?}", s.silent, s.tokens.iter().map(|t| (String::from_utf8_lossy(&t.text).into_owned(), t.sure)).collect::<Vec<_>>())).collect();
                let left = captions::joined(sensible(wrote).iter().map(|w| w.text.as_str()));
                eprintln!("{model:?} {kind}: {left:?} of {raw:?}");
                assert!(!voiced(&pcm), "nor is it listened to at all");
            }
        }
    }

    #[test]
    fn pieces_of_words_are_put_together() {
        let w = words(&[token(b" I", 0, 1), token(b"'m", 1, 2), token(b" on", 2, 4), token(b" Kap", 4, 6), token(b"kan", 6, 8), token(b".", 8, 9), token(b" No", 9, 11), token(b"!", 11, 12)]);
        assert_eq!(w.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["I'm", "on", "Kapkan.", "No!"]);
        assert_eq!((w[2].from, w[2].to), (SECOND * 4 / 10, SECOND * 8 / 10));
        // A letter written in two pieces, and a language without spaces.
        let e = "é".as_bytes();
        assert_eq!(words(&[token(b" caf", 0, 1), token(&e[..1], 1, 2), token(&e[1..], 2, 3), token(b" ok", 3, 4)]).iter().map(|w| w.text.clone()).collect::<Vec<_>>(), ["café", "ok"]);
        assert_eq!(words(&[token("今日".as_bytes(), 0, 2), token("は".as_bytes(), 2, 3), token("。".as_bytes(), 3, 4)]).iter().map(|w| w.text.clone()).collect::<Vec<_>>(), ["今", "日", "は。"]);
    }

    #[test]
    fn what_nobody_said_is_left_out() {
        let mut noise = sentence("Thank you.", 0);
        noise.silent = 0.8;
        noise.tokens.iter_mut().for_each(|t| t.sure = 0.4);
        let said = sensible(vec![noise, sentence("[music playing] go go", 0), sentence("(laughs)", 0), sentence("stuck here", 0), sentence("stuck here", 0), sentence("stuck here", 0), sentence("stuck here", 0)]);
        assert_eq!(captions::joined(said.iter().map(|w| w.text.as_str())), "go go stuck here stuck here");
        // What it writes over silence is only believed when it is sure.
        let mut film = sentence("Thank you for watching!", 0);
        film.tokens[0].sure = 0.1;
        assert!(sensible(vec![film]).is_empty());
        assert_eq!(sensible(vec![sentence("Thank you!", 0)]).len(), 2);
    }

    /// Twelve seconds of something that isn't talk.
    fn noise(kind: &str) -> Vec<f32> {
        let mut seed = 5u32;
        (0..RATE * 12).map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = (seed >> 16) as f32 / 32_768.0 - 1.0;
            let t = i as f32 / RATE as f32;
            let struck = (-(t * 5.3 % 1.0) * 14.0).exp();
            match kind {
                "keys" => hiss * 0.4 * struck.powi(4) + hiss * 0.002,
                "thocks" => (t * 190.0 * std::f32::consts::TAU).sin() * 0.3 * struck.powi(3) + hiss * 0.2 * struck.powi(5) + hiss * 0.002,
                "breath" => hiss * 0.05 * (t * 1.6).sin().max(0.0),
                _ => 0.0,
            }
        }).collect()
    }

    #[test]
    fn a_voice_is_told_from_noise() {
        for kind in ["keys", "thocks", "breath", "silence"] {
            assert!(!voiced(&noise(kind)), "{kind}");
        }
        // A vowel of a tenth of a second among keys, at the pitch of a deep voice and of a shout.
        for pitch in [85.0, 140.0, 390.0] {
            let mut pcm = noise("keys");
            for (i, v) in pcm.iter_mut().skip(RATE * 3).take(RATE * 15 / 100).enumerate() {
                let t = i as f32 / RATE as f32 * std::f32::consts::TAU * pitch;
                *v += t.sin() * 0.2 + (t * 2.0).sin() * 0.15 + (t * 3.0).sin() * 0.1;
            }
            assert!(voiced(&pcm), "{pitch}");
        }
    }

    #[test]
    fn only_talking_is_listened_to_and_times_come_out_right() {
        let mut wave = vec![1u8; 9000];
        wave[1000..1400].fill(90);
        wave[1430..1600].fill(60);
        wave[3000..3003].fill(200); // a click
        wave[5000..8600].fill(80);
        wave[7500..7510].fill(2);
        let t = talking(&wave);
        let time = |n: i64| n * SECOND / 100;
        assert_eq!(t, [(time(978), time(1621)), (time(4978), time(8621))]);
        // The long one is parted where it is quiet, and nothing is lost.
        let g = goes(&t, &wave);
        assert_eq!(g.len(), 3, "{g:?}");
        let cut = g[1][0].1;
        assert!((time(7498)..time(7512)).contains(&cut), "{cut}");
        assert_eq!((g[1][0].0, g[2][0]), (time(4978), (cut, time(8621))));
        // Short ones share a go, and each moment is found in the clip again.
        let g = goes(&[(0, SECOND), (10 * SECOND, 12 * SECOND)], &wave);
        assert_eq!(g.len(), 1);
        assert_eq!(in_clip(&g[0], SECOND / 2), SECOND / 2);
        assert_eq!(in_clip(&g[0], SECOND + BETWEEN + SECOND), 11 * SECOND);
        assert_eq!(in_clip(&g[0], 9 * SECOND), 12 * SECOND);
        // What trails off is part of it, and something quiet by itself is not talking.
        let mut wave = vec![14u8; 3000];
        wave[1000..1200].fill(60);
        wave[1220..1290].fill(26);
        wave[2000..2100].fill(26);
        assert_eq!(talking(&wave), [(time(978), time(1311))]);
        // Quiet all through: nothing to do.
        assert!(talking(&[0; 500]).is_empty() && talking(&[]).is_empty());
    }

    #[test]
    fn a_model_is_only_there_once_all_of_it_came() {
        let to = scratch("speech").join("model.bin");
        let data = vec![7u8; 700_000];
        let sha: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        let _ = std::fs::remove_file(&to);
        assert!(fetch(&data[..600_000], 700_000, &sha, &to, &|| ()).is_err());
        assert!(fetch(&data[..], 700_000, &"0".repeat(64), &to, &|| ()).is_err());
        assert!(!to.exists() && !to.with_extension("part").exists());
        fetch(&data[..], 700_000, &sha, &to, &|| ()).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), data);
    }
}
