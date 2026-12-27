//! Learning how the person using this PC says words. When they put a caption right, the sound of
//! what they said there is kept with the word it was. From then on a stretch of a new clip that
//! sounds the same is given that word. It is all worked out and kept on this PC.
//!
//! What is kept of a word isn't the sound itself but its shape: a hundred times a second, how
//! its strength is spread from low to high. Two sayings of a word are laid over each other with
//! one stretched to fit the other, since nobody says a word twice at the same pace.

use super::captions::{Fix, Said, joined, plain, same_word};
use super::video::SECOND;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// The rate speech is listened to at.
pub const RATE: usize = 16_000;
/// A hundredth of a second.
const HOP: usize = RATE / 100;
const WINDOW: usize = 512;
const BANDS: usize = 26;
/// How many numbers say what a moment sounds like, and as many again how it is changing.
const SHAPE: usize = 12;

/// What one hundredth of a second sounds like.
type Moment = [f32; SHAPE * 2];

/// Turns 512 samples into how strong each pitch is in them.
fn spectrum(samples: &[f32]) -> Vec<f32> {
    let mut re = [0f32; WINDOW];
    let mut im = [0f32; WINDOW];
    for (i, s) in samples.iter().take(WINDOW).enumerate() {
        re[(i as u32).reverse_bits() as usize >> (32 - WINDOW.trailing_zeros())] = *s;
    }
    let mut size = 2;
    while size <= WINDOW {
        let turn = -std::f32::consts::TAU / size as f32;
        for from in (0..WINDOW).step_by(size) {
            for k in 0..size / 2 {
                let (s, c) = (turn * k as f32).sin_cos();
                let (a, b) = (from + k, from + k + size / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
            }
        }
        size *= 2;
    }
    (0..=WINDOW / 2).map(|i| re[i] * re[i] + im[i] * im[i]).collect()
}

/// The bands the ear hears in: narrow where it is keen, wide where it isn't.
fn bands() -> &'static [Vec<(usize, f32)>] {
    static MADE: std::sync::OnceLock<Vec<Vec<(usize, f32)>>> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let mel = |hz: f32| 2595.0 * (1.0 + hz / 700.0).log10();
        let hz = |mel: f32| 700.0 * (10f32.powf(mel / 2595.0) - 1.0);
        let (low, high) = (mel(100.0), mel(7000.0));
        let edge = |n: usize| hz(low + (high - low) * n as f32 / (BANDS + 1) as f32) * WINDOW as f32 / RATE as f32;
        (0..BANDS).map(|b| {
            let (a, m, z) = (edge(b), edge(b + 1), edge(b + 2));
            (a.ceil() as usize..=(z.floor() as usize).min(WINDOW / 2)).map(|i| {
                let x = i as f32;
                (i, if x <= m { (x - a) / (m - a).max(0.01) } else { (z - x) / (z - m).max(0.01) })
            }).collect()
        }).collect()
    })
}

/// A stretch of someone talking, as it sounds moment by moment.
pub struct Talk {
    all: Vec<Moment>,
    /// How loud each moment is, and the loudest.
    loud: Vec<f32>,
    most: f32,
    /// How far from each other two moments of it are that have nothing to do with one another.
    /// It differs from one microphone to the next, and says what is near.
    spread: f32,
}

impl Talk {
    pub fn new(pcm: &[f32]) -> Self {
        let (all, loud) = moments(pcm);
        let most = loud.iter().copied().fold(0.0, f32::max);
        let talking: Vec<&Moment> = all.iter().zip(&loud).filter(|(_, l)| **l > most * 0.1).map(|(m, _)| m).collect();
        let pairs = talking.iter().zip(talking.iter().skip(41));
        let spread = pairs.clone().map(|(a, b)| apart(a, b)).sum::<f32>() / pairs.count().max(1) as f32;
        Self { all, loud, most, spread: spread.max(1.0) }
    }

    /// The moments between two times, without the quiet before and after what is said there.
    fn cut(&self, from: i64, to: i64) -> &[Moment] {
        &self.all[self.spoken(from, to)]
    }

