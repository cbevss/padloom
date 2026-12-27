//! What is to be done to a clip: which parts of it are kept and how fast they go, how the
//! picture is framed and coloured, the words over it, and its sound. The clips themselves are
//! never touched: an edit is played and saved as it says, and can be changed or undone.

use super::captions::{self, Line, Style};
use super::hear::Spoken;
use super::inputs::{self, Overlay};
use super::tag::Voice;
use super::video::SECOND;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The shortest part of a clip there can be.
pub const SHORTEST: i64 = SECOND / 10;
/// The speeds a part can go at.
pub const SPEEDS: [f32; 7] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0];

/// A moment in one of the edit's clips.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub struct Spot {
    pub clip: usize,
    pub at: i64,
}

/// A stretch of a clip. A clip's parts follow one another and cover all of it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Part {
    pub from: i64,
    pub to: i64,
    pub keep: bool,
    pub speed: f32,
}

/// One clip in the edit.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Source {
    pub path: PathBuf,
    pub length: i64,
    /// The size of its pictures.
    pub size: (u32, u32),
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Mute::none")]
    pub mute: Mute,
    /// What was said into the microphone. None until it has been listened to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Spoken>,
}

/// Which of a clip's sounds aren't heard.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct Mute {
    /// The game, and whatever else the PC played.
    pub game: bool,
    pub discord: bool,
    pub mic: bool,
}

impl Mute {
    fn none(&self) -> bool {
        *self == Self::default()
    }
}

/// The shape of the finished picture.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shape {
    /// As the clip is.
    #[default]
    Whole,
    /// 9 by 16, for phones.
    Tall,
    Square,
    /// 4 by 5.
    Portrait,
}

/// How a picture of another shape is fitted in.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Fill {
    /// It fills the frame and its sides are cut off.
    #[default]
    Crop,
    /// All of it shows, over a blurred copy of itself.
    Blur,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct View {
    pub shape: Shape,
    pub fill: Fill,
    /// The point of the picture in the middle of the frame, 0 to 1 across and down.
    pub x: f32,
    pub y: f32,
    /// How much closer the picture is brought, 1 and up.
    pub zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        Self { shape: Shape::Whole, fill: Fill::Crop, x: 0.5, y: 0.5, zoom: 1.0 }
    }
}

/// Changes to the colours, each from -1 to 1 with 0 as the clip is.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub struct Look {
    pub bright: f32,
    pub contrast: f32,
    pub colour: f32,
    pub warm: f32,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Dress {
    #[default]
    Outline,
    Box,
    Plain,
}

/// Words over the picture, shown while the clip is between two moments.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Words {
    pub text: String,
    pub clip: usize,
    pub from: i64,
    pub to: i64,
    /// Where their middle is in the frame, 0 to 1 across and down.
    pub x: f32,
    pub y: f32,
    /// How tall a line is, as a share of the frame's height.
    pub size: f32,
    pub colour: [u8; 3],
    pub dress: Dress,
}

/// Music under the clip.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Music {
    pub path: PathBuf,
    /// Where in the music the clip begins.
    pub from: i64,
    pub loud: f32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Edit {
    pub clips: Vec<Source>,
    pub view: View,
    pub look: Look,
    pub words: Vec<Words>,
    /// How loud the game and the microphone are; 1 is as recorded.
    pub loud: [f32; 2],
    /// How loud Discord is, where it was recorded by itself.
    #[serde(default = "as_recorded")]
    pub loud_discord: f32,
    pub music: Option<Music>,
    /// How long it takes to come up from black, and to go to it.
    pub fade: [i64; 2],
    /// What was held on the controller or the keyboard, over the picture. None until it is
    /// changed here: then it is as it was put last, or not there if it is switched off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<Overlay>,
    /// How the captions look, in the same way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captions: Option<Style>,
}

fn as_recorded() -> f32 {
    1.0
}

/// A kept part, and when it is reached in the finished video.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Run {
    pub clip: usize,
    pub from: i64,
    pub to: i64,
    pub speed: f32,
    pub starts: i64,
}

