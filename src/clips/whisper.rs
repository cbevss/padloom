//! The speech model itself: whisper.cpp, built into Padloom (`speech/`) and run on this PC's
//! processor.

use super::hear::{Ear, Model, Sentence, Token};
use super::video::SECOND;
use super::voice::RATE;
use padloom_speech::{Piece, Size, Trouble};
use std::path::Path;

pub const TOO_OLD: &str = "The speech engine needs a newer processor than the one in this PC";

/// Whether this PC's processor can run it.
pub fn able() -> bool {
    padloom_speech::able()
}

/// Opens a speech model.
pub fn open(model: Model, file: &Path) -> Result<Box<dyn Ear>, String> {
    let size = match model {
        Model::Quick => Size::Base,
        Model::Careful => Size::Small,
    };
    // Enough to be quick about it, and few enough that a game running beside it keeps its share.
    let threads = std::thread::available_parallelism().map_or(2, |n| ((n.get() + 1) / 3).clamp(2, 6));
    let ear = padloom_speech::Ear::open(file, size, threads).map_err(said)?;
    Ok(Box::new(Whisper { ear, tongue: Tongue::new(padloom_speech::tongues(), crate::lang::now().code()) }))
}

fn said(t: Trouble) -> String {
    crate::lang::tr(match t {
        Trouble::TooOld => TOO_OLD,
        Trouble::Model => "The speech model could not be opened",
        Trouble::Hearing => "The speech model stopped part of the way",
    })
    .into()
}

struct Whisper {
    ear: padloom_speech::Ear,
    tongue: Tongue,
}

impl Ear for Whisper {
    fn hear(&mut self, pcm: &[f32], hint: &str, going: &mut dyn FnMut(f32) -> bool) -> Result<Vec<Sentence>, String> {
        let mut going = |part: f32| {
            // What is being played comes first.
            padloom_speech::give_way(crate::platform::foreground_is_game());
            going(part)
        };
        if !going(0.0) {
            return Ok(Vec::new());
        }
        // It writes nothing for less than a second of sound.
        let mut longer = Vec::new();
        let pcm = if pcm.len() < RATE * 5 / 4 {
            longer.extend_from_slice(pcm);
            longer.resize(RATE * 5 / 4, 0.0);
            &longer[..]
        } else {
            pcm
        };
        if self.tongue.settled.is_none() {
            let odds = self.ear.which(pcm).map_err(said)?;
            self.tongue.heard(&odds, pcm.len() as f32 / RATE as f32);
        }
        Ok(sentences(self.ear.hear(pcm, hint, self.tongue.likely(), 1, &mut going).map_err(said)?))
    }
}

/// Puts the pieces it writes into sentences, with better times than its own: it makes a word out
/// just before the word ends, and that is far closer than where it says one begins.
fn sentences(pieces: Vec<Piece>) -> Vec<Sentence> {
    const LATE: i64 = 5;
    let mut out: Vec<Sentence> = Vec::new();
    let mut at = None;
    let mut ended = 0;
    for p in pieces {
        if at != Some(p.sentence) {
            at = Some(p.sentence);
            out.push(Sentence { tokens: Vec::new(), silent: p.silent });
        }
        let letters = String::from_utf8_lossy(&p.text).chars().filter(|c| c.is_alphanumeric() || *c == char::REPLACEMENT_CHARACTER).count() as i64;
        // A mark isn't said, so it takes no time.
        let (from, to) = if letters == 0 {
            (ended, ended)
        } else {
            let to = if p.at >= 0 { p.at + LATE } else { p.to }.max(ended + 1);
            (ended.max(to - 14 - 6 * letters), to)
        };
        ended = to;
        out.last_mut().unwrap().tokens.push(Token { text: p.text, from: from * SECOND / 100, to: to * SECOND / 100, sure: p.sure });
    }
    out
}

/// Which language is spoken in a clip. What is heard first is often a word or a shout, too little to
/// tell, so it is asked again until it is clear.
struct Tongue {
    names: Vec<&'static str>,
    /// How likely each one is by all that was heard, as logarithms.
    odds: Vec<f32>,
    settled: Option<usize>,
}

impl Tongue {
    /// `own` is the language Padloom is shown in.
    fn new(names: Vec<&'static str>, own: &str) -> Self {
        let odds = names.iter().map(|n| if *n == own || *n == "en" { 6f32.ln() } else { 0.0 }).collect();
        Self { names, odds, settled: None }
    }

    fn heard(&mut self, odds: &[f32], seconds: f32) {
        for (o, new) in self.odds.iter_mut().zip(odds) {
            *o += new.max(1e-4).ln();
        }
        let best = self.best();
        let all: f32 = self.odds.iter().map(|o| (o - self.odds[best]).exp()).sum();
        if seconds >= 3.0 && 1.0 / all > 0.9 {
            self.settled = Some(best);
        }
    }

