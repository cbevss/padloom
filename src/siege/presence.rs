//! Says to padloom.app that Padloom is in use in this match, and hears who else in it uses it
//! (worker/presence.js says what becomes of that). Only somebody signed in can ask, only the
//! owner of a claimed profile can be shown, and only when they said they want to be.
//!
//! It goes on for as long as Padloom could show something over the game, whether or not anything
//! is up right now, and ends with the match, with Siege, with Padloom, or when it is turned off.

use super::cfg::{Cfg, Share};
use super::here;
use crate::account;
use crate::lang::tr;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How often to say so, unless padloom.app says otherwise, and how long what it said holds.
const EVERY: Duration = Duration::from_secs(15);
const LASTS: Duration = Duration::from_secs(45);
/// The longest wait after it couldn't be reached again and again.
const SLOWEST: Duration = Duration::from_secs(60);

/// A match as it is told: its id, one's own profile, and everybody's.
#[derive(Clone, PartialEq, Debug)]
struct Room {
    id: String,
    own: Option<String>,
    all: Vec<String>,
    share: bool,
}

/// What is to be told now. Nothing while there is no match, nobody is signed in, every overlay
/// is off, or neither seeing others nor being seen is wanted.
fn room(c: &Cfg, signed_in: bool, playing: bool, lobby: impl FnOnce() -> Option<(String, Option<String>, Vec<String>)>) -> Option<Room> {
    if !wants(c) || !signed_in || !playing {
        return None;
    }
    let (id, own, mut all) = lobby()?;
    all.truncate(10);
    let share = shares(c) && own.as_ref().is_some_and(|o| all.contains(o));
    (c.presence.on || share).then_some(Room { id, own, all, share })
}

/// Whether the players of a match have to be known for this, whichever of the panels is on.
pub fn wants(c: &Cfg) -> bool {
    c.general.on && (c.report.on || c.board.on || c.app.on) && (c.presence.on || shares(c))
}

fn shares(c: &Cfg) -> bool {
    c.presence.share == Share::Yes && !(c.hide.streamer && c.presence.streamer_stop)
}

#[derive(PartialEq, Debug)]
enum Next {
    Rest,
    Say(Room),
    Leave(String),
}

/// What was told, and when it is due again.
#[derive(Default)]
struct Told {
    room: Option<Room>,
    due: Option<Instant>,
    /// The last time there was an answer, and how often there was none since.
    heard: Option<Instant>,
    missed: u32,
}

impl Told {
    fn next(&mut self, want: Option<Room>, now: Instant) -> Next {
        match (&self.room, want) {
            (None, None) => Next::Rest,
            // The match before is left first. The new one is told of the next time round.
            (Some(was), want) if want.as_ref().is_none_or(|w| w.id != was.id) => {
                let id = was.id.clone();
                *self = Told::default();
                Next::Leave(id)
            }
            (was, Some(want)) => {
                // Being shown or not, and as whom, counts at once. Someone who joined can wait.
                let turned = was.as_ref().is_none_or(|w| w.share != want.share || w.own != want.own);
                let go = turned || self.due.is_none_or(|d| d <= now);
                if !go {
                    return Next::Rest;
                }
                self.room = Some(want.clone());
                self.due = Some(now + EVERY);
                Next::Say(want)
            }
            (Some(_), None) => Next::Rest,
        }
    }

    fn answered(&mut self, every: Duration, now: Instant) {
        (self.heard, self.missed, self.due) = (Some(now), 0, Some(now + every.clamp(Duration::from_secs(10), SLOWEST)));
    }

    /// There was no answer. Says whether what was heard before is too old to go by.
    fn silent(&mut self, now: Instant) -> bool {
        self.missed += 1;
        self.due = Some(now + (EVERY * self.missed).min(SLOWEST));
        self.heard.is_none_or(|h| now.duration_since(h) >= LASTS)
    }
}

/// How being shown to others goes, for the settings page: 0 while nothing is told.
static STANDS: AtomicU8 = AtomicU8::new(0);
const SHOWN: u8 = 1;
const UNCLAIMED: u8 = 2;
const STALE: u8 = 3;

/// How being shown to others goes, in words, while there is something to say about it.
pub fn says() -> Option<(&'static str, bool)> {
    match STANDS.load(Ordering::Relaxed) {
        SHOWN => Some((tr("Players in your match who use Padloom see its logo beside your name now."), false)),
        UNCLAIMED => Some((tr("You aren't shown: the profile you play with isn't one you have claimed."), true)),
        STALE => Some((tr("You aren't shown: your profile has to be verified again."), true)),
        _ => None,
    }
}

/// What somebody still has to do before anyone can see that they use Padloom. `claimed` is None
/// while that isn't known.
pub fn lacks(share: Share, signed_in: bool, claimed: Option<bool>) -> Option<&'static str> {
    match (share, signed_in, claimed) {
        (Share::No, ..) => None,
        (_, false, _) => Some(tr("You aren't shown: sign in to Padloom and claim the profile you play with.")),
        (_, _, Some(false)) => Some(tr("You aren't shown: claim the profile you play with first.")),
        (Share::Ask, _, Some(true)) => Some(tr("You aren't shown until you pick Yes.")),
        _ => None,
    }
}