impl Run {
    /// How long it lasts in the finished video.
    pub fn lasts(&self) -> i64 {
        ((self.to - self.from) as f64 / self.speed as f64).round() as i64
    }

    pub fn ends(&self) -> i64 {
        self.starts + self.lasts()
    }

    /// The moment of the clip on screen at `t` in the finished video.
    pub fn at(&self, t: i64) -> i64 {
        (self.from + ((t - self.starts) as f64 * self.speed as f64).round() as i64).clamp(self.from, self.to - 1)
    }

    /// When a moment of the clip is reached in the finished video.
    pub fn when(&self, at: i64) -> i64 {
        self.starts + ((at.clamp(self.from, self.to) - self.from) as f64 / self.speed as f64).round() as i64
    }
}

impl Edit {
    pub fn new(path: PathBuf, length: i64, size: (u32, u32)) -> Self {
        let mut edit = Self { clips: Vec::new(), view: View::default(), look: Look::default(), words: Vec::new(), loud: [1.0; 2], loud_discord: 1.0, music: None, fade: [0; 2], overlay: None, captions: None };
        edit.add(path, length, size);
        edit
    }

    /// Puts another clip after the ones there are.
    pub fn add(&mut self, path: PathBuf, length: i64, size: (u32, u32)) {
        self.clips.push(Source { path, length, size, parts: vec![Part { from: 0, to: length.max(1), keep: true, speed: 1.0 }], mute: Mute::default(), said: None });
    }

    /// The kept parts in order.
    pub fn runs(&self) -> Vec<Run> {
        let mut starts = 0;
        let mut out = Vec::new();
        for (clip, source) in self.clips.iter().enumerate() {
            for p in source.parts.iter().filter(|p| p.keep) {
                let run = Run { clip, from: p.from, to: p.to, speed: p.speed, starts };
                starts = run.ends();
                out.push(run);
            }
        }
        out
    }

    /// How long the finished video is.
    pub fn length(&self) -> i64 {
        self.runs().last().map_or(0, Run::ends)
    }

    /// Which part a moment is in.
    pub fn part_at(&self, spot: Spot) -> Option<usize> {
        let parts = &self.clips.get(spot.clip)?.parts;
        parts.iter().position(|p| spot.at < p.to).or(parts.len().checked_sub(1))
    }

    /// Cuts the part at a moment in two. False where a piece would be too short.
    pub fn split(&mut self, spot: Spot) -> bool {
        let Some(i) = self.part_at(spot) else { return false };
        let parts = &mut self.clips[spot.clip].parts;
        let p = parts[i];
        if spot.at - p.from < SHORTEST || p.to - spot.at < SHORTEST {
            return false;
        }
        parts[i].to = spot.at;
        parts.insert(i + 1, Part { from: spot.at, ..p });
        true
    }

    /// Takes a part out, or puts it back. The last part kept can't be taken out.
    pub fn set_keep(&mut self, clip: usize, part: usize, keep: bool) -> bool {
        let kept: usize = self.clips.iter().map(|c| c.parts.iter().filter(|p| p.keep).count()).sum();
        let Some(p) = self.clips.get_mut(clip).and_then(|c| c.parts.get_mut(part)) else { return false };
        if p.keep == keep || (!keep && kept < 2) {
            return false;
        }
        p.keep = keep;
        self.tidy(clip);
        true
    }

