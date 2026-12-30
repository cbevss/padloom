//! Says to padloom.app that Padloom is in use in this match, and hears who else in it uses it
//! (worker/presence.js says what becomes of that). Everybody who uses it over Siege is shown to
//! the others, signed in or not. Only a player somebody has claimed is shown by nobody but the
//! owner.
//!
//! It goes on for as long as Padloom could show something over the game, whether or not anything
//! is up right now, and ends with the match, with Siege, with Padloom, or when all of the panels
//! are turned off.

use super::cfg::Cfg;
use super::here;
use crate::account;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How often to say so, unless padloom.app says otherwise, and how long what it said holds.
const EVERY: Duration = Duration::from_secs(15);
const LASTS: Duration = Duration::from_secs(45);
/// The longest wait after it couldn't be reached again and again.
const SLOWEST: Duration = Duration::from_secs(60);

/// A match as it is told: its id, one's own profile, and everybody's. `account` is who is signed
/// in, if anybody is.
#[derive(Clone, PartialEq, Debug)]
struct Room {
    id: String,
    own: String,
    all: Vec<String>,
    account: Option<String>,
}

/// Whether the players of a match have to be known for this: with any of the panels on.
pub fn wants(c: &Cfg) -> bool {
    c.general.on && (c.report.on || c.board.on || c.app.on)
}

/// What is to be told now. Nothing while there is no match, or it isn't known who of its players
/// one is.
fn room(account: Option<String>, lobby: Option<(String, Option<String>, Vec<String>)>) -> Option<Room> {
    let (id, own, mut all) = lobby?;
    all.truncate(10);
    let own = own.filter(|o| all.contains(o))?;
    Some(Room { id, own, all, account })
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
                // As whom one is shown counts at once. Someone who joined can wait.
                let turned = was.as_ref().is_none_or(|w| w.own != want.own || w.account != want.account);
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

/// Whether one isn't shown since somebody has claimed the player and this isn't them.
static TAKEN: AtomicBool = AtomicBool::new(false);

pub fn taken() -> bool {
    TAKEN.load(Ordering::Relaxed)
}

fn read(v: &Value) -> (Vec<String>, Duration, bool) {
    let here = v["here"].as_array().into_iter().flatten().filter_map(|i| i.as_str()).map(str::to_lowercase).collect();
    (here, Duration::from_secs_f64(v["every"].as_f64().unwrap_or(15.0).clamp(10.0, 60.0)), v["why"].as_str() == Some("unclaimed"))
}

/// What this Padloom goes by without an account: another text each time it starts.
static RUN: LazyLock<Option<String>> = LazyLock::new(account::secret);

/// Tells padloom.app something, as whoever is signed in or else as nobody.
fn tell(path: &str, account: bool, mut what: Value) -> Result<Value, account::Failed> {
    if account {
        return account::call(path, Some(what));
    }
    let run = RUN.as_ref().ok_or((0, String::new()))?;
    what["run"] = json!(run);
    account::call_openly(path, what)
}

/// Says that Padloom is in use there, and gives back who else is said to use it.
fn say(r: &Room) -> Result<(Vec<String>, Duration, bool), account::Failed> {
    tell("/api/presence", r.account.is_some(), json!({ "match": r.id, "profile": r.own, "ids": r.all, "share": true })).map(|v| read(&v))
}

pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-presence".into()).spawn(run);
    });
}

/// The match that was told of last, and whether that was as somebody signed in, for when Padloom
/// closes.
static IN: Mutex<Option<(String, bool)>> = Mutex::new(None);

fn set_in(what: Option<(String, bool)>) -> Option<(String, bool)> {
    std::mem::replace(&mut *IN.lock().unwrap_or_else(|e| e.into_inner()), what)
}