    /// Which moments those are.
    fn spoken(&self, from: i64, to: i64) -> std::ops::Range<usize> {
        let at = |t: i64| ((t.max(0) / (SECOND / 100)) as usize).min(self.all.len());
        let (a, b) = (at(from), at(to).max(at(from)));
        let most = self.loud[a..b].iter().copied().fold(0.0, f32::max);
        // Where nothing is said there is nothing to hear but the room.
        if most < self.most * 0.03 || most < 1e-4 {
            return a..a;
        }
        let on = |l: &f32| *l > most * 0.08;
        match (self.loud[a..b].iter().position(on), self.loud[a..b].iter().rposition(on)) {
            (Some(first), Some(last)) => a + first.saturating_sub(2)..(a + last + 3).min(b),
            _ => a..a,
        }
    }
}

/// What a stretch of speech sounds like, moment by moment, and how loud each is.
fn moments(pcm: &[f32]) -> (Vec<Moment>, Vec<f32>) {
    let count = (pcm.len().saturating_sub(WINDOW / 2)) / HOP;
    let mut raw: Vec<[f32; SHAPE]> = Vec::with_capacity(count);
    let mut loud = Vec::with_capacity(count);
    let mut seen = vec![0f32; WINDOW];
    for n in 0..count {
        let at = n * HOP;
        let mut power = 0.0;
        for i in 0..WINDOW {
            let v = pcm.get(at + i).copied().unwrap_or(0.0);
            let before = if at + i == 0 { 0.0 } else { pcm.get(at + i - 1).copied().unwrap_or(0.0) };
            power += v * v;
            // High sounds are weaker in speech, and matter as much.
            seen[i] = (v - 0.97 * before) * (0.54 - 0.46 * (std::f32::consts::TAU * i as f32 / (WINDOW - 1) as f32).cos());
        }
        loud.push((power / WINDOW as f32).sqrt());
        let strong = spectrum(&seen);
        let heard: Vec<f32> = bands().iter().map(|b| (b.iter().map(|(i, w)| strong[*i] * w).sum::<f32>() + 1e-6).ln()).collect();
        raw.push(std::array::from_fn(|k| {
            let k = k + 1;
            let sum: f32 = heard.iter().enumerate().map(|(b, v)| v * (std::f32::consts::PI * k as f32 * (b as f32 + 0.5) / BANDS as f32).cos()).sum();
            // The finer the detail the smaller its number; this makes them count alike.
            sum * (2.0 / BANDS as f32).sqrt() * (1.0 + 11.0 * (std::f32::consts::PI * k as f32 / 22.0).sin())
        }));
    }
    // What is the same all through the talking is the microphone and the voice, not the word.
    let most = loud.iter().copied().fold(0.0, f32::max);
    let talking: Vec<&[f32; SHAPE]> = raw.iter().zip(&loud).filter(|(_, l)| **l > most * 0.1).map(|(m, _)| m).collect();
    let mean: [f32; SHAPE] = std::array::from_fn(|k| talking.iter().map(|m| m[k]).sum::<f32>() / talking.len().max(1) as f32);
    let get = |n: i64, k: usize| raw[n.clamp(0, raw.len() as i64 - 1) as usize][k] - mean[k];
    let all = (0..raw.len() as i64).map(|n| std::array::from_fn(|k| {
        if k < SHAPE { get(n, k) } else { (get(n + 2, k - SHAPE) - get(n - 2, k - SHAPE)) * 0.8 }
    })).collect();
    (all, loud)
}

fn apart(a: &Moment, b: &Moment) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt()
}

/// How far a word is from a stretch it may be somewhere in, with either going at its own pace:
/// for each moment of the word, on average. Gives where in the stretch it is as well.
fn distance(word: &[Moment], within: &[Moment]) -> Option<(f32, usize, usize)> {
    let (n, m) = (word.len(), within.len());
    if n < 6 || m < n / 2 {
        return None;
    }
    const FAR: f32 = f32::MAX / 4.0;
    // For each place in the stretch: how far so far, how many steps it took, where it began.
    let mut was: Vec<(f32, f32, usize)> = (0..m).map(|j| (apart(&word[0], &within[j]), 1.0, j)).collect();
    for w in &word[1..] {
        let mut now = vec![(FAR, 1.0, 0); m];
        for j in 0..m {
            let d = apart(w, &within[j]);
            // On in both; on in the word alone; on two in the stretch. No standing still for long.
            let mut best = (was[j].0 + d * 1.15, was[j].1 + 1.0, was[j].2);
            for (back, cost) in [(1, 1.0), (2, 1.1)] {
                if let Some(b) = j.checked_sub(back).map(|k| was[k]) {
                    let to = (b.0 + d * cost, b.1 + 1.0, b.2);
                    if to.0 / to.1 < best.0 / best.1 {
                        best = to;
                    }
                }
            }
            now[j] = best;
        }
        was = now;
    }
    was.iter().enumerate().filter(|(j, w)| j + 1 - w.2 >= n * 5 / 10 && w.0 < FAR).map(|(j, w)| (w.0 / w.1, w.2, j + 1)).min_by(|a, b| a.0.total_cmp(&b.0))
}