    /// Everything in this clip before (or after) a moment is taken out. A part taken out there
    /// before is put back as far as the moment.
    pub fn trim(&mut self, spot: Spot, start: bool) -> bool {
        let Some(c) = self.clips.get_mut(spot.clip) else { return false };
        let at = if start { spot.at.clamp(0, c.length - SHORTEST) } else { spot.at.clamp(SHORTEST, c.length) };
        let was = c.parts.clone();
        let i = c.parts.iter().position(|p| if start { at < p.to } else { at <= p.to }).unwrap_or(0);
        // A moment that was taken out lets the kept part beside it out as far as that.
        let beside = if start { i + 1 } else { i.wrapping_sub(1) };
        let whole = |p: &Part| Part { keep: true, speed: 1.0, ..*p };
        let (edge, past) = match (c.parts[i].keep, c.parts.get(beside)) {
            (true, _) => (c.parts[i], i),
            (false, Some(next)) => (*next, beside),
            (false, None) => (whole(&c.parts[i]), i),
        };
        let mut parts = Vec::new();
        if start {
            if at > 0 {
                parts.push(Part { from: 0, to: at, keep: false, speed: 1.0 });
            }
            parts.push(Part { from: at, ..edge });
            parts.extend_from_slice(&c.parts[past + 1..]);
        } else {
            parts.extend_from_slice(&c.parts[..past]);
            parts.push(Part { to: at, ..edge });
            if at < c.length {
                parts.push(Part { from: at, to: c.length, keep: false, speed: 1.0 });
            }
        }
        c.parts = parts;
        self.tidy(spot.clip);
        self.clips[spot.clip].parts != was
    }

