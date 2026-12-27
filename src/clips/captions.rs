//! Captions: what was said in a clip, word by word and when. The speech engine writes them (see
//! `hear`); from then on they are the person's to change. What they change is worked out word by
//! word, so the rest keeps its times, and so the words put right can be learned (see `voice`).

use super::edit::{Dress, Words};
use super::video::SECOND;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// A word, and when it is said in its clip.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Said {
    pub text: String,
    pub from: i64,
    pub to: i64,
    /// What the speech engine took it for, where it says something else now.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub heard: String,
    /// It was put right by how it sounds, not by hand.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub known: bool,
}

/// The words on screen together. There is always one at least.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Line {
    pub words: Vec<Said>,
}

/// What was changed in a line: a stretch of the clip, and what is said there.
#[derive(Clone, PartialEq, Debug)]
pub struct Fix {
    pub from: i64,
    pub to: i64,
    /// What the speech engine took it for.
    pub heard: String,
    /// What the line said there before, and whether that was put there by how it sounds.
    pub was: String,
    pub known: bool,
    pub text: String,
}

/// How captions look.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Style {
    pub on: bool,
    /// Where their middle is in the frame, 0 to 1 across and down.
    pub x: f32,
    pub y: f32,
    /// How tall a line is, as a share of the frame's height.
    pub size: f32,
    pub colour: [u8; 3],
    pub dress: Dress,
    /// The word being said is in another colour.
    pub follow: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { on: true, x: 0.5, y: 0.78, size: 0.062, colour: [255; 3], dress: Dress::Outline, follow: true }
    }
}

impl Style {
    /// The colour of the word being said: one that stands out from the others.
    pub fn lit(&self) -> [u8; 3] {
        let [r, g, b] = self.colour;
        if r > 200 && g > 170 && b < 140 { [255; 3] } else { [255, 214, 51] }
    }
}

/// How captions look on a clip that hasn't its own way yet. None where they are switched off.
static USUAL: Mutex<Option<Style>> = Mutex::new(None);

pub fn set_usual(style: Option<Style>) {
    *USUAL.lock().unwrap_or_else(|e| e.into_inner()) = style;
}

pub fn usual() -> Style {
    USUAL.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(Style { on: false, ..Style::default() })
}

