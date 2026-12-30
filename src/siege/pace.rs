//! Whether a match is on by what Siege saves of it, for a PC where nothing tells of a match as it
//! is played. Siege takes every round down into a file of its own from the moment it begins, the
//! first about twenty seconds into the match, and has the next one a second after the last was
//! saved. So that file says that a match is on, whatever became of the match before it: one that
//! was left, or a replay that couldn't be read, is no reason to miss the next.

use super::show::{LONGEST, Phase};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// A round that begins this long after the last one was saved isn't the next of the same match.
/// (Or it is, and the player had to come back to it.)
const APART: Duration = Duration::from_secs(60);

/// The round being taken down, as it was seen last.
#[derive(Default)]
pub struct Pace {
    round: Option<SystemTime>,
}

/// A round has begun.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Began {
    /// It is the first there is to hear of a match.
    pub another: bool,
}

impl Pace {
    /// To be told over and over: whether the match is followed as it goes on, and how far it is by
    /// that or by the last time this was asked; when the round began that Siege takes down right
    /// now, and when it last saved one. Says so when a round has begun, once.
    pub fn look(&mut self, live: bool, phase: Phase, began: Option<SystemTime>, saved: Option<SystemTime>, now: SystemTime) -> Option<Began> {
        // One from long ago was left behind, by a game that was closed in the middle of it, say.
        let began = began.filter(|b| now.duration_since(*b).unwrap_or_default() < LONGEST)?;
        if saved.is_some_and(|s| began <= s) {
            return None;
        }
        if live {
            // Where that knows of the match there is nothing to say, now or once it goes quiet.
            if !matches!(phase, Phase::Nothing | Phase::Over) {
                self.round = Some(began);
            }
            return None;
        }
        // With nothing known of a match, the game was started anew: then it is news again.
        if self.round == Some(began) && phase != Phase::Nothing {
            return None;
        }
        self.round = Some(began);
        Some(Began { another: saved.is_some_and(|s| began.duration_since(s).unwrap_or_default() > APART) })
    }
}

static WITHOUT: AtomicBool = AtomicBool::new(false);

/// Whether Siege is running and saves nothing of its matches, so that none can be seen.
pub fn without() -> bool {
    WITHOUT.load(Ordering::Relaxed)
}

pub fn set_without(on: bool) {
    WITHOUT.store(on, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Match {
        pace: Pace,
        start: SystemTime,
        saved: Option<SystemTime>,
    }

    impl Match {
        fn at(&self, s: u64) -> SystemTime {
            self.start + Duration::from_secs(s)
        }

        /// What is said at that second with a round that began at another, if one is taken down.
        fn look(&mut self, s: u64, began: Option<u64>, phase: Phase) -> Option<Began> {
            let (now, began) = (self.at(s), began.map(|b| self.at(b)));
            self.pace.look(false, phase, began, self.saved, now)
        }
    }

    fn new() -> Match {
        Match { pace: Pace::default(), start: SystemTime::now(), saved: None }
    }

    #[test]
    fn every_round_says_that_a_match_is_on() {
        let mut m = new();
        assert_eq!(m.look(0, None, Phase::Nothing), None);
        assert_eq!(m.look(21, Some(20), Phase::Nothing), Some(Began { another: false }));
        assert_eq!(m.look(22, Some(20), Phase::Prep), None);
        // The next begins a second after the first was saved, whether that could be read or not.
        m.saved = Some(m.at(300));
        assert_eq!(m.look(301, Some(20), Phase::Prep), None);
        assert_eq!(m.look(302, Some(301), Phase::Prep), Some(Began { another: false }));
        assert_eq!(m.look(303, Some(301), Phase::Between), None);
    }

    #[test]
    fn a_match_after_one_that_was_left_is_seen_at_once() {
        let mut m = new();
        m.look(21, Some(20), Phase::Nothing);
        m.saved = Some(m.at(300));
        m.look(302, Some(301), Phase::Prep);
        // The player leaves in the second round. Nothing says that the match is over.
        assert_eq!(m.look(400, None, Phase::Prep), None);
        assert_eq!(m.look(801, Some(800), Phase::Prep), Some(Began { another: true }));
        assert_eq!(m.look(802, Some(800), Phase::Prep), None);
    }

    #[test]
    fn what_was_left_behind_is_no_match() {
        let mut m = new();
        // The round that was just saved, or one from before the game was closed.
        m.saved = Some(m.at(300));
        assert_eq!(m.look(301, Some(20), Phase::Over), None);
        assert_eq!(m.look(1000, Some(310), Phase::Nothing), None);
        // The game was closed and is back in its match: it is news again.
        assert_eq!(m.look(330, Some(310), Phase::Nothing), Some(Began { another: false }));
        assert_eq!(m.look(331, Some(310), Phase::Prep), None);
        assert_eq!(m.look(340, Some(310), Phase::Nothing), Some(Began { another: false }));
    }

    #[test]
    fn what_follows_the_match_goes_before() {
        let mut m = new();
        let (now, began) = (m.at(30), Some(m.at(20)));
        assert_eq!(m.pace.look(true, Phase::Picks, began, None, now), None);
        // It goes quiet after the match, and the round it knew of isn't taken for a new one.
        assert_eq!(m.look(300, Some(20), Phase::Over), None);
        // One that it says nothing of is there as soon as it counts as gone.
        let (now, began) = (m.at(510), Some(m.at(500)));
        assert_eq!(m.pace.look(true, Phase::Over, began, None, now), None);
        assert_eq!(m.look(520, Some(500), Phase::Over), Some(Began { another: false }));
    }

    /// What it makes of the match being played on this PC, as if nothing else told of it: for as
    /// many seconds as PADLOOM_PACE says, with PADLOOM_REPLAYS the folder.
    #[test]
    #[ignore = "reads this PC's own match"]
    fn the_match_on_this_pc_is_seen() {
        let folder = std::path::PathBuf::from(std::env::var("PADLOOM_REPLAYS").unwrap());
        let long: u64 = std::env::var("PADLOOM_PACE").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let (mut pace, mut phase) = (Pace::default(), Phase::Nothing);
        for s in 0..long {
            let (now, began, saved) = (SystemTime::now(), crate::replay::recording(&folder), crate::replay::last_saved(&folder));
            let ago = |t: Option<SystemTime>| t.map(|t| now.duration_since(t).unwrap_or_default().as_secs());
            if let Some(b) = pace.look(false, phase, began, saved, now) {
                println!("{s} s: {b:?}, a round began {:?} s ago, one was saved {:?} s ago", ago(began), ago(saved));
                phase = Phase::Prep;
            } else if s == 0 {
                println!("no match: a round began {:?} s ago, one was saved {:?} s ago", ago(began), ago(saved));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