/// One saying of a word.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Saying {
    /// What it was taken for.
    heard: String,
    /// Its moments, one after another, in small numbers: a word is a few kilobytes.
    shape: Vec<i8>,
}

const FINE: f32 = 1.6;
/// How much a word changes as it is said, at the least, beside how far apart sounds are: a hum
/// or a tone isn't a word, and would be found again in every other one.
const LEAST: f32 = 0.2;
/// How far apart sounds are where somebody talks, at the least: it is about 100 in clear speech,
/// and 20 in a hum.
const TALKING: f32 = 35.0;

impl Saying {
    fn new(heard: &str, all: &[Moment]) -> Self {
        Self { heard: heard.to_string(), shape: all.iter().flatten().map(|v| (v * FINE).round().clamp(-127.0, 127.0) as i8).collect() }
    }

    /// How far its moments are from those a tenth of a second on.
    fn changes(&self) -> f32 {
        let all = self.moments();
        let pairs = all.iter().zip(all.iter().skip(10));
        pairs.clone().map(|(a, b)| apart(a, b)).sum::<f32>() / pairs.count().max(1) as f32
    }

    fn moments(&self) -> Vec<Moment> {
        self.shape.chunks_exact(SHAPE * 2).map(|m| std::array::from_fn(|k| m[k] as f32 / FINE)).collect()
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Word {
    text: String,
    /// How it was said, the latest last.
    said: Vec<Saying>,
    /// What sounded like it and wasn't.
    #[serde(default)]
    not: Vec<Saying>,
}

/// Every word learned so far.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Learned {
    words: Vec<Word>,
}

/// How many sayings of a word are kept, and how many words.
const SAYINGS: usize = 6;
const WORDS: usize = 500;

/// How near a stretch has to sound to a word to be it: where it was taken for the same as the
/// word was before, where it is spelled a little like it, and where it isn't at all. As a share
/// of how far apart moments are that have nothing to do with each other.
const NEAR: [f32; 3] = [0.64, 0.54, 0.44];

/// The room round a word that is looked at: when a word is said is only roughly known.
const ROOM: i64 = SECOND * 12 / 100;
/// How much of what is said round a word is needed to tell the word from the voice.
pub const ROUND: i64 = 8 * SECOND;

/// A word by its sounds, roughly, for telling whether two are spelled a little alike.
fn sounds(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for c in plain(text).replace("ph", "f").replace("ck", "k").chars() {
        let c = match c {
            'c' | 'q' => 'k',
            'z' => 's',
            'y' => 'i',
            'v' => 'f',
            'd' => 't',
            'b' => 'p',
            'o' | 'w' => 'u',
            'h' | ' ' => continue,
            c => c,
        };
        if out.last() != Some(&c) {
            out.push(c);
        }
    }
    out
}

/// How much two words differ: 0 where they sound the same as written, 1 where nothing is.
fn unlike(a: &[char], b: &[char]) -> f32 {
    let mut was: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut now = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            now.push((was[j] + (x != y) as usize).min(was[j + 1] + 1).min(now[j] + 1));
        }
        was = now;
    }
    was[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
}

/// One time a learned word was said, made ready to be listened for.
struct Example<'a> {
    /// What it was taken for, and how that is spelled.
    taken: &'a str,
    spelled: Vec<char>,
    word: Vec<Moment>,
}

struct Known<'a> {
    text: &'a str,
    own: Vec<char>,
    said: Vec<Example<'a>>,
    /// What sounded like it and wasn't.
    not: Vec<Vec<Moment>>,
}