    fn best(&self) -> usize {
        (0..self.odds.len()).max_by(|a, b| self.odds[*a].total_cmp(&self.odds[*b])).unwrap_or(0)
    }

    fn likely(&self) -> &'static str {
        self.names.get(self.settled.unwrap_or_else(|| self.best())).copied().unwrap_or("en")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_end_where_they_are_made_out() {
        let piece = |sentence, text: &str, at| Piece { sentence, silent: 0.0, text: text.into(), from: 0, to: 900, at, sure: 0.9 };
        let s = sentences(vec![piece(0, " Kap", 68), piece(0, "kan", 90), piece(0, ".", 140), piece(1, " Upstairs", 400), piece(1, " now", 408)]);
        assert_eq!((s.len(), s[0].tokens.len(), s[1].tokens.len()), (2, 3, 2));
        let times: Vec<(i64, i64)> = s.iter().flat_map(|s| &s.tokens).map(|t| (t.from * 100 / SECOND, t.to * 100 / SECOND)).collect();
        // Three letters are said in no more than about a third of a second, and a mark in no time.
        assert_eq!(times, [(41, 73), (73, 95), (95, 95), (343, 405), (405, 413)]);
    }

    #[test]
    fn the_language_is_settled_by_enough_talk() {
        let names = vec!["en", "nl", "de"];
        let mut t = Tongue::new(names.clone(), "de");
        // A shout that could be anything stays with the languages it knows.
        t.heard(&[0.3, 0.4, 0.3], 0.8);
        assert!(t.settled.is_none() && t.likely() != "nl");
        t.heard(&[0.02, 0.95, 0.03], 9.0);
        t.heard(&[0.02, 0.95, 0.03], 9.0);
        assert_eq!((t.settled, t.likely()), (Some(1), "nl"));
        let mut t = Tongue::new(names, "en");
        t.heard(&[0.98, 0.01, 0.01], 9.0);
        assert_eq!(t.likely(), "en");
        assert!(t.settled.is_some());
    }

    /// Set `PADLOOM_SPEECH` to a folder with the models, and `PADLOOM_SAY` to one with 16 kHz clips
    /// and what is said in them ("WHEN WORD" a line, in 100-nanosecond units).
    #[test]
    #[ignore = "needs a speech model"]
    fn it_writes_what_is_said() {
        let (models, say) = (std::env::var("PADLOOM_SPEECH").unwrap(), std::env::var("PADLOOM_SAY").unwrap());
        for model in Model::ALL {
            let mut ear = open(model, &Path::new(&models).join(model.file())).unwrap();
            let (mut right, mut all, mut late) = (0, 0, Vec::new());
            for name in ["hazel_0_a", "zira_0_b", "zira_2_f", "hazel_2_d"] {
                let wav = std::fs::read(format!("{say}/{name}.wav")).unwrap();
                let from = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
                let pcm: Vec<f32> = wav[from..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
                let began = std::time::Instant::now();
                let mut parts = Vec::new();
                let got = ear.hear(&pcm, "Rainbow Six Siege, Kapkan, Wamai.", &mut |p| { parts.push(p); true }).unwrap();
                assert!(parts.len() > 2 && parts.is_sorted(), "{parts:?}");
                let words = super::super::hear::sensible(got);
                eprintln!("{model:?} {name} in {:.1?}: {}", began.elapsed(), words.iter().map(|w| format!("{} ", w.text)).collect::<String>());
                let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
                let mut truth: Vec<(i64, String)> = std::fs::read_to_string(format!("{say}/{name}.txt")).unwrap().lines().map(|l| l.trim_start_matches('\u{feff}').split_once(' ').unwrap()).map(|(t, w)| (t.parse().unwrap(), plain(w))).collect();
                truth.sort();
                all += truth.len();
                for ((when, word), w) in truth.iter().zip(&words) {
                    if *word == plain(&w.text) {
                        right += 1;
                        late.push((w.from - when).abs());
                    }
                }
            }
            late.sort();
            eprintln!("{model:?}: {right} of {all} words, off by {:.2} s (nine in ten under {:.2} s)", late[late.len() / 2] as f32 / 1e7, late[late.len() * 9 / 10] as f32 / 1e7);
            assert!(right * 10 >= all * 9 && late[late.len() / 2] < SECOND / 10);
        }
        // Told to stop, it does, and writes nothing.
        let mut ear = open(Model::Quick, &Path::new(&models).join(Model::Quick.file())).unwrap();
        let began = std::time::Instant::now();
        assert!(ear.hear(&vec![0.01; RATE * 20], "", &mut |p| p < 0.05).unwrap().is_empty());
        eprintln!("stopped after {:.1?}", began.elapsed());
        assert!(open(Model::Quick, Path::new("nothing.bin")).is_err());
    }
}
