//! What there is news of: a match that is over, a new rank, a claim that went through. The bell
//! of the application overlay keeps the list, and each can show for a few seconds over the game.
//! A round's damage is never one of them; that is what the damage report is for.

use super::cfg::{Cfg, Notes, Which};
use super::ink::{At, Face, Set};
use super::kit::{self, Pal, Sheet};
use super::show::{self, Phase};
use super::{spot, windows};
use crate::lang::{meant, tr};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What a note is about. Each can be turned off by itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum About {
    Found,
    Done,
    Fresh,
    Proved,
    Refused,
    Stale,
    Rank,
    Peak,
    Lost,
    Back,
    Update,
}

impl About {
    fn wanted(self, n: &Notes) -> bool {
        n.on && match self {
            About::Found => n.found,
            About::Done => n.done,
            About::Fresh => n.fresh,
            About::Proved => n.proved,
            About::Refused => n.refused,
            About::Stale => n.stale,
            About::Rank => n.rank,
            About::Peak => n.peak,
            About::Lost => n.lost,
            About::Back => n.back,
            About::Update => n.update,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Note {
    pub about: About,
    pub title: String,
    pub says: String,
    pub at: Instant,
    pub read: bool,
    /// It was worded while streamer mode was off.
    bare: bool,
}

impl Note {
    /// As it may be shown now, or nothing when streamer mode, turned on since, hides all of it.
    fn shown(mut self, c: &Cfg) -> Option<Note> {
        if self.bare && c.hide.streamer {
            match self.about {
                About::Rank | About::Peak if c.hide.ranks => return None,
                // What goes with these is a name.
                About::Proved | About::Fresh => self.says.clear(),
                _ => {}
            }
        }
        Some(self)
    }
}

/// As many as the bell keeps.
const MOST: usize = 40;

#[derive(Default)]
struct All {
    list: Vec<Note>,
    /// The ones still to be shown over the game.
    due: VecDeque<Note>,
    runs: bool,
}

static ALL: Mutex<All> = Mutex::new(All { list: Vec::new(), due: VecDeque::new(), runs: false });
static CAME: Condvar = Condvar::new();

fn all() -> MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes one in, if that kind is wanted: into the list, and over the game unless it is a bad
/// moment for that.
pub fn tell(about: About, title: impl Into<String>, says: impl Into<String>) {
    let c = super::now();
    if !about.wanted(&c.notes) {
        return;
    }
    let note = Note { about, title: title.into(), says: says.into(), at: Instant::now(), read: false, bare: !c.hide.streamer };
    let mut a = all();
    // The same thing said twice in a moment is one piece of news.
    if a.list.last().is_some_and(|n| (n.about, &n.title, &n.says) == (note.about, &note.title, &note.says) && n.at.elapsed() < Duration::from_secs(20)) {
        return;
    }
    a.list.push(note.clone());
    let over = a.list.len().saturating_sub(MOST);
    a.list.drain(..over);
    if cfg!(test) || !shows(&c, show::phase(), show::app_open(), spot::game().is_some()) {
        return;
    }
    a.due.push_back(note);
    if !std::mem::replace(&mut a.runs, true) {
        let _ = std::thread::Builder::new().name("padloom-siege-notes".into()).spawn(run);
    }
    CAME.notify_all();
}

/// Whether now is a moment to show one over the game.
fn shows(c: &Cfg, phase: Phase, app: bool, playing: bool) -> bool {
    c.general.on && playing && !(c.notes.mute_action && phase == Phase::Action) && !(c.notes.mute_app && app)
}

pub fn list() -> Vec<Note> {
    let c = super::now();
    all().list.iter().cloned().filter_map(|n| n.shown(&c)).collect()
}

pub fn unread() -> usize {
    list().iter().filter(|n| !n.read).count()
}

pub fn seen() {
    all().list.iter_mut().for_each(|n| n.read = true);
}

pub fn clear() {
    all().list.clear();
}

/// How long ago something was, as short as it can be said.
pub fn ago(at: Instant) -> String {
    match at.elapsed().as_secs() / 60 {
        0 => meant("Now", "Just now, beside a notification").to_string(),
        m @ 1..60 => crate::tf!("{} min ago", m),
        m => crate::tf!("{} h ago", m / 60),
    }
}

const WIDE: f32 = 340.0;
const HIGH: f32 = 58.0;

/// The picture of one.
pub fn draw(c: &Cfg, n: &Note, scale: f32) -> Sheet<()> {
    let pal = Pal::of(c, Which::Report);
    let edge = pal.edge();
    let mut k = pal.ink(WIDE + 2.0 * edge, HIGH + 2.0 * edge, scale);
    k.from = [(edge * scale).round() as i32; 2];
    let at = [0.0, 0.0, WIDE, HIGH];
    pal.ground(&mut k, at, pal.back.max(0.94));
    kit::logo(&mut k, 14.0, 16.0, 26.0);
    k.words(Set { face: Face::Strong, size: 14.5, colour: pal.text, apart: 0.0 }, &n.title, 54.0, if n.says.is_empty() { 34.0 } else { 25.5 }, At::Left, WIDE - 68.0);
    k.words(Set { face: Face::Plain, size: 12.5, colour: pal.soft, apart: 0.0 }, &n.says, 54.0, 43.5, At::Left, WIDE - 68.0);
    Sheet::of(k, at, vec![])
}

/// Shows them one after the other, and sleeps while there are none.
fn run() {
    let mut panel: Option<windows::Panel> = None;
    loop {
        let note = {
            let mut a = all();
            loop {
                if let Some(n) = a.due.pop_front() {
                    break n;
                }
                a = CAME.wait(a).unwrap_or_else(|e| e.into_inner());
            }
        };
        let c = super::now();
        // It may have waited for the ones before it.
        if note.at.elapsed() > Duration::from_secs(30) || !shows(&c, show::phase(), show::app_open(), spot::game().is_some()) {
            continue;
        }
        let Some(note) = note.shown(&c) else { continue };
        if panel.is_none() {
            panel = windows::Panel::plain();
        }
        let Some(p) = &mut panel else { continue };
        let screen = spot::screen(&c);
        let scale = spot::unit(&c, &screen) * c.look(Which::Report).scale;
        let s = draw(&c, &note, scale);
        let size = [s.panel[2] - s.panel[0], s.panel[3] - s.panel[1]];
        let place = super::cfg::Spot { at: c.notes.at, margin: 24.0, ..Default::default() };
        let at = spot::stand(&place, screen.area, size.map(|v| v as f32), scale, true);
        let at = [at[0] - s.panel[0], at[1] - s.panel[1]];
        if c.notes.sound {
            unsafe { windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0) };
        }
        let (began, stay, moves) = (Instant::now(), c.notes.stay.max(1.0), c.moves());
        loop {
            p.look();
            let t = began.elapsed().as_secs_f32();
            let left = stay - t;
            if left <= 0.0 || c.notes.mute_app && show::app_open() {
                break;
            }
            let shown = if moves { (t / 0.14).min(left / 0.2).clamp(0.0, 1.0) } else { 1.0 };
            p.put(at, [s.w, s.h], &s.dots, shown, false);
            // Once it stands there it has nothing to do until it goes.
            std::thread::sleep(Duration::from_millis(if shown < 1.0 { 16 } else { 60 }));
        }
        p.hide();
    }
}

/// A rank by its name, and how high it is among all there are.
#[derive(Clone, PartialEq, Debug)]
pub struct Standing {
    pub name: String,
    pub high: u32,
}

/// Whose rank was last looked at, the one they had, and the highest they ever had.
static RANK: Mutex<Option<(String, [Option<Standing>; 2])>> = Mutex::new(None);

/// Your own profile came in anew. Says so when your rank, or the highest you ever had, has
/// changed since the last one.
pub fn profile(id: &str, now: Option<Standing>, peak: Option<Standing>) {
    let was = RANK.lock().unwrap_or_else(|e| e.into_inner()).replace((id.to_string(), [now.clone(), peak.clone()]));
    let Some((_, [before, highest])) = was.filter(|w| w.0 == id) else { return };
    let c = super::now();
    if c.hide.streamer && c.hide.ranks {
        return;
    }
    if let (Some(a), Some(b)) = (&highest, &peak)
        && b.high > a.high
    {
        tell(About::Peak, crate::tf!("New highest rank: {}", b.name), crate::tf!("It was {} before.", a.name));
        return;
    }
    if let (Some(a), Some(b)) = (&before, &now)
        && a.name != b.name
    {
        tell(About::Rank, if b.high > a.high { crate::tf!("You are {} now", b.name) } else { crate::tf!("Down to {}", b.name) }, crate::tf!("It was {} before.", a.name));
    }
}

/// Whether padloom.app answers has changed.
pub fn reach(there: bool) {
    if there {
        tell(About::Back, tr("The connection is back"), "");
    } else {
        tell(About::Lost, tr("Padloom's server can't be reached"), tr("Ranks and careers are as they were last known."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_wanted_is_kept_and_only_at_a_good_moment_shown() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        clear();
        super::super::set(&Cfg::default());
        // A finished match isn't one of them to begin with; a claim is.
        tell(About::Done, "Victory", "");
        tell(About::Proved, "Claimed", "Nordwind");
        tell(About::Proved, "Claimed", "Nordwind");
        assert_eq!((list().len(), unread()), (1, 1));
        seen();
        assert_eq!((list().len(), unread()), (1, 0));
        for n in 0..60 {
            tell(About::Proved, format!("Claim {n}"), "");
        }
        assert_eq!((list().len(), list()[39].title.as_str()), (MOST, "Claim 59"));
        clear();
        super::super::set(&Cfg { notes: Notes { on: false, ..Default::default() }, ..Default::default() });
        tell(About::Proved, "Claimed", "");
        assert!(list().is_empty());
        super::super::set(&Cfg::default());
        let c = Cfg::default();
        assert!(shows(&c, Phase::Prep, false, true));
        assert!(!shows(&c, Phase::Action, false, true) && !shows(&c, Phase::Prep, true, true) && !shows(&c, Phase::Prep, false, false));
    }

    #[test]
    fn streamer_mode_hides_what_was_told_before_it_too() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        super::super::set(&Cfg::default());
        clear();
        tell(About::Proved, "The profile is yours", "Nordwind");
        tell(About::Rank, "You are Gold I now", "");
        assert_eq!((list().len(), unread()), (2, 2));
        let mut c = Cfg::default();
        (c.hide.streamer, c.hide.ranks) = (true, true);
        super::super::set(&c);
        assert_eq!(list().iter().map(|n| (n.title.as_str(), n.says.as_str())).collect::<Vec<_>>(), [("The profile is yours", "")]);
        assert_eq!(unread(), 1);
        // Off again, it is all there as it was.
        super::super::set(&Cfg::default());
        assert_eq!((list().len(), list()[0].says.as_str()), (2, "Nordwind"));
        clear();
    }

    #[test]
    fn a_new_rank_is_news_and_the_first_one_known_isnt() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        super::super::set(&Cfg::default());
        clear();
        let r = |name: &str, high: u32| Some(Standing { name: name.into(), high });
        profile("a", r("Gold II", 10), r("Gold I", 11));
        assert!(list().is_empty());
        profile("a", r("Gold I", 11), r("Gold I", 11));
        assert_eq!(list()[0].title, "You are Gold I now");
        // A new highest is said once, and not as a new rank as well.
        profile("a", r("Platinum V", 12), r("Platinum V", 12));
        assert_eq!((list().len(), list()[1].title.as_str()), (2, "New highest rank: Platinum V"));
        profile("a", r("Gold I", 11), r("Platinum V", 12));
        assert_eq!(list()[2].title, "Down to Gold I");
        // Somebody else's is not compared with yours.
        profile("b", r("Copper V", 1), r("Copper V", 1));
        assert_eq!(list().len(), 3);
        clear();
    }
}