impl Known<'_> {
    /// How near a few words are to being this one: below 1 they are taken to be.
    fn near(&self, taken: &str, spelled: &[char], talk: &Talk, part: &[Said]) -> f32 {
        let at = talk.spoken(part[0].from - ROOM, part[part.len() - 1].to + ROOM);
        let (began, here, spread) = (at.start, &talk.all[at], talk.spread);
        // It has to be where they are, all of them: not beside one of them.
        let covers = |a: usize, b: usize| part.iter().all(|w| {
            let (from, to) = ((w.from / (SECOND / 100)) as usize, (w.to / (SECOND / 100)) as usize);
            (began + b).min(to).saturating_sub((began + a).max(from)) * 5 >= (to - from.min(to)) * 3
        });
        let mut near = f32::MAX;
        for e in &self.said {
            // A word as short as "is" was hardly said for a long one, unless it was before.
            if spelled.len() * 2 < self.own.len() && e.taken != taken {
                continue;
            }
            // Longer or shorter by far, it is another word.
            if here.is_empty() || !(0.5..2.0).contains(&(e.word.len() as f32 / here.len() as f32)) {
                continue;
            }
            let enough = if e.taken == taken { NEAR[0] } else if unlike(&e.spelled, spelled).min(unlike(&self.own, spelled)) <= 0.5 { NEAR[1] } else { NEAR[2] };
            let Some((d, a, b)) = distance(&e.word, here).map(|(d, a, b)| (d / spread, a, b)) else { continue };
            // It has to be nearer to the word than to what was mistaken for it.
            if d < enough && covers(a, b) && self.not.iter().filter_map(|w| distance(w, here)).all(|other| d < other.0 / spread) {
                near = near.min(d / enough);
            }
        }
        near
    }
}

impl Learned {
    /// Learns from a word that was put right by hand. `began` is when in the clip the talk
    /// begins. Gives whether a word was learned.
    pub fn learn(&mut self, talk: &Talk, began: i64, fix: &Fix) -> bool {
        let text = fix.text.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        let said = Saying::new(&plain(&fix.heard), talk.cut(fix.from - began - SECOND / 20, fix.to - began + SECOND / 20));
        if fix.known {
            // It was put there by its sound, and that was wrong: it sounds like that, and isn't.
            if let Some(w) = self.words.iter_mut().find(|w| same_word(&w.text, &fix.was)) {
                w.not.push(said.clone());
                let over = w.not.len().saturating_sub(SAYINGS);
                w.not.drain(..over);
            }
        } else if !same_word(&fix.was, &fix.heard) {
            // It was put right before, and now again: what was learned then wasn't the word.
            if let Some(n) = self.words.iter().position(|w| same_word(&w.text, &fix.was)) {
                self.words[n].said.pop();
                if self.words[n].said.is_empty() {
                    self.words.remove(n);
                }
            }
        }
        // More than a few words together are another way to say it, not a word misheard.
        let many = plain(&text).split(' ').count();
        let long = said.shape.len() / (SHAPE * 2);
        if plain(&text).is_empty() || same_word(&text, &fix.heard) || many > 3 || !(10..=250).contains(&long) || talk.spread < TALKING || said.changes() < LEAST * talk.spread {
            return false;
        }
        let mut w = match self.words.iter().position(|w| same_word(&w.text, &text)) {
            Some(n) => self.words.remove(n),
            None => Word { text: text.clone(), said: Vec::new(), not: Vec::new() },
        };
        w.text = text;
        w.said.push(said);
        let over = w.said.len().saturating_sub(SAYINGS);
        w.said.drain(..over);
        self.words.push(w);
        let over = self.words.len().saturating_sub(WORDS);
        self.words.drain(..over);
        true
    }