    /// The stretches of a clip that are kept with nothing taken out between: the first and the
    /// last part of each.
    pub fn stretches(&self, clip: usize) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, p) in self.clips[clip].parts.iter().enumerate().filter(|(_, p)| p.keep) {
            match out.last_mut() {
                Some(last) if last.1 + 1 == i => last.1 = i,
                _ => out.push((i, i)),
            }
            debug_assert!(p.from < p.to);
        }
        out
    }

    /// Drags the beginning (or the end) of one of those stretches to a moment: inwards takes
    /// more out, outwards puts back what was taken out beside it. Dragged all the way, the gap
    /// closes. Gives the moment it came to.
    pub fn drag(&mut self, clip: usize, stretch: usize, start: bool, to: i64) -> i64 {
        // A gap smaller than this is no gap.
        const CLOSED: i64 = SECOND / 40;
        let Some((first, last)) = self.clips.get(clip).and_then(|_| self.stretches(clip).get(stretch).copied()) else { return to };
        let length = self.clips[clip].length;
        let parts = &mut self.clips[clip].parts;
        if start {
            let low = if first > 0 { parts[first - 1].from } else { 0 };
            let to = to.clamp(low, parts[first].to - SHORTEST);
            let to = if to - low < CLOSED { low } else { to };
            parts[first].from = to;
            match (first > 0, to > low) {
                (true, true) => parts[first - 1].to = to,
                (true, false) => drop(parts.remove(first - 1)),
                (false, true) => parts.insert(0, Part { from: 0, to, keep: false, speed: 1.0 }),
                (false, false) => {}
            }
            to
        } else {
            let high = parts.get(last + 1).map_or(length, |p| p.to);
            let to = to.clamp(parts[last].from + SHORTEST, high);
            let to = if high - to < CLOSED { high } else { to };
            parts[last].to = to;
            match (last + 1 < parts.len(), to < high) {
                (true, true) => parts[last + 1].from = to,
                (true, false) => drop(parts.remove(last + 1)),
                (false, true) => parts.push(Part { from: to, to: length, keep: false, speed: 1.0 }),
                (false, false) => {}
            }
            to
        }
    }

    pub fn set_speed(&mut self, clip: usize, part: usize, speed: f32) {
        if let Some(p) = self.clips.get_mut(clip).and_then(|c| c.parts.get_mut(part)) {
            p.speed = speed.clamp(SPEEDS[0], SPEEDS[SPEEDS.len() - 1]);
        }
    }

    /// Parts taken out next to one another are one.
    fn tidy(&mut self, clip: usize) {
        let parts = &mut self.clips[clip].parts;
        let mut i = 0;
        while i + 1 < parts.len() {
            if !parts[i].keep && !parts[i + 1].keep {
                parts[i].to = parts[i + 1].to;
                parts.remove(i + 1);
            } else {
                i += 1;
            }
        }
    }

    /// Whether an edit from before still fits its clips: each is there, and is covered from its
    /// beginning to its end.
    pub fn fits(&self) -> bool {
        !self.clips.is_empty()
            && self.words.iter().all(|w| w.clip < self.clips.len())
            && self.length() > 0
            && self.clips.iter().all(|c| {
                let joined = c.parts.windows(2).all(|p| p[0].to == p[1].from);
                let speeds = c.parts.iter().all(|p| p.from < p.to && (SPEEDS[0]..=SPEEDS[SPEEDS.len() - 1]).contains(&p.speed));
                joined && speeds && c.parts.first().is_some_and(|p| p.from == 0) && c.parts.last().is_some_and(|p| p.to == c.length) && c.path.is_file()
            })
    }

    /// Moves a clip to another place in the order, with the words over it.
    pub fn move_clip(&mut self, from: usize, to: usize) {
        if from >= self.clips.len() || to >= self.clips.len() || from == to {
            return;
        }
        let c = self.clips.remove(from);
        self.clips.insert(to, c);
        for w in &mut self.words {
            w.clip = match w.clip {
                c if c == from => to,
                c if from < c && c <= to => c - 1,
                c if to <= c && c < from => c + 1,
                c => c,
            };
        }
    }

    /// Takes a clip out of the edit, with the words over it. The last one stays.
    pub fn drop_clip(&mut self, clip: usize) {
        if self.clips.len() < 2 || clip >= self.clips.len() {
            return;
        }
        self.clips.remove(clip);
        self.words.retain(|w| w.clip != clip);
        for w in self.words.iter_mut().filter(|w| w.clip > clip) {
            w.clip -= 1;
        }
        if self.length() == 0 {
            for p in self.clips.iter_mut().flat_map(|c| c.parts.iter_mut()) {
                p.keep = true;
            }
        }
    }

    /// When a moment is reached in the finished video; one that was taken out, when the video
    /// goes on after it.
    pub fn when(&self, spot: Spot) -> i64 {
        let runs = self.runs();
        for r in &runs {
            if (r.clip, r.to) > (spot.clip, spot.at) {
                return if r.clip == spot.clip { r.when(spot.at) } else { r.starts };
            }
        }
        runs.last().map_or(0, Run::ends)
    }

    /// What is on screen at `t` in the finished video.
    pub fn spot(&self, t: i64) -> Spot {
        let runs = self.runs();
        match runs.iter().find(|r| t < r.ends()).or(runs.last()) {
            Some(r) => Spot { clip: r.clip, at: r.at(t.max(0)) },
            None => Spot::default(),
        }
    }

    /// The finished picture's size, both sides even.
    pub fn canvas(&self) -> (u32, u32) {
        let (w, h) = self.clips.first().map_or((1920, 1080), |c| c.size);
        let short = w.min(h);
        let (w, h) = match self.view.shape {
            Shape::Whole => (w, h),
            Shape::Tall => (short, short * 16 / 9),
            Shape::Square => (short, short),
            Shape::Portrait => (short, short * 5 / 4),
        };
        ((w & !1).max(2), (h & !1).max(2))
    }

    /// How dark the picture is at `t` in the finished video: 1 as it is, 0 black.
    pub fn light(&self, t: i64) -> f32 {
        let length = self.length();
        let part = |of: i64, long: i64| if long > 0 { (of as f32 / long as f32).clamp(0.0, 1.0) } else { 1.0 };
        part(t, self.fade[0]).min(part(length - t, self.fade[1]))
    }

    /// The one stretch that is kept, when nothing else is done to the clip.
    fn just_cut(&self) -> Option<Run> {
        let runs = self.runs();
        let same = Edit { clips: self.clips.clone(), ..Edit::new(PathBuf::new(), 1, (2, 2)) };
        (runs.len() == 1 && runs[0].speed == 1.0 && *self == same && self.clips.iter().all(|c| c.mute.none())).then(|| runs[0])
    }

    /// The one stretch that is kept, when keeping it is all there is to do: the clip can then
    /// be copied rather than made again.
    pub fn only_cut(&self) -> Option<Run> {
        // Where the overlay and the captions would be is nothing to do while they don't show.
        if self.overlay_shows() || self.captions_show() { None } else { Edit { overlay: None, captions: None, ..self.clone() }.just_cut() }
    }

    /// True when nothing has been done to the clip.
    pub fn untouched(&self) -> bool {
        self.clips.len() == 1 && self.just_cut().is_some_and(|r| r.from == 0 && r.to >= self.clips[0].length)
    }

    /// How the overlay is shown.
    pub fn overlay(&self) -> Overlay {
        self.overlay.unwrap_or_else(inputs::usual)
    }

    /// Whether the overlay is on, and any of the clips has something to show in it.
    pub fn overlay_shows(&self) -> bool {
        self.overlay().on && self.clips.iter().any(|c| inputs::of(&c.path).is_some())
    }

    /// How the captions are shown.
    pub fn captions(&self) -> Style {
        self.captions.unwrap_or_else(captions::usual)
    }

    /// The captions of a clip that can be shown: with the microphone muted, what was said into it
    /// isn't written over the picture either.
    pub fn lines(&self, clip: usize) -> &[Line] {
        self.clips.get(clip).filter(|c| !c.mute.mic).and_then(|c| c.said.as_ref()).map_or(&[], |s| &s.lines)
    }

    /// Whether captions are on, and any of the clips has some.
    pub fn captions_show(&self) -> bool {
        self.captions().on && (0..self.clips.len()).any(|c| !self.lines(c).is_empty())
    }

    /// The caption on screen at a moment, and which of its words is being said.
    pub fn caption(&self, spot: Spot) -> Option<(&Line, usize)> {
        let lines = self.lines(spot.clip);
        captions::showing(lines, spot.at).map(|(n, word)| (&lines[n], word))
    }

    /// How loud each sound track of a clip is, by what they hold.
    pub fn gains(&self, clip: usize, voices: &[Voice]) -> Vec<f32> {
        let mute = self.clips.get(clip).map(|c| c.mute).unwrap_or_default();
        let of = |quiet: bool, loud: f32| if quiet { 0.0 } else { loud };
        let (game, discord, mic) = (of(mute.game, self.loud[0]), of(mute.discord, self.loud_discord), of(mute.mic, self.loud[1]));
        // Where the two are as loud as each other the track with both in it is played, as it
        // was heard; otherwise each from its own.
        let apart = voices.contains(&Voice::Rest) && voices.contains(&Voice::Discord) && game != discord;
        voices.iter().map(|v| match v {
            Voice::Mic => mic,
            Voice::All => if apart { 0.0 } else { game },
            Voice::Rest => if apart { game } else { 0.0 },
            Voice::Discord => if apart { discord } else { 0.0 },
        }).collect()
    }
}