/// Padloom is closing. It waits for no longer than anyone would notice: left untold, it runs out
/// by itself in less than a minute.
pub fn close() {
    let Some((id, account)) = set_in(None) else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("padloom-presence".into()).spawn(move || {
        let _ = tell("/api/presence/leave", account, json!({ "match": id }));
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_millis(900));
}

fn run() {
    let mut told = Told::default();
    // Somebody whose session was refused goes without an account until they sign in anew.
    let mut refused: Option<String> = None;
    loop {
        let who = account::look().account.map(|a| a.id);
        if who != refused {
            refused = None;
        }
        let playing = wants(&super::now()) && crate::replay::running().is_some();
        let want = if playing { room(who.filter(|_| refused.is_none()), crate::board::lobby()) } else { None };
        match told.next(want, Instant::now()) {
            Next::Rest => {}
            Next::Leave(id) => {
                here::set(vec![]);
                TAKEN.store(false, Ordering::Relaxed);
                let account = set_in(None).is_some_and(|i| i.1);
                let _ = tell("/api/presence/leave", account, json!({ "match": id }));
            }
            Next::Say(r) => {
                set_in(Some((r.id.clone(), r.account.is_some())));
                match say(&r) {
                    Ok((ids, every, taken)) => {
                        told.answered(every, Instant::now());
                        here::set(ids);
                        TAKEN.store(taken, Ordering::Relaxed);
                    }
                    Err((status, _)) => {
                        if told.silent(Instant::now()) {
                            here::set(vec![]);
                            TAKEN.store(false, Ordering::Relaxed);
                        }
                        if status == 401 {
                            refused = r.account;
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(if playing { 1 } else { 3 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lobby() -> Option<(String, Option<String>, Vec<String>)> {
        Some(("m1".into(), Some("p1".into()), (1..=10).map(|n| format!("p{n}")).collect()))
    }

    #[test]
    fn everybody_with_a_panel_on_is_shown() {
        for (report, board, app) in [(true, false, false), (false, true, false), (false, false, true)] {
            let mut c = Cfg::default();
            (c.report.on, c.board.on, c.app.on) = (report, board, app);
            assert!(wants(&c));
            // Streamer mode is about one's own screen.
            c.hide.streamer = true;
            assert!(wants(&c));
            c.general.on = false;
            assert!(!wants(&c));
        }
        let mut c = Cfg::default();
        (c.report.on, c.board.on, c.app.on) = (false, false, false);
        assert!(!wants(&c), "then Padloom isn't in use over the game");
    }

    #[test]
    fn it_takes_no_account_but_a_place_in_the_match() {
        assert_eq!(room(None, lobby()).unwrap().account, None);
        assert_eq!(room(Some("a".into()), lobby()).unwrap().account.as_deref(), Some("a"));
        assert_eq!(room(None, None), None);
        assert_eq!(room(None, Some(("m1".into(), Some("p9".into()), vec!["p1".into()]))), None);
        assert_eq!(room(None, Some(("m1".into(), None, vec!["p1".into()]))), None);
    }

    #[test]
    fn it_is_told_every_fifteen_seconds_and_at_once_when_it_matters() {
        let (mut t, now) = (Told::default(), Instant::now());
        let at = |s: u64| now + Duration::from_secs(s);
        let want = room(Some("a".into()), lobby());
        assert!(matches!(t.next(want.clone(), now), Next::Say(_)));
        t.answered(EVERY, now);
        assert_eq!(t.next(want.clone(), at(14)), Next::Rest);
        assert!(matches!(t.next(want.clone(), at(15)), Next::Say(_)));
        // Signed out in the middle, or no longer let in: that doesn't wait.
        assert!(matches!(t.next(room(None, lobby()), at(16)), Next::Say(r) if r.account.is_none()));
        // Another profile in the same match.
        let mut other = want.unwrap();
        other.own = "p2".into();
        assert!(matches!(t.next(Some(other), at(17)), Next::Say(r) if r.own == "p2"));
        // The match ends, or Siege does.
        assert_eq!(t.next(None, at(18)), Next::Leave("m1".into()));
        assert_eq!(t.next(None, at(19)), Next::Rest);
    }

    #[test]
    fn a_new_match_leaves_the_one_before() {
        let (mut t, now) = (Told::default(), Instant::now());
        let first = room(None, lobby());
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
        let want = room(None, lobby());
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
    fn the_answer_says_who_is_here_and_whether_the_player_is_somebody_elses() {
        let (ids, every, taken) = read(&json!({ "ok": true, "here": ["P2", "p7"], "every": 15, "lasts": 45, "sharing": true }));
        assert_eq!((ids, every, taken), (vec!["p2".to_string(), "p7".into()], EVERY, false));
        assert_eq!(read(&json!({ "here": [], "every": 0, "sharing": false, "why": "unclaimed" })), (vec![], Duration::from_secs(10), true));
        assert_eq!(read(&json!({})), (vec![], EVERY, false));
    }

    #[test]
    fn without_an_account_it_goes_by_a_text_padloom_app_takes() {
        let run = RUN.as_ref().unwrap();
        assert!(run.len() == 43 && run.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)), "{run}");
    }

    /// Two copies of Padloom at once, both signed out, in the same match of a server on this PC:
    /// node worker/tests/serve.mjs 8813, then for N of 3 and 4 at the same time
    /// PADLOOM_ACCOUNT_SITE=http://127.0.0.1:8813 PADLOOM_TRY_AS=N padloom two_signed_out -- --ignored
    #[test]
    #[ignore]
    fn two_signed_out_see_each_other_for_real() {
        assert!(std::env::var("PADLOOM_ACCOUNT_SITE").unwrap().starts_with("http://127.0.0.1:"));
        let id = |n: u32| format!("{n:08}-0000-4000-8000-{n:012}");
        let me: u32 = std::env::var("PADLOOM_TRY_AS").unwrap().parse().unwrap();
        let mine = room(None, Some((id(900), Some(id(me)), (1..=10).map(id).collect()))).unwrap();
        let since = Instant::now();
        loop {
            let (here, _, taken) = say(&mine).unwrap();
            assert!(!taken && here.contains(&id(me)), "{here:?}");
            if here == [id(3), id(4)] {
                break;
            }
            assert!(since.elapsed() < Duration::from_secs(20), "still alone: {here:?}");
            std::thread::sleep(Duration::from_millis(300));
        }
        // Long enough for the other one to have seen it as well.
        std::thread::sleep(Duration::from_secs(1));
        assert!(tell("/api/presence/leave", false, json!({ "match": id(900) })).is_ok());
    }
}