    /// Goes over what was heard and puts in the words that are known by their sound. The times
    /// are counted from where the talk begins.
    pub fn put_right(&self, talk: &Talk, heard: &mut Vec<Said>) {
        if self.words.is_empty() {
            return;
        }
        let known: Vec<Known> = self.words.iter().map(|w| Known {
            text: &w.text,
            own: sounds(&w.text),
            said: w.said.iter().map(|s| Example { taken: &s.heard, spelled: sounds(&s.heard), word: s.moments() }).collect(),
            not: w.not.iter().map(Saying::moments).collect(),
        }).collect();
        let mut out: Vec<Said> = Vec::with_capacity(heard.len());
        let mut at = 0;
        while at < heard.len() {
            // One word can be taken for as many as three: "cap can" for "Kapkan".
            let mut best: Option<(f32, usize, &str)> = None;
            for run in 1..=3.min(heard.len() - at) {
                let part = &heard[at..at + run];
                // Words with a pause between them weren't one, nor the end and the beginning of
                // two sentences.
                if part.windows(2).any(|w| w[1].from - w[0].to > SECOND / 5 || w[0].text.ends_with(['.', '!', '?', ','])) {
                    break;
                }
                let taken = plain(&joined(part.iter().map(|w| w.text.as_str())));
                if known.iter().any(|k| same_word(k.text, &taken)) {
                    // It is that word already.
                    best = Some((0.0, run, ""));
                    break;
                }
                let spelled = sounds(&taken);
                for k in &known {
                    let near = k.near(&taken, &spelled, talk, part);
                    if near < 1.0 && best.is_none_or(|b| near < b.0) {
                        best = Some((near, run, k.text));
                    }
                }
            }
            let Some((_, run, text)) = best else {
                out.push(heard[at].clone());
                at += 1;
                continue;
            };
            let part = &heard[at..at + run];
            if text.is_empty() {
                out.extend_from_slice(part);
            } else {
                // What ended the sentence still does.
                let last = &part[run - 1].text;
                let end = &last[last.trim_end_matches(['.', ',', '!', '?']).len()..];
                out.push(Said { text: format!("{text}{end}"), from: part[0].from, to: part[run - 1].to, heard: joined(part.iter().map(|w| w.text.as_str())), known: true });
            }
            at += run;
        }
        *heard = out;
    }

    /// The words learned, the latest first.
    pub fn names(&self) -> Vec<&str> {
        self.words.iter().rev().map(|w| w.text.as_str()).collect()
    }

    pub fn forget(&mut self, text: &str) {
        self.words.retain(|w| w.text != text);
    }
}

fn file() -> PathBuf {
    crate::storage::root().join("voice.json")
}

/// None until it is first asked for. A test begins with nothing and writes nothing.
static KNOWN: Mutex<Option<Learned>> = Mutex::new(None);