/// An edit with what it was before each change, to go back to.
pub struct History {
    pub now: Edit,
    past: Vec<Edit>,
    undone: Vec<Edit>,
    /// The edit as last seen, so a change can be told from a step back.
    seen: Edit,
    /// The edit as it was before the change being made, which may take many small steps.
    before: Option<Edit>,
}

impl History {
    pub fn new(edit: Edit) -> Self {
        Self { seen: edit.clone(), now: edit, past: Vec::new(), undone: Vec::new(), before: None }
    }

    /// Called once a frame: `busy` while something is being dragged or typed, which counts as
    /// one change however long it takes.
    pub fn settle(&mut self, busy: bool) {
        if self.seen != self.now {
            let was = std::mem::replace(&mut self.seen, self.now.clone());
            self.before.get_or_insert(was);
        }
        if !busy {
            if let Some(before) = self.before.take().filter(|b| *b != self.now) {
                self.past.push(before);
                self.undone.clear();
                if self.past.len() > 200 {
                    self.past.remove(0);
                }
            }
        }
    }

    /// Takes in something that wasn't done by hand, such as captions that have been written: it
    /// isn't undone, whichever way the edit goes from here.
    pub fn quietly(&mut self, change: impl Fn(&mut Edit)) {
        let all = [&mut self.now, &mut self.seen].into_iter().chain(&mut self.past).chain(&mut self.undone).chain(&mut self.before);
        all.for_each(change);
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn undo(&mut self) {
        // What is being changed at the time is a change like any other.
        self.settle(false);
        if let Some(back) = self.past.pop() {
            self.undone.push(std::mem::replace(&mut self.now, back));
            self.seen = self.now.clone();
        }
    }

    pub fn redo(&mut self) {
        self.settle(false);
        if let Some(on) = self.undone.pop() {
            self.past.push(std::mem::replace(&mut self.now, on));
            self.seen = self.now.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = SECOND;

    fn ten() -> Edit {
        Edit::new("a.mp4".into(), 10 * S, (1920, 1080))
    }

    fn at(at: i64) -> Spot {
        Spot { clip: 0, at }
    }

    #[test]
    fn the_middle_can_be_taken_out_and_put_back() {
        let mut e = ten();
        assert!(e.untouched() && e.length() == 10 * S);
        assert!(e.split(at(3 * S)) && e.split(at(6 * S)));
        assert_eq!(e.clips[0].parts.len(), 3);
        assert_eq!(e.length(), 10 * S);
        assert!(e.set_keep(0, 1, false));
        assert_eq!(e.length(), 7 * S);
        // Four seconds into the video is a second after the gap.
        assert_eq!(e.spot(4 * S), at(7 * S));
        assert_eq!(e.when(at(7 * S)), 4 * S);
        // A moment that was taken out is where the video goes on.
        assert_eq!(e.when(at(5 * S)), 3 * S);
        assert!(e.set_keep(0, 1, true));
        assert_eq!(e.length(), 10 * S);
    }

    #[test]
    fn something_is_always_kept() {
        let mut e = ten();
        assert!(!e.set_keep(0, 0, false));
        e.split(at(5 * S));
        assert!(e.set_keep(0, 0, false) && !e.set_keep(0, 1, false));
        // Too close to an edge to cut.
        assert!(!e.split(at(5 * S + S / 100)));
    }

    #[test]
    fn the_ends_can_be_trimmed_and_let_out_again() {
        let mut e = ten();
        assert!(e.trim(at(2 * S), true) && e.trim(at(8 * S), false));
        assert_eq!(e.length(), 6 * S);
        assert_eq!(e.only_cut().map(|r| (r.from, r.to)), Some((2 * S, 8 * S)));
        assert!(!e.untouched());
        // Letting the start out again, past where it was.
        assert!(e.trim(at(S), true));
        assert_eq!(e.length(), 7 * S);
        assert!(e.trim(at(0), true) && e.trim(at(10 * S), false));
        assert!(e.untouched(), "{:?}", e.clips[0].parts);
        // Trimming to where it is already changes nothing.
        assert!(!e.trim(at(0), true));
    }

    #[test]
    fn edges_are_dragged_in_and_out() {
        let mut e = ten();
        assert_eq!(e.drag(0, 0, true, 2 * S), 2 * S);
        assert_eq!(e.drag(0, 0, true, 4 * S), 4 * S);
        assert_eq!(e.drag(0, 0, false, 9 * S), 9 * S);
        assert_eq!((e.length(), e.clips[0].parts.len()), (5 * S, 3));
        // An end stops short of the other one.
        assert_eq!(e.drag(0, 0, true, 20 * S), 9 * S - SHORTEST);
        assert_eq!(e.drag(0, 0, false, 0), 9 * S);
        // All the way back, it is as it was.
        e.drag(0, 0, true, -S);
        e.drag(0, 0, false, 11 * S);
        assert!(e.untouched(), "{:?}", e.clips[0].parts);
        // A gap in the middle, closed from one side: a cut with nothing missing.
        e.split(at(4 * S));
        e.split(at(6 * S));
        e.set_keep(0, 1, false);
        assert_eq!(e.stretches(0), [(0, 0), (2, 2)]);
        assert_eq!(e.drag(0, 0, false, 5 * S), 5 * S);
        assert_eq!(e.drag(0, 1, true, 0), 5 * S);
        assert_eq!((e.stretches(0), e.length()), (vec![(0, 1)], 10 * S));
    }

    #[test]
    fn a_slow_part_lasts_longer() {
        let mut e = ten();
        e.split(at(4 * S));
        e.split(at(6 * S));
        e.set_speed(0, 1, 0.5);
        assert_eq!(e.length(), 12 * S);
        assert_eq!(e.spot(5 * S), at(4 * S + S / 2));
        assert_eq!(e.spot(8 * S), at(6 * S));
        assert_eq!(e.when(at(5 * S)), 6 * S);
        assert!(e.only_cut().is_none());
        // Past the end is the last picture.
        assert_eq!(e.spot(99 * S), at(10 * S - 1));
    }

    #[test]
    fn clips_follow_one_another() {
        let mut e = ten();
        e.add("b.mp4".into(), 5 * S, (1280, 720));
        assert_eq!(e.length(), 15 * S);
        assert_eq!(e.spot(12 * S), Spot { clip: 1, at: 2 * S });
        assert_eq!(e.when(Spot { clip: 1, at: 2 * S }), 12 * S);
        e.words.push(Words { text: "hi".into(), clip: 1, from: 0, to: S, x: 0.5, y: 0.5, size: 0.1, colour: [255; 3], dress: Dress::Plain });
        // Swapped round, the words stay with their clip.
        e.move_clip(1, 0);
        assert_eq!((e.words[0].clip, e.spot(SECOND).at, e.when(Spot { clip: 1, at: 0 })), (0, SECOND, 5 * S));
        e.move_clip(0, 1);
        assert_eq!(e.words[0].clip, 1);
        e.drop_clip(1);
        assert!(e.untouched() && e.words.is_empty());
        e.drop_clip(0);
        assert_eq!(e.clips.len(), 1);
    }

    #[test]
    fn each_sound_is_muted_by_itself() {
        use Voice::*;
        let mut e = ten();
        let all = [All, Mic, Rest, Discord];
        assert_eq!(e.gains(0, &all), [1.0, 1.0, 0.0, 0.0]);
        e.clips[0].mute.mic = true;
        assert_eq!(e.gains(0, &all), [1.0, 0.0, 0.0, 0.0], "the rest is as it was heard");
        assert!(!e.untouched() && e.only_cut().is_none());
        e.clips[0].mute = Mute { discord: true, ..Mute::default() };
        assert_eq!(e.gains(0, &all), [0.0, 1.0, 1.0, 0.0]);
        e.clips[0].mute = Mute { game: true, ..Mute::default() };
        assert_eq!(e.gains(0, &all), [0.0, 1.0, 0.0, 1.0]);
        e.clips[0].mute = Mute::default();
        (e.loud[0], e.loud_discord) = (0.5, 1.5);
        assert_eq!(e.gains(0, &all), [0.0, 1.0, 0.5, 1.5]);
        // A clip from before Discord had a track of its own.
        assert_eq!(e.gains(0, &[All, Mic]), [0.5, 1.0]);
        // Each clip of a montage has its own.
        e.add("b.mp4".into(), S, (1920, 1080));
        e.clips[1].mute.mic = true;
        assert_eq!((e.gains(0, &all)[1], e.gains(1, &all)[1]), (1.0, 0.0));
        e.move_clip(1, 0);
        assert!(e.clips[0].mute.mic && !e.clips[1].mute.mic);
    }

    #[test]
    fn captions_go_with_their_clip_and_hide_with_the_microphone() {
        use crate::clips::captions::Said;
        let line = |text: &str, at: i64| Line { words: vec![Said { text: text.into(), from: at, to: at + SECOND / 2, ..Default::default() }] };
        let style = |on| Some(Style { on, ..Style::default() });
        let mut e = Edit::new("a.mp4".into(), 10 * SECOND, (1920, 1080));
        e.trim(Spot { clip: 0, at: 2 * SECOND }, true);
        e.captions = style(true);
        assert!(e.only_cut().is_some(), "nothing was said");
        e.clips[0].said = Some(Spoken { lines: vec![line("early", SECOND), line("nice", 5 * SECOND)], done: true });
        assert!(e.captions_show() && e.only_cut().is_none());
        // The words are where they are in the clip, whatever was cut and however fast it goes.
        e.set_speed(0, 1, 2.0);
        let at = |e: &Edit, t: i64| e.caption(e.spot(t)).map(|c| c.0.text());
        assert_eq!((at(&e, 0), at(&e, SECOND * 16 / 10).as_deref()), (None, Some("nice")));
        e.set_speed(0, 1, 1.0);
        e.clips[0].mute.mic = true;
        assert!(!e.captions_show());
        e.clips[0].mute.mic = false;
        e.captions = style(false);
        assert!(!e.captions_show() && e.only_cut().is_some());
        // Captions that come in aren't undone, and nothing before them is lost.
        let mut h = History::new(Edit::new("a.mp4".into(), 10 * SECOND, (1920, 1080)));
        h.now.loud[0] = 0.5;
        h.settle(false);
        h.quietly(|e| e.clips[0].said = Some(Spoken { lines: vec![line("nice", 0)], done: true }));
        h.settle(false);
        h.undo();
        assert_eq!((h.now.loud[0], h.now.clips[0].said.as_ref().map(|s| s.lines.len()), h.can_undo()), (1.0, Some(1), false));
    }

    #[test]
    fn an_edit_from_before_there_were_overlays_opens() {
        let mut e = ten();
        e.split(at(3 * S));
        let mut old = serde_json::to_value(&e).unwrap();
        old.as_object_mut().unwrap().remove("loud_discord");
        assert!(old.get("overlay").is_none() && old["clips"][0].get("mute").is_none());
        assert_eq!(serde_json::from_value::<Edit>(old).unwrap(), e);
        // Moving the overlay is a change, though the clip can be copied while it isn't shown.
        e.overlay = Some(Overlay { on: false, x: 0.4, ..Overlay::default() });
        assert!(!e.untouched());
        let mut whole = ten();
        whole.overlay = e.overlay;
        assert!(!whole.untouched() && whole.only_cut().is_some());
    }

    #[test]
    fn shapes_have_even_sides() {
        let mut e = ten();
        assert_eq!(e.canvas(), (1920, 1080));
        for (shape, size) in [(Shape::Tall, (1080, 1920)), (Shape::Square, (1080, 1080)), (Shape::Portrait, (1080, 1350))] {
            e.view.shape = shape;
            assert_eq!(e.canvas(), size);
            assert!(e.only_cut().is_none());
        }
        e.clips[0].size = (1281, 721);
        e.view.shape = Shape::Whole;
        assert_eq!(e.canvas(), (1280, 720));
    }

    #[test]
    fn it_fades_in_and_out() {
        let mut e = ten();
        assert_eq!(e.light(0), 1.0);
        e.fade = [S, 2 * S];
        assert_eq!((e.light(0), e.light(S / 2), e.light(5 * S), e.light(9 * S), e.light(10 * S)), (0.0, 0.5, 1.0, 0.5, 0.0));
    }

    #[test]
    fn a_drag_is_one_change_to_undo() {
        let mut h = History::new(ten());
        for step in 1..=3 {
            h.now.trim(at(step * S), true);
            h.settle(true);
        }
        h.settle(false);
        assert_eq!(h.now.length(), 7 * S);
        h.undo();
        assert!(h.now.untouched() && !h.can_undo() && h.can_redo());
        h.redo();
        assert_eq!(h.now.length(), 7 * S);
        // A new change forgets what was undone.
        h.undo();
        h.now.split(at(5 * S));
        h.settle(false);
        assert!(!h.can_redo() && h.can_undo());
    }

    #[test]
    fn a_step_back_is_not_a_change_of_its_own() {
        let mut h = History::new(ten());
        for n in 1..=3 {
            h.now.split(at(n * S));
            h.settle(false);
        }
        // Each frame ends by settling, the ones with a step back in them too.
        for left in [3, 2, 1] {
            h.undo();
            h.settle(false);
            assert_eq!(h.now.clips[0].parts.len(), left);
        }
        assert!(!h.can_undo());
        for made in [2, 3, 4] {
            h.redo();
            h.settle(false);
            assert_eq!(h.now.clips[0].parts.len(), made);
        }
        assert!(!h.can_redo());
        // Undone in the middle of a drag, it is the drag that goes.
        h.now.trim(at(S / 2), true);
        h.settle(true);
        h.undo();
        assert_eq!((h.now.length(), h.now.clips[0].parts.len()), (10 * S, 4));
    }
}