fn read(v: &Value) -> (Vec<String>, Duration, u8) {
    let here = v["here"].as_array().into_iter().flatten().filter_map(|i| i.as_str()).map(str::to_lowercase).collect();
    let stands = match (v["sharing"].as_bool() == Some(true), v["why"].as_str()) {
        (true, _) => SHOWN,
        (_, Some("unclaimed")) => UNCLAIMED,
        (_, Some("stale")) => STALE,
        _ => 0,
    };
    (here, Duration::from_secs_f64(v["every"].as_f64().unwrap_or(15.0).clamp(10.0, 60.0)), stands)
}

pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-presence".into()).spawn(run);
    });
}

/// The match that was told of last, for when Padloom closes.
static IN: Mutex<Option<String>> = Mutex::new(None);

fn set_in(id: Option<String>) {
    *IN.lock().unwrap_or_else(|e| e.into_inner()) = id;
}

/// Padloom is closing. It waits for no longer than anyone would notice: left untold, it runs out
/// by itself in less than a minute.
pub fn close() {
    let Some(id) = IN.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("padloom-presence".into()).spawn(move || {
        let _ = account::call("/api/presence/leave", Some(json!({ "match": id })));
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_millis(900));
}

fn run() {
    let mut told = Told::default();
    // Somebody whose session was refused isn't asked about again until they sign in anew.
    let mut refused: Option<String> = None;
    loop {
        let c = super::now();
        let who = account::look().account.map(|a| a.id);
        if who != refused {
            refused = None;
        }
        let signed_in = who.is_some() && refused.is_none();
        let playing = || signed_in && crate::platform::running_games().iter().any(|g| crate::replay::is_siege(&g.0) || crate::replay::is_siege(&g.1));
        let want = room(&c, signed_in, playing(), crate::board::lobby);
        match told.next(want, Instant::now()) {
            Next::Rest => {}
            Next::Leave(id) => {
                here::set(vec![]);
                STANDS.store(0, Ordering::Relaxed);
                set_in(None);
                let _ = account::call("/api/presence/leave", Some(json!({ "match": id })));
            }
            Next::Say(r) => {
                set_in(Some(r.id.clone()));
                match account::call("/api/presence", Some(json!({ "match": r.id, "profile": r.own, "ids": r.all, "share": r.share }))) {
                    Ok(v) => {
                        let (ids, every, stands) = read(&v);
                        told.answered(every, Instant::now());
                        here::set(if c.presence.on { ids } else { vec![] });
                        STANDS.store(if r.share { stands } else { 0 }, Ordering::Relaxed);
                    }
                    Err((status, _)) => {
                        if told.silent(Instant::now()) {
                            here::set(vec![]);
                            STANDS.store(0, Ordering::Relaxed);
                        }
                        if status == 401 {
                            refused = who;
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(if signed_in { 1 } else { 3 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lobby() -> Option<(String, Option<String>, Vec<String>)> {
        Some(("m1".into(), Some("p1".into()), (1..=10).map(|n| format!("p{n}")).collect()))
    }

    fn shared() -> Cfg {
        let mut c = Cfg::default();
        c.presence.share = Share::Yes;
        c
    }

    #[test]
    fn nothing_is_told_without_a_reason() {
        let c = shared();
        assert!(room(&c, true, true, lobby).unwrap().share);
        assert_eq!((room(&c, false, true, lobby), room(&c, true, false, lobby), room(&c, true, true, || None)), (None, None, None));
        // Until it was said that it may, nobody is shown. They still see the others.
        assert!(!room(&Cfg::default(), true, true, lobby).unwrap().share);
        // With every overlay off, Padloom isn't in use over the game.
        let mut off = shared();
        (off.report.on, off.board.on) = (false, false);
        assert!(room(&off, true, true, lobby).is_some(), "the application overlay is still there");
        off.app.on = false;
        assert_eq!(room(&off, true, true, lobby), None);
        let mut off = shared();
        off.general.on = false;
        assert_eq!(room(&off, true, true, lobby), None);
        // Neither seeing nor being seen.
        let mut off = Cfg::default();
        off.presence.on = false;
        assert_eq!(room(&off, true, true, lobby), None);
        off.presence.share = Share::Yes;
        assert!(room(&off, true, true, lobby).unwrap().share);
    }

    #[test]
    fn any_one_panel_is_enough_to_know_the_match_for() {
        for (report, board, app) in [(true, false, false), (false, true, false), (false, false, true)] {
            let mut c = Cfg::default();
            (c.report.on, c.board.on, c.app.on) = (report, board, app);
            assert!(wants(&c));
            c.presence.on = false;
            assert!(!wants(&c), "nobody is shown, and one isn't either");
            c.presence.share = Share::Yes;
            assert!(wants(&c));
        }
        let mut c = shared();
        (c.report.on, c.board.on, c.app.on) = (false, false, false);
        assert!(!wants(&c));
    }

    #[test]
    fn it_says_what_is_missing_before_one_is_shown() {
        crate::lang::set(crate::lang::Lang::English);
        let says = |share, signed_in, claimed| lacks(share, signed_in, claimed).unwrap_or_default();
        for share in [Share::Ask, Share::Yes] {
            assert!(says(share, false, None).contains("sign in to Padloom"));
            assert!(says(share, true, Some(false)).contains("claim the profile"));
            assert_eq!(says(share, true, None), "", "it isn't known yet");
        }
        assert!(says(Share::Ask, true, Some(true)).contains("pick Yes"));
        assert_eq!(says(Share::Yes, true, Some(true)), "");
        // Who doesn't want to be shown has nothing to do.
        assert_eq!((says(Share::No, false, None), says(Share::No, true, Some(false))), ("", ""));
    }

    #[test]
    fn streamer_mode_ends_being_shown() {
        let mut c = shared();
        c.hide.streamer = true;
        assert!(!room(&c, true, true, lobby).unwrap().share);
        c.presence.streamer_stop = false;
        assert!(room(&c, true, true, lobby).unwrap().share);
    }

    #[test]
    fn only_somebody_in_the_match_is_shown_in_it() {
        assert!(!room(&shared(), true, true, || Some(("m1".into(), Some("p9".into()), vec!["p1".into()]))).unwrap().share);
        assert!(!room(&shared(), true, true, || Some(("m1".into(), None, vec!["p1".into()]))).unwrap().share);
    }

    #[test]
    fn it_is_told_every_fifteen_seconds_and_at_once_when_it_matters() {
        let (mut t, now) = (Told::default(), Instant::now());
        let at = |s: u64| now + Duration::from_secs(s);
        let want = room(&shared(), true, true, lobby);
        assert!(matches!(t.next(want.clone(), now), Next::Say(_)));
        t.answered(EVERY, now);
        assert_eq!(t.next(want.clone(), at(14)), Next::Rest);
        assert!(matches!(t.next(want.clone(), at(15)), Next::Say(_)));
        // Turned off in the middle: that doesn't wait.
        let quiet = room(&Cfg::default(), true, true, lobby);
        assert!(matches!(t.next(quiet, at(16)), Next::Say(r) if !r.share));
        // Another account's profile in the same match.
        let mut other = want.clone().unwrap();
        other.own = Some("p2".into());
        assert!(matches!(t.next(Some(other), at(17)), Next::Say(r) if r.own.as_deref() == Some("p2")));
        // The match ends, or Siege does.
        assert_eq!(t.next(None, at(18)), Next::Leave("m1".into()));
        assert_eq!(t.next(None, at(19)), Next::Rest);
    }

    #[test]
    fn a_new_match_leaves_the_one_before() {
        let (mut t, now) = (Told::default(), Instant::now());
        let first = room(&shared(), true, true, lobby);
        t.next(first.clone(), now);
        let mut second = first.unwrap();
        second.id = "m2".into();
        assert_eq!(t.next(Some(second.clone()), now), Next::Leave("m1".into()));
        assert!(matches!(t.next(Some(second), now), Next::Say(r) if r.id == "m2"));
    }

    #[test]
    fn what_was_heard_runs_out_when_nobody_answers() {
        let (mut t, now) = (Told::default(), Instant::now());
        let at = |s: u64| now + Duration::from_secs(s);
        let want = room(&shared(), true, true, lobby);
        t.next(want.clone(), now);
        t.answered(EVERY, now);
        // One answer that didn't come doesn't make the signs flicker.
        assert!(!t.silent(at(15)) && !t.silent(at(30)));
        assert!(t.silent(at(60)), "after 45 seconds nothing is known any more");
        assert_eq!(t.next(want.clone(), at(100)), Next::Rest, "it asks less often meanwhile");
        assert!(matches!(t.next(want, at(120)), Next::Say(_)));
        t.answered(EVERY, at(120));
        assert_eq!((t.missed, t.silent(at(135))), (0, false));
    }

    #[test]
    fn the_answer_says_who_is_here_and_how_oneself_stands() {
        let (ids, every, stands) = read(&json!({ "ok": true, "here": ["P2", "p7"], "every": 15, "lasts": 45, "sharing": true }));
        assert_eq!((ids, every, stands), (vec!["p2".to_string(), "p7".into()], EVERY, SHOWN));
        assert_eq!(read(&json!({ "here": [], "every": 0, "sharing": false, "why": "stale" })), (vec![], Duration::from_secs(10), STALE));
        assert_eq!(read(&json!({ "sharing": false, "why": "unclaimed" })).2, UNCLAIMED);
        assert_eq!(read(&json!({})), (vec![], EVERY, 0));
    }
}