/// Chinese and Japanese are written without spaces between the words.
fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// A word with nothing but its letters, for telling whether two are the same.
pub fn plain(text: &str) -> String {
    let kept: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn same_word(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}

/// Puts words together as they are written.
pub fn joined<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for w in words {
        let tight = out.chars().last().is_none_or(unspaced) && w.chars().next().is_none_or(|c| unspaced(c) || !c.is_alphanumeric());
        if !out.is_empty() && !tight {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// The words of what was typed.
pub fn words_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for run in text.split_whitespace() {
        let mut word = String::new();
        for c in run.chars() {
            // Each character that needs no space round it stands alone, with the marks after it.
            if (unspaced(c) || word.chars().next().is_some_and(unspaced) && c.is_alphanumeric()) && !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            word.push(c);
        }
        out.push(word);
    }
    out
}

impl Line {
    pub fn from(&self) -> i64 {
        self.words.first().map_or(0, |w| w.from)
    }

    pub fn to(&self) -> i64 {
        self.words.last().map_or(0, |w| w.to)
    }

    pub fn text(&self) -> String {
        joined(self.words.iter().map(|w| w.text.as_str()))
    }

    /// Has the line say something else. The words that stay keep their times, and the ones that
    /// were changed are given back to be learned. Nothing happens if nothing would be left.
    pub fn change(&mut self, text: &str) -> Vec<Fix> {
        let new = words_of(text);
        if new.is_empty() || self.words.is_empty() {
            return Vec::new();
        }
        let old = std::mem::take(&mut self.words);
        let mut fixes = Vec::new();
        let (mut a, mut b) = (0, 0);
        let mut same = alike(&old, &new);
        same.push((old.len(), new.len()));
        for (i, j) in same {
            self.replace(&old, a..i, &new[b..j], &mut fixes);
            if i < old.len() {
                self.words.push(Said { text: new[j].clone(), ..old[i].clone() });
            }
            (a, b) = (i + 1, j + 1);
        }
        fixes
    }

    /// Puts `new` where some of the old words were.
    fn replace(&mut self, old: &[Said], gone: std::ops::Range<usize>, new: &[String], fixes: &mut Vec<Fix>) {
        let was = &old[gone.clone()];
        let took = |w: &Said| if w.heard.is_empty() { w.text.clone() } else { w.heard.clone() };
        if new.is_empty() {
            return;
        }
        if was.len() == new.len() {
            for (o, n) in was.iter().zip(new) {
                let heard = took(o);
                fixes.push(Fix { from: o.from, to: o.to, heard: heard.clone(), was: o.text.clone(), known: o.known, text: n.clone() });
                let back = same_word(&heard, n);
                self.words.push(Said { text: n.clone(), from: o.from, to: o.to, heard: if back { String::new() } else { heard }, known: false });
            }
            return;
        }
        let share = |from: i64, to: i64, heard: &str, out: &mut Vec<Said>| {
            let letters = |w: &String| w.chars().count().max(1) as i64;
            let all: i64 = new.iter().map(letters).sum();
            let mut done = 0;
            for w in new {
                let at = |n: i64| from + (to - from) * n / all;
                out.push(Said { text: w.clone(), from: at(done), to: at(done + letters(w)), heard: heard.to_string(), known: false });
                done += letters(w);
            }
        };
        if let (Some(first), Some(last)) = (was.first(), was.last()) {
            let heard = joined(was.iter().map(took).collect::<Vec<_>>().iter().map(String::as_str));
            let shown = joined(was.iter().map(|w| w.text.as_str()));
            fixes.push(Fix { from: first.from, to: last.to, heard: heard.clone(), was: shown, known: was.iter().any(|w| w.known), text: joined(new.iter().map(String::as_str)) });
            // Which of the new words is which of the old can't be told: all of it was heard.
            share(first.from, last.to, &heard, &mut self.words);
            return;
        }
        // Words that weren't heard at all go between the ones beside them.
        let need = new.len() as i64 * SECOND * 15 / 100;
        let after = old.get(gone.start).map(|w| w.from);
        let (from, to) = match (self.words.last_mut(), after) {
            (Some(before), Some(after)) => {
                if after - before.to < need {
                    before.to = before.from + (before.to - before.from) / 2;
                }
                (before.to, after)
            }
            (Some(before), None) => (before.to, before.to + need),
            (None, Some(after)) => ((after - need).max(0), after),
            (None, None) => return,
        };
        share(from, to.max(from + 1), "", &mut self.words);
    }
}

/// Which old words are in the new ones too, in the same order: as many as there can be.
fn alike(old: &[Said], new: &[String]) -> Vec<(usize, usize)> {
    let (a, b): (Vec<String>, Vec<String>) = (old.iter().map(|w| plain(&w.text)).collect(), new.iter().map(|w| plain(w)).collect());
    let mut most = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            most[i][j] = if a[i] == b[j] { most[i + 1][j + 1] + 1 } else { most[i + 1][j].max(most[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if most[i + 1][j] >= most[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// How much is on screen at once.
const LETTERS: usize = 30;
const LONGEST: i64 = 4 * SECOND;
/// Someone who says nothing for this long goes on in a new line.
const PAUSE: i64 = SECOND * 6 / 10;

/// Puts words together into lines short enough to read while they are said.
pub fn lines(words: Vec<Said>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for w in words {
        let fits = out.last().is_some_and(|l| {
            let last = l.words.last().map_or("", |w| w.text.as_str());
            let long = l.text().chars().count();
            // Characters that are words by themselves take up two letters' room.
            let wide = |s: &str| s.chars().map(|c| 1 + unspaced(c) as usize).sum::<usize>();
            let ended = last.ends_with(['.', '!', '?', '。', '！', '？']) || last.ends_with(',') && long > LETTERS / 2;
            !ended && w.from - l.to() < PAUSE && wide(&l.text()) + 1 + wide(&w.text) <= LETTERS && w.to - l.from() <= LONGEST
        });
        match out.last_mut() {
            Some(l) if fits => l.words.push(w),
            _ => out.push(Line { words: vec![w] }),
        }
    }
    out
}

/// A line stays a little after its last word, unless the next one begins.
const STAYS: i64 = SECOND / 2;

/// The line on screen at a moment, and which of its words is being said.
pub fn showing(lines: &[Line], at: i64) -> Option<(usize, usize)> {
    let n = lines.partition_point(|l| l.from() <= at).checked_sub(1)?;
    let line = &lines[n];
    (at < line.to() + STAYS).then(|| (n, line.words.partition_point(|w| w.from <= at).saturating_sub(1)))
}

/// What is drawn for a line: its words, and the one that stands out with its colour.
pub fn drawn(line: &Line, word: usize, style: &Style) -> (Words, Option<(usize, [u8; 3])>) {
    let text = line.text();
    // Counted in letters, since not every language has spaces to count by.
    let before = joined(line.words[..word.min(line.words.len())].iter().map(|w| w.text.as_str())).chars().filter(|c| !c.is_whitespace()).count();
    let words = Words { text, clip: 0, from: 0, to: 0, x: style.x, y: style.y, size: style.size, colour: style.colour, dress: style.dress };
    (words, style.follow.then(|| (before, style.lit())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<Said> {
        text.split(' ').enumerate().map(|(n, w)| Said { text: w.into(), from: n as i64 * SECOND / 2, to: n as i64 * SECOND / 2 + SECOND * 4 / 10, ..Default::default() }).collect()
    }

    fn line(text: &str) -> Line {
        Line { words: said(text) }
    }

    #[test]
    fn a_word_put_right_keeps_its_time_and_is_given_back() {
        let mut l = line("nice shot cap can is down");
        let was = l.clone();
        let fixes = l.change("Nice shot Kapkan is down!");
        assert_eq!(fixes, [Fix { from: SECOND, to: SECOND * 19 / 10, heard: "cap can".into(), was: "cap can".into(), known: false, text: "Kapkan".into() }]);
        assert_eq!(l.text(), "Nice shot Kapkan is down!");
        assert_eq!((l.words[2].from, l.words[2].to, l.words[2].heard.as_str()), (SECOND, SECOND * 19 / 10, "cap can"));
        // The words that stayed are where they were.
        assert_eq!((l.words[3].from, l.words[4].from), (was.words[4].from, was.words[5].from));
        // Put right once more, it is still known what was heard.
        let again = l.change("Nice shot Kapkhan is down!");
        assert_eq!((again[0].heard.as_str(), again[0].was.as_str(), again[0].text.as_str()), ("cap can", "Kapkan", "Kapkhan"));
        // And put back as it was heard, nothing is.
        let mut one = line("hello there");
        one.change("hallo there");
        one.change("hello there");
        assert_eq!(one, line("hello there"));
    }

    #[test]
    fn as_many_words_for_as_many_are_each_changed() {
        let mut l = line("he is on wham eyes");
        let fixes = l.change("he is on Wamai's head");
        assert_eq!(fixes.iter().map(|f| (f.heard.as_str(), f.text.as_str())).collect::<Vec<_>>(), [("wham", "Wamai's"), ("eyes", "head")]);
        // Only how it is written: nothing to learn.
        assert_eq!(line("yes ok").change("Yes, OK."), []);
    }

    #[test]
    fn words_that_were_missed_go_in_between_and_none_are_lost() {
        let mut l = line("one two four");
        assert_eq!(l.change("one two three four five"), []);
        assert_eq!(l.text(), "one two three four five");
        assert!(l.words.windows(2).all(|w| w[0].from < w[1].from && w[0].to <= w[1].from), "{l:?}");
        assert_eq!(l.change("one five"), []);
        assert_eq!(l.words.len(), 2);
        // Nothing left to say: it stays, and whoever asked takes the line out.
        l.change("   ");
        assert_eq!(l.text(), "one five");
    }

    #[test]
    fn languages_without_spaces_are_put_together_without_them() {
        assert_eq!(words_of("今日は OK です。"), ["今", "日", "は", "OK", "で", "す。"]);
        assert_eq!(joined(["今", "日", "は"]), "今日は");
        assert_eq!(joined(["I", "am", "fine."]), "I am fine.");
    }

    #[test]
    fn lines_break_where_the_talking_does() {
        let mut w = said("okay we go. he is one shot I think that he went up the stairs over there");
        for x in &mut w[6..] {
            x.from += 2 * SECOND;
            x.to += 2 * SECOND;
        }
        let l = lines(w);
        assert_eq!(l[0].text(), "okay we go.");
        assert_eq!(l[1].text(), "he is one");
        assert!(l.iter().all(|l| l.text().chars().count() <= LETTERS && l.to() - l.from() <= LONGEST));
    }

    #[test]
    fn the_line_on_screen_goes_with_what_is_said() {
        let l = vec![line("a b c"), Line { words: said("d").into_iter().map(|w| Said { from: 5 * SECOND, to: 6 * SECOND, ..w }).collect() }];
        assert_eq!(showing(&l, 0), Some((0, 0)));
        assert_eq!(showing(&l, SECOND * 7 / 10), Some((0, 1)));
        assert_eq!(showing(&l, SECOND * 16 / 10), Some((0, 2)));
        assert_eq!(showing(&l, 3 * SECOND), None);
        assert_eq!(showing(&l, 5 * SECOND), Some((1, 0)));
        let (words, lit) = drawn(&l[0], 2, &Style::default());
        assert_eq!((words.text.as_str(), lit.map(|l| l.0)), ("a b c", Some(2)));
    }
}