/// Looks at what has been learned, or changes it; a change is written down at once.
pub fn known<R>(f: impl FnOnce(&mut Learned) -> R) -> R {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let own = !cfg!(test) && !super::notes::in_memory();
    let all = known.get_or_insert_with(|| if own { std::fs::read(file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default() } else { Learned::default() });
    let was = all.clone();
    let r = f(all);
    if own && *all != was {
        if let Ok(data) = serde_json::to_vec(all) {
            let _ = crate::storage::write_atomic(&file(), &data);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like speech: a buzz through a few narrow gaps that move from sound to sound.
    /// A sound is where the gaps are, how long it lasts and whether it buzzes or hisses.
    type Sound = ([f32; 3], f32, bool);
    const A: Sound = ([800.0, 1200.0, 2500.0], 0.11, true);
    const I: Sound = ([300.0, 2300.0, 3000.0], 0.10, true);
    const U: Sound = ([320.0, 800.0, 2300.0], 0.11, true);
    const N: Sound = ([250.0, 1500.0, 2400.0], 0.07, true);
    const M: Sound = ([250.0, 1000.0, 2100.0], 0.07, true);
    const K: Sound = ([1800.0, 2600.0, 3600.0], 0.05, false);
    const S: Sound = ([4300.0, 5200.0, 6200.0], 0.10, false);
    const R: Sound = ([450.0, 1200.0, 1600.0], 0.07, true);

    /// Says words one after another at a pace and a pitch, and gives when each is said.
    fn say(words: &[&[Sound]], pace: f32, pitch: f32, seed: u32) -> (Vec<f32>, Vec<(i64, i64)>) {
        let mut noise = seed.wrapping_mul(2_654_435_761) | 1;
        let mut any = || {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            noise as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let (mut pcm, mut times) = (vec![0f32; RATE / 4], Vec::new());
        let mut held = [[0f32; 2]; 3];
        let mut gaps = [500.0f32, 1500.0, 2500.0];
        let mut beat = 0f32;
        for word in words {
            let from = pcm.len();
            for (at, long, buzz) in word.iter() {
                for _ in 0..(long * pace * (1.0 + 0.12 * any()) * RATE as f32) as usize {
                    beat += pitch / RATE as f32;
                    let push = if !buzz { any() * 0.35 } else if beat >= 1.0 { 3.0 } else { any() * 0.02 };
                    beat = beat.fract();
                    let mut sum = 0.0;
                    for k in 0..3 {
                        gaps[k] += (at[k] - gaps[k]) * 0.002;
                        let r = 0.985f32;
                        let c = 2.0 * r * (std::f32::consts::TAU * gaps[k] / RATE as f32).cos();
                        let v = push * (1.0 - r) + c * held[k][0] - r * r * held[k][1];
                        held[k] = [v, held[k][0]];
                        sum += v / (k + 1) as f32;
                    }
                    pcm.push(sum * 0.3 + any() * 0.0004);
                }
            }
            let at = |n: usize| n as i64 * SECOND / RATE as i64;
            times.push((at(from), at(pcm.len())));
            pcm.extend((0..RATE / 25).map(|_| any() * 0.0004));
        }
        pcm.extend((0..RATE / 4).map(|_| any() * 0.0004));
        (pcm, times)
    }

    const KAPKAN: &[Sound] = &[K, A, K, K, A, N];
    const WAMAI: &[Sound] = &[U, A, M, A, I];
    const SUN: &[Sound] = &[S, A, N];
    const RAKE: &[Sound] = &[R, I, K];
    const MOON: &[Sound] = &[M, U, U, N];
    const SEEMS: &[Sound] = &[S, I, I, M, S];

    fn text(words: &[&str], times: &[(i64, i64)]) -> Vec<Said> {
        words.iter().zip(times).map(|(w, t)| Said { text: w.to_string(), from: t.0, to: t.1, ..Default::default() }).collect()
    }

    fn fix(at: (i64, i64), heard: &str, text: &str) -> Fix {
        Fix { from: at.0, to: at.1, heard: heard.into(), was: heard.into(), known: false, text: text.into() }
    }

    fn shown(words: &[Said]) -> Vec<&str> {
        words.iter().map(|w| w.text.as_str()).collect()
    }

    #[test]
    fn a_word_put_right_once_is_known_the_next_time_it_is_said() {
        let (pcm, t) = say(&[SUN, KAPKAN, MOON, RAKE], 1.0, 110.0, 3);
        let mut l = Learned::default();
        assert!(l.learn(&Talk::new(&pcm), 0, &fix(t[1], "captain", "Kapkan!")));
        assert_eq!(l.names(), ["Kapkan"]);
        // Said faster and higher, among other words, and taken for something else each time.
        let (pcm, t) = say(&[RAKE, SEEMS, KAPKAN, SUN, WAMAI, KAPKAN], 0.85, 122.0, 9);
        let talk = Talk::new(&pcm);
        let mut heard = text(&["rake", "seems", "captain", "sun", "why", "cap,"], &t);
        l.put_right(&talk, &mut heard);
        assert_eq!(shown(&heard), ["rake", "seems", "Kapkan", "sun", "why", "Kapkan,"]);
        assert_eq!((heard[2].heard.as_str(), heard[2].known, heard[0].known), ("captain", true, false));
        // Where that is wrong, it is put right in turn and isn't done again.
        let was = heard[5].clone();
        l.learn(&talk, 0, &Fix { from: was.from, to: was.to, heard: was.heard, was: was.text, known: true, text: "cap".into() });
        let mut again = text(&["rake", "seems", "captain", "sun", "why", "cap,"], &t);
        l.put_right(&talk, &mut again);
        assert_eq!(again[5].text, "cap,");
        l.forget("Kapkan");
        assert!(l.names().is_empty());
    }

    #[test]
    fn a_word_taken_for_two_is_made_one_again() {
        let (pcm, t) = say(&[MOON, KAPKAN, SUN], 1.0, 100.0, 5);
        let mut l = Learned::default();
        l.learn(&Talk::new(&pcm), 0, &fix(t[1], "cap can", "Kapkan"));
        let (pcm, t) = say(&[SUN, KAPKAN, SEEMS], 1.1, 96.0, 6);
        let middle = (t[1].0 + t[1].1) / 2;
        let mut heard = text(&["sun", "cap", "can", "seems"], &[t[0], (t[1].0, middle), (middle, t[1].1), t[2]]);
        l.put_right(&Talk::new(&pcm), &mut heard);
        assert_eq!(shown(&heard), ["sun", "Kapkan", "seems"]);
        assert_eq!((heard[1].from, heard[1].to, heard[1].heard.as_str()), (t[1].0, t[1].1, "cap can"));
    }

    #[test]
    fn a_slip_put_right_again_isnt_kept_and_whole_sentences_arent_words() {
        let (pcm, t) = say(&[SUN, WAMAI, MOON], 1.0, 110.0, 2);
        let talk = Talk::new(&pcm);
        let mut l = Learned::default();
        l.learn(&talk, 0, &fix(t[1], "why", "Wamia"));
        l.learn(&talk, 0, &Fix { was: "Wamia".into(), ..fix(t[1], "why", "Wamai") });
        assert_eq!(l.names(), ["Wamai"]);
        assert!(!l.learn(&talk, 0, &fix((t[0].0, t[2].1), "sun why moon", "I said something else")));
        assert!(!l.learn(&talk, 0, &fix(t[0], "sun", "Sun.")), "only written another way");
        assert!(!l.learn(&talk, 0, &fix((0, SECOND / 10), "x", "y")), "nothing is said there");
        // What is written down is small, and comes back as it was.
        let data = serde_json::to_vec(&l).unwrap();
        assert!(data.len() < 12_000, "{}", data.len());
        assert_eq!(serde_json::from_slice::<Learned>(&data).unwrap(), l);
    }

    type Text = Vec<(String, i64, i64)>;

    /// Speech with its words beside it, from PADLOOM_SAY=folder.
    fn spoken() -> Vec<(String, String, Talk, Text)> {
        let Ok(dir) = std::env::var("PADLOOM_SAY") else { return Vec::new() };
        let mut all: Vec<(String, String, Talk, Text)> = Vec::new();
        let mut names: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        names.sort();
        for p in names {
            let data = std::fs::read(&p).unwrap();
            let pcm: Vec<f32> = data[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
            let text = std::fs::read_to_string(p.with_extension("txt")).unwrap();
            let words: Vec<(i64, String)> = text.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once(' ')).map(|(t, w)| (t.parse().unwrap(), w.to_string())).collect();
            let end = pcm.len() as i64 * SECOND / RATE as i64;
            let words = words.iter().enumerate().map(|(n, w)| (plain(&w.1), w.0, words.get(n + 1).map_or(end, |x| x.0))).collect();
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            let (voice, rest) = name.split_once('_').unwrap();
            all.push((voice.into(), rest.into(), Talk::new(&pcm), words));
        }
        all
    }

    /// Learns three words from one sentence each, and counts how often they are found in the
    /// others, said faster and slower, and how often another word is taken for them.
    #[test]
    #[ignore]
    fn how_often_a_learned_word_is_found() {
        let all = spoken();
        for voice in ["hazel", "zira"] {
            let own: Vec<_> = all.iter().filter(|a| a.0 == voice).collect();
            let mut l = Learned::default();
            for (word, from, heard) in [("kapkan", "0_a", "cap can"), ("wamai", "0_c", "one my"), ("mozzie", "0_g", "mossy")] {
                let (_, _, talk, words) = own.iter().find(|a| a.1 == from).unwrap();
                let w = words.iter().find(|w| w.0 == word).unwrap();
                l.learn(talk, 0, &fix((w.1, w.2), heard, word));
            }
            for (known, wrong) in [(true, ["cap can", "one my", "mossy"]), (false, ["cabin", "while my", "messy"]), (false, ["often", "sunny", "fuzzy"])] {
                let (mut found, mut missed, mut false_ones, mut others) = (0, 0, Vec::new(), 0);
                for (_, name, talk, words) in own.iter().filter(|a| !["0_a", "0_c", "0_g"].contains(&a.1.as_str())) {
                    let mut heard: Vec<Said> = words.iter().map(|w| {
                        let n = ["kapkan", "wamai", "mozzie"].iter().position(|x| *x == w.0);
                        Said { text: n.map_or(w.0.clone(), |n| wrong[n].into()), from: w.1, to: w.2, ..Default::default() }
                    }).collect();
                    l.put_right(talk, &mut heard);
                    for w in words {
                        let now = heard.iter().find(|h| h.from <= w.1 && w.1 < h.to).unwrap();
                        let should = ["kapkan", "wamai", "mozzie"].contains(&w.0.as_str());
                        others += !should as usize;
                        match (should, now.known) {
                            (true, true) if now.text == w.0 => found += 1,
                            (true, _) => missed += 1,
                            (false, true) => false_ones.push(format!("{name} {} as {}", w.0, now.text)),
                            _ => {}
                        }
                    }
                }
                println!("{voice}, taken for the same as before {known} ({}): found {found}, missed {missed}, wrong {} of {others} {false_ones:?}", wrong[0], false_ones.len());
            }
        }
    }

    /// Prints how far words are from themselves said elsewhere, and from other words.
    #[test]
    fn a_hum_is_not_a_word() {
        let hum: Vec<f32> = (0..RATE as usize * 3).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let mut l = Learned::default();
        let t = Talk::new(&hum);
        assert!(!l.learn(&t, 0, &Fix { from: SECOND, to: 2 * SECOND, heard: "mm".into(), was: "mm".into(), known: false, text: "Kapkan".into() }));
        assert!(l.names().is_empty());
    }

    #[test]
    #[ignore]
    fn how_far_apart_words_are() {
        let all = spoken();
        let mut least: Vec<(f32, &str)> = all.iter().flat_map(|a| a.3.iter().map(move |w| (Saying::new("", a.2.cut(w.1 - SECOND / 20, w.2 + SECOND / 20)), a, w))).filter(|s| s.0.shape.len() / (SHAPE * 2) >= 10).map(|(s, a, w)| (s.changes() / a.2.spread, w.0.as_str())).collect();
        least.sort_by(|a, b| a.0.total_cmp(&b.0));
        println!("changes least: {:?}, spreads {:?}", &least[..8], all.iter().map(|a| a.2.spread as i32).collect::<Vec<_>>());
        for word in ["kapkan", "wamai"] {
            for voice in ["hazel", "zira"] {
                let mut same = Vec::new();
                let mut other: Vec<(f32, String)> = Vec::new();
                for (v, name, t, words) in all.iter().filter(|a| a.0 == voice) {
                    for w in words.iter().filter(|w| w.0 == word) {
                        let a = Saying::new("", t.cut(w.1 - SECOND / 20, w.2 + SECOND / 20)).moments();
                        for (_, name2, t2, words2) in all.iter().filter(|a| a.0 == *v && a.1 != *name) {
                            for run in 1..=3 {
                                for p in words2.windows(run) {
                                    let here = t2.cut(p[0].1 - ROOM, p[run - 1].2 + ROOM);
                                    if here.is_empty() || !(0.5..2.0).contains(&(a.len() as f32 / here.len() as f32)) {
                                        continue;
                                    }
                                    let Some(d) = distance(&a, here).map(|d| d.0 / t2.spread) else { continue };
                                    if !p.iter().any(|x| x.0 == word) {
                                        other.push((d, format!("{name2} {}", p.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" "))));
                                    } else if run == 1 {
                                        same.push(d);
                                    }
                                }
                            }
                        }
                    }
                }
                same.sort_by(f32::total_cmp);
                other.sort_by(|a, b| a.0.total_cmp(&b.0));
                let q = |n: usize, p: f32| ((n - 1) as f32 * p) as usize;
                let s: Vec<String> = [0.0, 0.5, 0.9, 1.0].iter().map(|p| format!("{:.2}", same[q(same.len(), *p)])).collect();
                let o: Vec<String> = [0.0, 0.001, 0.01, 0.5].iter().map(|p| format!("{:.2}", other[q(other.len(), *p)].0)).collect();
                println!("{word} {voice}: same {} | other {} | {:?}", s.join(" "), o.join(" "), other.iter().take(3).collect::<Vec<_>>());
            }
        }
    }
}
