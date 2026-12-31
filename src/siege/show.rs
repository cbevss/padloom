//! Which of the panels over Siege is on screen, decided in one place. The windows ask it on every
//! look and do nothing on their own, so that two never want the same moment.
//!
//! In front of all comes the application overlay, then arranging the panels, then the scoreboard,
//! then the damage report. What has to make way isn't forgotten: it is back when the way is
//! clear, unless its time is over by then or the player closed it.

use super::cfg::{Cfg, Hides, Hold, Reach};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How far the match is, as far as anybody can tell.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    /// No match is on.
    #[default]
    Nothing,
    /// Operators are chosen.
    Picks,
    Prep,
    Action,
    /// A round is over, and the next hasn't begun.
    Between,
    /// The match is over.
    Over,
}

/// What is in front on the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Front {
    Game,
    /// One of the panels itself has the keyboard.
    Own,
    #[default]
    Other,
}

/// A round, by its match and its number.
pub type Round = (String, u32);

#[derive(Clone, Copy, PartialEq, Debug)]
struct Open {
    /// When it comes up, and when it goes by itself.
    from: Instant,
    until: Option<Instant>,
}

#[derive(Default)]
struct Report {
    /// The round that ended last.
    last: Option<Round>,
    open: Option<Open>,
    /// The round it was closed for by hand: nothing but the player opens it for that one again.
    shut: Option<Round>,
    /// Until when the card of the match is up: the report comes after it, never beside it.
    card: Option<Instant>,
    /// The match that was decided, and when the replay of its last kill is over at the latest.
    /// None is that it is over.
    finale: Option<(String, Option<Instant>)>,
    held: bool,
    pinned: bool,
    /// The player is out of the match it is about. Then it comes up for nobody but them.
    left: bool,
}

#[derive(Default)]
struct Board {
    /// The key is down, and the scoreboard is held up by it.
    down: bool,
    held: bool,
    open: bool,
    /// Up by itself, for so long.
    until: Option<Instant>,
    /// Something on it is pinned or pointed at.
    touched: bool,
    pinned: bool,
}

/// What is to be seen right now.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Up {
    pub app: bool,
    pub editor: bool,
    pub board: bool,
    pub report: bool,
    pub defuser: bool,
}

/// What a key asks one of the panels to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    BoardOther,
    BoardCareer,
    BoardPlay,
    ReportNext,
    ReportPage(usize),
    Earlier,
    Later,
    Latest,
    Pin,
    Unpin,
    /// A page of the application overlay, by its place in `cfg::Page`.
    Page(usize),
    Search,
}

/// A page about somebody that a panel asks the application overlay to open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum About {
    Profile,
    Encounters,
}

/// Whose page that is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Go {
    pub id: String,
    pub user: String,
    pub platform: String,
    pub name: String,
    pub about: About,
}

/// What a key asks of the settings themselves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wish {
    All,
    Streamer,
    Reset,
}

/// What Escape closed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Closed {
    Editor,
    BoardPin,
    Board,
    ReportPin,
    Report,
    /// Nothing but the player's hold of the mouse.
    Mouse,
}

#[derive(Default)]
pub struct Show {
    front: Front,
    minimised: bool,
    phase: Phase,
    /// Since when it is that far.
    since: Option<Instant>,
    /// When the player's own team dropped its defuser, while it lies there.
    dropped: Option<Instant>,
    dead: bool,
    away: bool,
    app: bool,
    /// How often the application overlay was opened, so that it knows a new time from the last.
    opened: u64,
    editor: bool,
    report: Report,
    board: Board,
    /// The mouse was asked for by its key: held, or switched on and last used then.
    touch_held: bool,
    touch_on: Option<Instant>,
    /// It was asked for on the scoreboard, and goes with it.
    touch_board: bool,
    /// The game had the pointer then: it is taken from it for as long.
    hand: bool,
    /// Goes up when play goes on, so that opened details close.
    pub calm: u64,
    asks: Vec<Ask>,
    go: Option<Go>,
    wishes: Vec<Wish>,
    typing: bool,
    choosing: bool,
    /// What the scoreboard's window was last woken for.
    told: (Up, bool, usize),
}

impl Show {
    /// Wakes the scoreboard's window if there is anything new for it: what is up, whether the
    /// mouse was asked for, and what the keys asked.
    fn tell(&mut self, c: &Cfg, now: Instant) {
        let new = (self.up(c, now), self.asked(), self.asks.len());
        if std::mem::replace(&mut self.told, new) != new {
            super::windows::BOARD.ring();
        }
    }

    /// Whether the panels may be there at all.
    fn allowed(&self, c: &Cfg) -> bool {
        let front = match self.front {
            Front::Game | Front::Own => true,
            Front::Other => !c.general.only_siege && !(c.general.hide_minimised && self.minimised),
        };
        c.general.on && !self.away && front
    }

    pub fn up(&self, c: &Cfg, now: Instant) -> Up {
        let allowed = self.allowed(c);
        let app = allowed && c.app.on && self.app;
        let editor = !app && self.editor;
        let small = allowed && !app && !editor && !(c.general.hide_menu && self.phase == Phase::Nothing) && (c.general.spectating || !self.dead);
        let b = &self.board;
        let asked = b.held || b.open || b.until.is_some_and(|u| u > now) || (b.pinned || b.touched) && c.board.stay_touched;
        let board = small && c.board.on && asked && !(c.board.hide_action && self.phase == Phase::Action);
        // With the application overlay open the report may stay beside it, if it was told to.
        let beside = small || allowed && app && !c.report.hide_for_app && !(c.general.hide_menu && self.phase == Phase::Nothing);
        let open = self.report.open.is_some_and(|o| o.from <= now && o.until.is_none_or(|u| u > now));
        let report = beside && c.report.on && open && !(board && c.report.hide_for_board);
        let d = &c.defuser;
        let lies = self.phase == Phase::Action && self.dropped.is_some_and(|t| now.duration_since(t).as_secs_f32() >= d.wait);
        let defuser = small && !board && d.on && lies && !(d.hide_dead && self.dead);
        Up { app, editor, board, report, defuser }
    }

    // ---- the match ----

    /// Whether a match is on: from its first moment until the player is back in the menus. `live`
    /// says that it is followed as it goes on. Else only the rounds Siege saves tell of it: a
    /// match is over a little before its last screens are, and one that was left just stops.
    pub fn playing(&self, c: &Cfg, live: bool, now: Instant) -> bool {
        let since = self.since.map_or(Duration::ZERO, |t| now.duration_since(t));
        match self.phase {
            Phase::Nothing => false,
            // The scoreboard may have been asked to come up for the end by itself.
            Phase::Over => !live && since < END_SCREENS || c.board.at_match_end && self.board.until.is_some_and(|u| u > now),
            _ => live || since < LONGEST,
        }
    }

    /// Another round of the match has begun, as far as the files say: it goes on.
    pub fn goes_on(&mut self, now: Instant) {
        self.since = Some(now);
    }

    /// The match is gone from under the scoreboard: it only stays while its key is held.
    pub fn board_over(&mut self) {
        (self.board.open, self.board.until, self.board.pinned, self.board.touched) = (false, None, false, false);
    }

    /// The player's own team dropped its defuser then, or somebody has it.
    pub fn set_dropped(&mut self, at: Option<Instant>) {
        self.dropped = at;
    }

    /// A round is over and its report is there, or a better one of the same round. `last` says
    /// that it decided the match, where that is known. Says whether the report comes up for it:
    /// once for every round.
    pub fn round_over(&mut self, c: &Cfg, round: Round, last: bool, now: Instant) -> bool {
        if self.report.last.as_ref() == Some(&round) {
            return false;
        }
        // Read again from the replay, once the end screens are on, it is too late for it.
        let past = self.makes_way(c) && self.report.finale.as_ref().is_some_and(|f| f.0 == round.0 && f.1.is_none());
        self.report.last = Some(round);
        let last = last || self.phase == Phase::Over;
        if c.report.at_end && c.report.on && !self.report.left && !past && (!last || c.report.after_match) {
            self.open_report(c, now, false);
            return true;
        }
        false
    }

    fn open_report(&mut self, c: &Cfg, now: Instant, by_hand: bool) {
        // Asked for by hand it is wanted now, and the card makes way.
        if by_hand && self.report.card.take().is_some_and(|t| t > now) {
            crate::toast::drop_card();
        }
        let from = if by_hand { now } else { self.report.card.map_or(now, |t| t.max(now)) + Duration::from_secs_f32(c.report.delay) };
        let until = (c.report.timer && !by_hand).then(|| from + Duration::from_secs_f32(c.report.stay));
        self.report.open = Some(Open { from, until });
    }

    /// The card of a match that is decided comes up until then. A report that is there already
    /// waits for it.
    pub fn card(&mut self, until: Instant) {
        self.report.card = Some(until);
        if let Some(o) = &mut self.report.open {
            let late = until.saturating_duration_since(o.from);
            (o.from, o.until) = (o.from + late, o.until.map(|u| u + late));
        }
    }

    /// Whether the report leaves the end screens of a match to its card.
    fn makes_way(&self, c: &Cfg) -> bool {
        let r = &c.report;
        r.on && r.at_end && r.after_match && r.make_way && r.hides != Hides::Never
    }

    /// A match is decided. Says whether its card is to wait: for as long as the game shows the
    /// replay of the last kill the report is up, and with the end screens the card takes its
    /// place. `saved` says that Siege has written the round down, which it does as the replay
    /// ends. To be asked until it needn't wait any more.
    pub fn finale(&mut self, c: &Cfg, id: &str, saved: bool, now: Instant) -> bool {
        if !self.makes_way(c) {
            return false;
        }
        if self.report.finale.as_ref().is_none_or(|f| f.0 != id) {
            self.report.finale = Some((id.to_string(), Some(now + REPLAY)));
        }
        let Some((_, ends)) = &mut self.report.finale else { return false };
        if !saved && !self.report.left && ends.is_some_and(|e| e > now) {
            return true;
        }
        // Once: opened by hand after that, it stays.
        if ends.take().is_some() {
            (self.report.open, self.report.pinned) = (None, false);
        }
        false
    }

    /// The player is out of a match that is over: in the menus, or looking for another. Its report
    /// goes, even one that was still to come up. To be told over and over.
    pub fn left(&mut self, c: &Cfg) {
        if !std::mem::replace(&mut self.report.left, true) && c.report.hides != Hides::Never {
            (self.report.open, self.report.pinned) = (None, false);
        }
    }

    fn board_for_a_while(&mut self, c: &Cfg, wanted: bool, now: Instant) {
        if wanted && c.board.on {
            self.board.until = Some(now + Duration::from_secs_f32(c.board.stay));
        }
    }

    pub fn set_phase(&mut self, c: &Cfg, phase: Phase, now: Instant) {
        if self.phase == phase {
            return;
        }
        self.phase = phase;
        (self.since, self.dropped) = (Some(now), None);
        self.report.left &= matches!(phase, Phase::Over | Phase::Nothing);
        let gone = match c.report.hides {
            Hides::Picks => matches!(phase, Phase::Picks | Phase::Prep | Phase::Action),
            Hides::Prep => matches!(phase, Phase::Prep | Phase::Action),
            Hides::Action => phase == Phase::Action,
            Hides::Never => false,
        };
        if gone || (phase == Phase::Over && !c.report.after_match) {
            self.report.open = None;
        }
        match phase {
            Phase::Picks => self.board_for_a_while(c, c.board.in_picks, now),
            Phase::Prep => self.board_for_a_while(c, c.board.in_prep, now),
            Phase::Action => {
                self.board.until = None;
                if c.app.action {
                    self.app = false;
                }
                if c.touch.close_play {
                    (self.board.pinned, self.report.pinned) = (false, false);
                    self.calm += 1;
                }
            }
            Phase::Between => self.board_for_a_while(c, c.board.at_end, now),
            Phase::Over => self.board_for_a_while(c, c.board.at_match_end, now),
            Phase::Nothing => {}
        }
        if phase != Phase::Between {
            self.dead = false;
        }
    }

    pub fn set_dead(&mut self, c: &Cfg, dead: bool, now: Instant) {
        if std::mem::replace(&mut self.dead, dead) == dead || !dead {
            return;
        }
        self.board_for_a_while(c, c.board.after_death, now);
        if c.report.after_death && c.report.on && self.report.last.is_some() && self.report.shut != self.report.last && self.report.open.is_none() {
            self.open_report(c, now, false);
        }
    }

    /// Another match: nothing of the one before is shown for it.
    pub fn new_match(&mut self) {
        (self.report.last, self.report.shut, self.report.open, self.dead) = (None, None, None, false);
        (self.report.pinned, self.board.pinned, self.dropped) = (false, false, None);
        (self.report.left, self.report.finale) = (false, None);
    }

    /// The game is gone.
    pub fn game_over(&mut self) {
        let (calm, app, editor) = (self.calm + 1, self.app, self.editor);
        *self = Show { calm, app: app && self.front == Front::Own, editor, typing: self.typing, front: self.front, ..Default::default() };
    }

    // ---- what is in front ----

    pub fn set_front(&mut self, c: &Cfg, front: Front, minimised: bool) {
        self.minimised = minimised;
        if std::mem::replace(&mut self.front, front) == front {
            return;
        }
        if front == Front::Other && c.general.only_siege {
            // A key held while the game went away is never let go of as far as we can tell.
            (self.board.held, self.report.held) = (false, false);
            self.let_go();
            (self.board.touched, self.board.until) = (false, None);
            if c.app.unfocused {
                self.app = false;
            }
            if !c.general.restore {
                (self.board.open, self.board.pinned, self.report.open, self.report.pinned) = (false, false, None, false);
            }
        }
    }

    // ---- the mouse ----

    fn asked(&self) -> bool {
        self.touch_held || self.touch_on.is_some()
    }

    /// The mouse is the game's again.
    pub fn let_go(&mut self) {
        (self.touch_held, self.touch_on, self.touch_board, self.hand) = (false, None, false, false);
    }

    /// The key for the mouse. It is of use only while there is a panel to use the mouse on, and
    /// the mouse goes with that panel, whatever else is still up. `shows` is whether the game has
    /// the pointer on the screen: then that reaches the panels as it is.
    pub fn touch_key(&mut self, c: &Cfg, down: bool, pressed: bool, shows: impl Fn() -> bool, now: Instant) {
        let (up, asked) = (self.up(c, now), self.asked());
        let there = up.board || up.report && !(asked && self.touch_board);
        let idle = c.touch.idle > 0.0 && self.touch_on.is_some_and(|t| now.duration_since(t).as_secs_f32() > c.touch.idle);
        let on = there
            && match c.touch.reach {
                Reach::Held if asked => down,
                Reach::Held => pressed || down && shows(),
                Reach::Toggled => asked != pressed && !idle,
                Reach::Free => asked != pressed && !idle && (asked || !shows()),
                Reach::Never => false,
            };
        if !on {
            self.let_go();
            return;
        }
        if !asked {
            (self.touch_board, self.hand) = (up.board, !shows());
        }
        let held = c.touch.reach == Reach::Held;
        (self.touch_held, self.touch_on) = (held, (!held).then(|| self.touch_on.unwrap_or(now)));
    }

    /// Whether that key would do anything now.
    pub fn touch_counts(&self, c: &Cfg, shows: impl Fn() -> bool, now: Instant) -> bool {
        let up = self.up(c, now);
        (up.board || up.report)
            && match c.touch.reach {
                Reach::Held | Reach::Toggled => true,
                Reach::Free => self.asked() || !shows(),
                Reach::Never => false,
            }
    }

    // ---- the keys ----

    pub fn board_key(&mut self, c: &Cfg, down: bool, now: Instant) {
        let was = std::mem::replace(&mut self.board.down, down);
        match c.keys.board_way {
            Hold::Hold => {
                if down && !was {
                    self.over_report(c, now);
                }
                self.board.held = down;
                if !down && was && !c.board.stay_touched {
                    self.board.pinned = false;
                }
            }
            Hold::Toggle => {
                if down && !was {
                    let up = self.up(c, now).board;
                    (self.board.open, self.board.until, self.board.pinned, self.board.touched) = (!up, None, false, false);
                    if !up {
                        self.over_report(c, now);
                    }
                }
                self.board.held = false;
            }
        }
    }

    /// The scoreboard comes up over the report. Without a way back the report is over with.
    fn over_report(&mut self, c: &Cfg, now: Instant) {
        if c.report.hide_for_board && !c.report.back_after_board && self.up(c, now).report {
            self.report.open = None;
        }
    }

    pub fn report_key(&mut self, c: &Cfg, down: bool, pressed: bool, now: Instant) {
        if c.keys.report_way == Hold::Hold {
            if down && !self.report.held {
                self.open_report(c, now, true);
            } else if !down && self.report.held {
                self.report.open = None;
            }
            self.report.held = down;
        } else if pressed {
            if self.up(c, now).report { self.close_report() } else { self.open_report(c, now, true) }
        }
    }

    /// Closed by hand: it stays closed for this round.
    pub fn close_report(&mut self) {
        (self.report.shut, self.report.open, self.report.pinned) = (self.report.last.clone(), None, false);
    }

    pub fn app_key(&mut self, c: &Cfg, down: bool, pressed: bool, freed: bool, now: Instant) {
        if c.keys.app_way == Hold::Hold {
            if pressed || freed {
                self.set_app(c, down, now);
            }
        } else if pressed {
            self.set_app(c, !self.app, now);
        }
    }

    pub fn set_app(&mut self, c: &Cfg, open: bool, now: Instant) {
        if open && !(c.app.on && c.general.on) || self.app == open {
            return;
        }
        if open && c.report.hide_for_app && !c.report.back_after_app && self.up(c, now).report {
            self.report.open = None;
        }
        // A key held as it opened isn't seen being let go of.
        (self.board.held, self.board.until, self.board.touched) = (false, None, false);
        self.app = open;
        self.let_go();
        if open {
            (self.away, self.editor) = (false, false);
            self.opened += 1;
        }
    }

    /// Whether the application overlay is open. It isn't any more once it, or everything, was
    /// turned off or away.
    fn app_stays(&mut self, c: &Cfg) -> bool {
        self.app &= c.app.on && c.general.on && !self.away;
        self.app
    }

    /// Escape, while the mouse can reach the panels: the innermost thing that is open closes.
    pub fn escape(&mut self, c: &Cfg, now: Instant) -> Option<Closed> {
        let up = self.up(c, now);
        let closed = match () {
            _ if up.app => return None,
            _ if up.editor => Closed::Editor,
            _ if up.board && self.board.pinned => Closed::BoardPin,
            _ if up.board && c.board.esc && !self.board.held => Closed::Board,
            _ if up.report && self.report.pinned => Closed::ReportPin,
            _ if up.report => Closed::Report,
            _ if self.hand => Closed::Mouse,
            _ => return None,
        };
        match closed {
            Closed::Editor => self.editor = false,
            Closed::BoardPin => (self.board.pinned, self.calm) = (false, self.calm + 1),
            Closed::Board => (self.board.open, self.board.until, self.board.touched) = (false, None, false),
            Closed::ReportPin => (self.report.pinned, self.calm) = (false, self.calm + 1),
            Closed::Report => self.close_report(),
            Closed::Mouse => self.let_go(),
        }
        Some(closed)
    }
}

// ---- the one there is ----

static SHOW: Mutex<Option<Show>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<Show>> {
    SHOW.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn with<T>(f: impl FnOnce(&mut Show) -> T) -> T {
    f(lock().get_or_insert_with(Show::default))
}

pub fn up() -> Up {
    let c = super::now();
    with(|s| s.up(&c, Instant::now()))
}

/// Whether anything may move right now.
pub fn moves(c: &Cfg) -> bool {
    c.moves() && !(c.speed.still && phase() == Phase::Action)
}

pub fn phase() -> Phase {
    with(|s| s.phase)
}

pub fn set_phase(phase: Phase) {
    let c = super::now();
    with(|s| s.set_phase(&c, phase, Instant::now()));
}

/// The replay of the kill that decided a match is over by then, counted from the end of the round.
/// Only where Siege saves no rounds: when it does, that says it to half a second.
const REPLAY: Duration = Duration::from_secs(12);
/// How long a match's last screens stay once its last round was saved.
const END_SCREENS: Duration = Duration::from_secs(20);
/// Longer than any round takes, with all that comes before it.
pub const LONGEST: Duration = Duration::from_secs(10 * 60);

/// Whether a match is on right now.
pub fn playing() -> bool {
    let (c, live) = (super::now(), crate::hitlog::live());
    with(|s| s.playing(&c, live, Instant::now()))
}

pub fn goes_on() {
    with(|s| s.goes_on(Instant::now()));
}

pub fn board_over() {
    with(Show::board_over);
}

pub fn set_dropped(at: Option<Instant>) {
    with(|s| s.set_dropped(at));
}

pub fn set_dead(dead: bool) {
    let c = super::now();
    with(|s| s.set_dead(&c, dead, Instant::now()));
}

pub fn new_match() {
    with(Show::new_match);
}

pub fn game_over() {
    with(Show::game_over);
}

/// A round is over: its report comes up, once. Told again of the same round it does nothing.
pub fn round_over(id: &str, number: u32) -> bool {
    let c = super::now();
    let last = crate::board::settled().is_some_and(|t| t.id == id);
    with(|s| s.round_over(&c, (id.to_string(), number), last, Instant::now()))
}

/// The player has left a match that is over.
pub fn left() {
    let c = super::now();
    with(|s| s.left(&c));
}

/// A match is decided: whether its card is to wait for the replay of the last kill.
pub fn finale(id: &str, saved: bool) -> bool {
    let c = super::now();
    with(|s| s.finale(&c, id, saved, Instant::now()))
}

/// The card after a match comes up, for so long.
pub fn card(stay: Duration) {
    with(|s| s.card(Instant::now() + stay));
}

pub fn close_report() {
    with(Show::close_report);
}

/// Opens the report for the player: from the scoreboard, say.
pub fn open_report() {
    let c = super::now();
    with(|s| {
        close(s);
        s.open_report(&c, Instant::now(), true);
    });
    fn close(s: &mut Show) {
        (s.board.open, s.board.until, s.board.pinned, s.board.touched) = (false, None, false, false);
    }
}

pub fn app_open() -> bool {
    with(|s| s.app)
}

/// The same for its window, which closes it when it was turned off meanwhile.
pub fn app_stays(c: &Cfg) -> bool {
    with(|s| s.app_stays(c))
}

/// How often it was opened.
pub fn app_opened() -> u64 {
    with(|s| s.opened)
}

pub fn set_app(open: bool) {
    let c = super::now();
    with(|s| s.set_app(&c, open, Instant::now()));
}

pub fn set_editing(on: bool) {
    with(|s| (s.editor, s.app) = (on, s.app && !on));
}

/// The time a report has left stands still for so long: the pointer is on it, or a fight of it
/// is pinned.
pub fn hold_report(by: Duration) {
    with(|s| {
        if let Some(u) = s.report.open.as_mut().and_then(|o| o.until.as_mut()) {
            *u += by;
        }
    });
}

pub fn report_pinned(on: bool) {
    with(|s| s.report.pinned = on);
}

/// The scoreboard stays while something on it is pinned; while the pointer is only on it, for as
/// long as it is.
pub fn board_held(pinned: bool, touched: bool) {
    with(|s| {
        let there = s.board.held || s.board.open || s.board.until.is_some() || s.board.pinned || s.board.touched;
        (s.board.pinned, s.board.touched) = (pinned && there, touched && there);
    });
}

pub fn calm() -> u64 {
    with(|s| s.calm)
}

/// Somebody is writing in a field of the application overlay: only the key that closes it still
/// counts, and only if it is none that writes. While a key is being chosen there, none does.
pub fn set_typing(writes: bool, chooses: bool) {
    with(|s| (s.typing, s.choosing) = (writes, chooses));
}

/// Takes what the keys asked of a panel.
pub fn asks(mine: impl Fn(&Ask) -> bool) -> Vec<Ask> {
    with(|s| {
        let (take, stay) = s.asks.drain(..).partition(|a| mine(a));
        s.asks = stay;
        take
    })
}

/// Opens the application overlay on a page about somebody.
pub fn go(to: Go) {
    let c = super::now();
    with(|s| {
        s.go = Some(to);
        s.set_app(&c, true, Instant::now());
    });
}

/// Takes what the overlay is to open.
pub fn went() -> Option<Go> {
    with(|s| s.go.take())
}

pub fn wished() -> bool {
    with(|s| !s.wishes.is_empty())
}

pub fn wishes() -> Vec<Wish> {
    with(|s| std::mem::take(&mut s.wishes))
}

/// Whether the mouse was asked for by its key.
pub fn touch_asked() -> bool {
    with(|s| s.asked())
}

/// Whether the mouse is to be taken from the game for it.
pub fn hand() -> bool {
    with(|s| s.hand)
}

pub fn let_go() {
    with(Show::let_go);
}

/// The mouse was used on a panel.
pub fn touched() {
    with(|s| {
        if let Some(t) = &mut s.touch_on {
            *t = Instant::now();
        }
    });
}

pub(super) struct Pressed {
    pub down: bool,
    pub now: bool,
    pub freed: bool,
}

/// What the keys do, one after the other. `keys::poll` says which are down.
pub(super) fn keys(c: &Cfg, now: Instant, quiet: bool, shows: impl Fn() -> bool, of: impl Fn(super::keys::Does) -> Pressed) {
    use super::keys::Does;
    with(|s| {
        let up = |s: &Show| s.up(c, now);
        // In the application overlay only its own keys count, and none while somebody writes.
        let outer = quiet;
        // Its window may have gone without a word on what was being written in it.
        let (typing, choosing) = (s.app && s.typing, s.app && s.choosing);
        let quiet = quiet || typing || choosing;
        let hit = |d: Does| !quiet && of(d).now;
        let there = matches!(s.front, Front::Game | Front::Own) || !c.general.only_siege;
        if !there {
            s.tell(c, now);
            return;
        }
        let app = of(Does::App);
        let writes = c.keys.app.as_ref().is_none_or(|k| k.mods.is_empty() && !matches!(k.input, crate::scripts::HotInput::Key(0x70..=0x87)));
        let still = outer || choosing || typing && writes;
        s.app_key(c, app.down && !still, app.now && !still, app.freed, now);
        if s.app {
            s.board.held = false;
        } else {
            s.board_key(c, of(Does::Board).down && !quiet, now);
            let report = of(Does::Report);
            s.report_key(c, report.down && !quiet, report.now && !quiet, now);
        }
        if hit(Does::Away) {
            s.away = !s.away;
        }
        for (key, wish) in [(Does::All, Wish::All), (Does::Streamer, Wish::Streamer), (Does::Reset, Wish::Reset)] {
            if hit(key) {
                s.wishes.push(wish);
            }
        }
        if hit(Does::Editor) {
            (s.editor, s.app) = (!s.editor, false);
        }
        let touch = of(Does::Touch);
        s.touch_key(c, touch.down && !quiet, touch.now && !quiet, shows, now);
        let seen = up(s);
        for (key, ask, there) in [
            (Does::Tab, Ask::BoardOther, seen.board),
            (Does::Career, Ask::BoardCareer, true),
            (Does::Play, Ask::BoardPlay, true),
            (Does::View, Ask::ReportNext, seen.report),
            (Does::Fights, Ask::ReportPage(0), true),
            (Does::Lobby, Ask::ReportPage(1), true),
            (Does::Round, Ask::ReportPage(2), true),
            (Does::Earlier, Ask::Earlier, seen.report),
            (Does::Later, Ask::Later, seen.report),
            (Does::Latest, Ask::Latest, seen.report),
            (Does::Pin, Ask::Pin, seen.report),
            (Does::Unpin, Ask::Unpin, seen.report),
            (Does::Home, Ask::Page(0), true),
            (Does::Boards, Ask::Page(1), true),
            (Does::Mine, Ask::Page(2), true),
            (Does::Live, Ask::Page(3), true),
            (Does::Settings, Ask::Page(4), true),
            (Does::Search, Ask::Search, true),
        ] {
            if !hit(key) || !there {
                continue;
            }
            // A key for one page of a panel opens the panel on it.
            match ask {
                Ask::Page(_) | Ask::Search => s.set_app(c, true, now),
                Ask::ReportPage(_) if !s.app && !seen.report => s.open_report(c, now, true),
                Ask::BoardCareer | Ask::BoardPlay if !s.app && !seen.board => (s.board.open, s.board.until) = (true, None),
                _ => {}
            }
            s.asks.push(ask);
            // Asked over and over of a panel that isn't there to do it.
            let over = s.asks.len().saturating_sub(16);
            s.asks.drain(..over);
        }
        s.tell(c, now);
    });
}

#[cfg(test)]
mod tests {
    use super::super::cfg::View;
    use super::*;

    struct Game {
        s: Show,
        c: Cfg,
        now: Instant,
    }

    impl Game {
        fn new() -> Self {
            let mut g = Game { s: Show::default(), c: Cfg::default(), now: Instant::now() };
            g.s.set_front(&g.c, Front::Game, false);
            g
        }
        fn up(&self) -> Up {
            self.s.up(&self.c, self.now)
        }
        fn later(&mut self, s: f32) {
            self.now += Duration::from_secs_f32(s);
        }
        fn phase(&mut self, p: Phase) {
            self.s.set_phase(&self.c, p, self.now);
        }
        fn ends(&mut self, n: u32) -> bool {
            self.phase(Phase::Between);
            self.s.round_over(&self.c, ("a".into(), n), false, self.now)
        }
        fn tab(&mut self, down: bool) {
            self.s.board_key(&self.c, down, self.now);
        }
        fn alt_n(&mut self) {
            self.s.report_key(&self.c, true, true, self.now);
            self.s.report_key(&self.c, false, false, self.now);
        }
        fn f2(&mut self) {
            self.s.app_key(&self.c, true, true, false, self.now);
            self.s.set_front(&self.c, if self.s.app { Front::Own } else { Front::Game }, false);
            self.s.app_key(&self.c, false, false, true, self.now);
        }
    }

    #[test]
    fn turning_the_overlay_off_closes_it_for_good() {
        for how in 0..3 {
            let mut g = Game::new();
            g.f2();
            assert!(g.s.app_stays(&g.c) && g.up().app);
            match how {
                0 => g.c.app.on = false,
                1 => g.c.general.on = false,
                _ => g.s.away = true,
            }
            assert!(!g.s.app_stays(&g.c) && !g.s.app);
            // The other two are there again, and it doesn't come back by itself.
            (g.c.app.on, g.c.general.on, g.s.away) = (true, true, false);
            g.s.set_front(&g.c, Front::Game, false);
            g.tab(true);
            assert!(g.up().board && !g.up().app);
        }
    }

    #[test]
    fn the_scoreboard_is_of_the_match_that_is_on_and_of_no_other() {
        let mut g = Game::new();
        let on = |g: &Game, live: bool| g.s.playing(&g.c, live, g.now);
        assert!(!on(&g, true) && !on(&g, false));
        for p in [Phase::Picks, Phase::Prep, Phase::Action, Phase::Between] {
            g.phase(p);
            assert!(on(&g, true) && on(&g, false), "{p:?}");
        }
        // Followed as it goes on, it is over when the menus are back: at once.
        g.phase(Phase::Over);
        assert!(!on(&g, true));
        // By the rounds Siege saves alone, its last screens are still to come.
        assert!(on(&g, false));
        g.later(25.0);
        assert!(!on(&g, false));
        // One that was left in the middle doesn't go on for ever.
        g.phase(Phase::Action);
        g.later(300.0);
        assert!(on(&g, false));
        g.later(400.0);
        assert!(!on(&g, false) && on(&g, true));
        // Asked to come up for the end, it does, and only for as long as that.
        g.c.board.at_match_end = true;
        g.phase(Phase::Over);
        assert!(g.up().board && on(&g, true));
        g.later(g.c.board.stay + 1.0);
        assert!(!g.up().board && !on(&g, true));
    }

    #[test]
    fn the_scoreboard_goes_the_moment_its_key_is_let_go_of() {
        let mut g = Game::new();
        g.phase(Phase::Action);
        // The pointer is on it, and something on it is pinned.
        g.tab(true);
        (g.s.board.touched, g.s.board.pinned) = (true, true);
        assert!(g.up().board);
        g.tab(false);
        assert!(!g.up().board);
        // Unless it was asked to stay for that.
        g.c.board.stay_touched = true;
        g.tab(true);
        g.s.board.touched = true;
        g.tab(false);
        assert!(g.up().board);
        g.s.board.touched = false;
        assert!(!g.up().board);
    }

    #[test]
    fn a_match_that_goes_takes_the_scoreboard_with_it_unless_its_key_is_held() {
        let mut g = Game::new();
        g.phase(Phase::Between);
        g.tab(true);
        g.s.board_over();
        assert!(g.up().board);
        g.tab(false);
        assert!(!g.up().board);
        g.c.keys.board_way = Hold::Toggle;
        g.tab(true);
        g.tab(false);
        assert!(g.up().board);
        g.s.board_over();
        assert!(!g.up().board);
    }

    #[test]
    fn a_dropped_defuser_is_told_of_once_it_has_lain_there_for_a_while() {
        let mut g = Game::new();
        let drop = |g: &mut Game| g.s.set_dropped(Some(g.now));
        g.phase(Phase::Action);
        drop(&mut g);
        g.later(4.9);
        assert!(!g.up().defuser);
        g.later(0.2);
        assert!(g.up().defuser);
        // Somebody has it again; dropped anew, the wait begins anew.
        g.s.set_dropped(None);
        assert!(!g.up().defuser);
        drop(&mut g);
        g.later(3.0);
        assert!(!g.up().defuser);
        g.later(3.0);
        assert!(g.up().defuser);
        // Not under the scoreboard, and not for the dead unless they want it.
        g.tab(true);
        assert!(!g.up().defuser);
        g.tab(false);
        g.s.set_dead(&g.c, true, g.now);
        assert!(!g.up().defuser);
        g.c.defuser.hide_dead = false;
        assert!(g.up().defuser);
        // Neither once the round is over, nor in the next one.
        g.phase(Phase::Between);
        assert!(!g.up().defuser);
        g.phase(Phase::Action);
        assert!(!g.up().defuser);
        drop(&mut g);
        g.c.defuser.wait = 0.0;
        assert!(g.up().defuser);
        g.c.defuser.on = false;
        assert!(!g.up().defuser);
        g.c.defuser.on = true;
        g.s.new_match();
        assert!(!g.up().defuser);
    }

    impl Game {
        /// The key for the mouse is pressed and let go of, with the game's pointer there or not.
        fn middle(&mut self, shows: bool) {
            self.s.touch_key(&self.c, true, true, || shows, self.now);
            self.look(shows);
        }
        /// One look while nothing is pressed.
        fn look(&mut self, shows: bool) {
            self.s.touch_key(&self.c, false, false, || shows, self.now);
        }
        fn mouse(&self) -> (bool, bool) {
            (self.s.asked(), self.s.hand)
        }
    }

    #[test]
    fn the_middle_button_takes_the_mouse_and_letting_go_of_the_scoreboard_gives_it_back() {
        let mut g = Game::new();
        g.phase(Phase::Action);
        // With nothing up the button is the game's.
        assert!(!g.s.touch_counts(&g.c, || false, g.now));
        g.middle(false);
        assert_eq!(g.mouse(), (false, false));
        g.tab(true);
        g.look(false);
        assert_eq!(g.mouse(), (false, false));
        assert!(g.s.touch_counts(&g.c, || false, g.now));
        g.middle(false);
        assert_eq!(g.mouse(), (true, true));
        // The pointer is there now, for it was brought back; the mouse stays taken.
        g.look(true);
        assert_eq!(g.mouse(), (true, true));
        assert!(g.up().board && g.s.touch_counts(&g.c, || true, g.now));
        // Even with something pinned and pointed at.
        (g.s.board.pinned, g.s.board.touched) = (true, true);
        g.tab(false);
        assert!(!g.up().board);
        g.look(true);
        assert_eq!(g.mouse(), (false, false));
        // Pressed a second time it is the game's again, and the scoreboard is still up.
        g.tab(true);
        g.middle(false);
        g.middle(true);
        assert!(g.up().board);
        assert_eq!(g.mouse(), (false, false));
    }

    #[test]
    fn where_the_game_shows_its_pointer_the_button_is_the_games() {
        let mut g = Game::new();
        g.ends(0);
        assert!(g.up().report && !g.s.touch_counts(&g.c, || true, g.now));
        g.middle(true);
        assert_eq!(g.mouse(), (false, false));
        // Asked for by its key alone it is asked for there too, but nothing has to be taken.
        g.c.touch.reach = Reach::Toggled;
        g.middle(true);
        assert_eq!(g.mouse(), (true, false));
        g.c.touch.reach = Reach::Never;
        assert!(!g.s.touch_counts(&g.c, || false, g.now));
        g.middle(false);
        assert_eq!(g.mouse(), (false, false));
        // Held it is only taken for as long.
        g.c.touch.reach = Reach::Held;
        g.s.touch_key(&g.c, true, true, || false, g.now);
        g.s.touch_key(&g.c, true, false, || true, g.now);
        assert_eq!(g.mouse(), (true, true));
        g.look(true);
        assert_eq!(g.mouse(), (false, false));
    }

    #[test]
    fn the_mouse_goes_with_the_panel_it_was_asked_for_on() {
        let mut g = Game::new();
        g.ends(0);
        g.phase(Phase::Between);
        g.middle(false);
        assert_eq!(g.mouse(), (true, true));
        // The scoreboard comes up over the report and goes again: the report still has it.
        g.tab(true);
        g.look(true);
        g.tab(false);
        g.look(true);
        assert!(g.up().report);
        assert_eq!(g.mouse(), (true, true));
        // Escape closes the report, and with it goes the mouse.
        assert_eq!(g.s.escape(&g.c, g.now), Some(Closed::Report));
        g.look(true);
        assert_eq!(g.mouse(), (false, false));
        // Asked for on the scoreboard it goes with that, though the report is back.
        g.alt_n();
        g.tab(true);
        g.middle(false);
        g.tab(false);
        g.look(true);
        assert!(g.up().report);
        assert_eq!(g.mouse(), (false, false));
        // The next round begins and takes the report away.
        g.middle(false);
        assert_eq!(g.mouse(), (true, true));
        g.phase(Phase::Prep);
        g.look(true);
        assert_eq!(g.mouse(), (false, false));
        // While the scoreboard is held Escape gives the mouse back, and the board stays.
        g.tab(true);
        g.middle(false);
        assert_eq!((g.s.escape(&g.c, g.now), g.mouse(), g.up().board), (Some(Closed::Mouse), (false, false), true));
        // The application overlay has the mouse by itself, and another program its own.
        g.middle(false);
        g.s.set_app(&g.c, true, g.now);
        assert_eq!(g.mouse(), (false, false));
        g.s.set_app(&g.c, false, g.now);
        g.tab(true);
        g.middle(false);
        g.s.set_front(&g.c, Front::Own, false);
        assert!(g.up().board && g.s.hand);
        g.s.set_front(&g.c, Front::Other, false);
        assert_eq!(g.mouse(), (false, false));
    }

    #[test]
    fn what_was_being_written_as_it_closed_stops_no_key() {
        let mut g = Game::new();
        g.f2();
        let opened = g.s.opened;
        g.s.typing = true;
        g.f2();
        with(|s| *s = std::mem::take(&mut g.s));
        let board = |d: super::super::keys::Does| Pressed { down: d == super::super::keys::Does::Board, now: d == super::super::keys::Does::Board, freed: false };
        keys(&g.c, g.now, false, || false, board);
        g.s = with(std::mem::take);
        assert!(g.up().board);
        g.tab(false);
        g.f2();
        assert_eq!(g.s.opened, opened + 1);
    }

    #[test]
    fn a_report_closed_by_hand_stays_closed_when_you_die() {
        let mut g = Game::new();
        g.c.report.after_death = true;
        g.ends(3);
        g.s.close_report();
        g.phase(Phase::Action);
        g.s.set_dead(&g.c, true, g.now);
        g.later(5.0);
        assert!(!g.up().report);
        // The next round's is another one.
        g.ends(4);
        g.phase(Phase::Action);
        assert!(!g.up().report);
        g.s.set_dead(&g.c, true, g.now);
        g.later(5.0);
        assert!(g.up().report);
    }

    #[test]
    fn a_round_that_ends_brings_up_one_report() {
        let mut g = Game::new();
        g.phase(Phase::Action);
        assert_eq!(g.up(), Up::default());
        assert!(g.ends(3) && g.up().report);
        // Told of it again, it isn't another one, and figures that come late don't open it either.
        assert!(!g.ends(3));
        g.alt_n();
        assert!(!g.up().report);
        assert!(!g.ends(3) && !g.up().report);
        // It stays until the next round begins, however long that takes.
        g.alt_n();
        g.later(300.0);
        g.phase(Phase::Picks);
        assert!(g.up().report);
        g.phase(Phase::Prep);
        assert!(!g.up().report);
        g.phase(Phase::Action);
        assert!(g.ends(4) && g.up().report);
    }

    #[test]
    fn a_match_goes_on_for_as_long_as_rounds_begin() {
        let mut g = Game::new();
        g.phase(Phase::Prep);
        g.later(599.0);
        assert!(g.s.playing(&g.c, false, g.now));
        g.later(2.0);
        assert!(!g.s.playing(&g.c, false, g.now), "the player has left");
        // Told the same again nothing changes. Another round does it.
        g.phase(Phase::Prep);
        assert!(!g.s.playing(&g.c, false, g.now));
        g.s.goes_on(g.now);
        assert!(g.s.playing(&g.c, false, g.now));
        assert_eq!(g.s.phase, Phase::Prep);
    }

    #[test]
    fn the_last_rounds_report_waits_for_the_card_of_the_match() {
        let mut g = Game::new();
        g.phase(Phase::Action);
        // The round that decides the match: its card first, and the report once that has gone.
        g.s.card(g.now + Duration::from_secs(15));
        assert!(g.ends(6) && !g.up().report);
        g.later(14.9);
        g.phase(Phase::Over);
        assert!(!g.up().report);
        g.later(0.2);
        assert!(g.up().report);
        // One that was up already waits too, and has all of its own time after that.
        (g.c.report.timer, g.c.report.stay) = (true, 10.0);
        g.phase(Phase::Action);
        g.ends(7);
        g.later(1.0);
        assert!(g.up().report);
        g.s.card(g.now + Duration::from_secs(15));
        assert!(!g.up().report);
        g.later(15.1);
        assert!(g.up().report);
        g.later(9.0);
        assert!(g.up().report);
        g.later(1.0);
        assert!(!g.up().report);
        // Asked for by its key it comes at once.
        g.s.card(g.now + Duration::from_secs(15));
        g.alt_n();
        assert!(g.up().report);
    }

    #[test]
    fn the_last_rounds_report_makes_way_for_the_end_screens() {
        let secs = Duration::from_secs;
        // The round that decides the match is over: its report is up while the last kill is shown
        // again, and the card of the match waits.
        let decided = || {
            let mut g = Game::new();
            g.phase(Phase::Action);
            let waits = g.s.finale(&g.c, "a", false, g.now);
            assert!(waits && g.ends(6) && g.up().report);
            g.later(9.0);
            assert!(g.s.finale(&g.c, "a", false, g.now) && g.up().report);
            g
        };
        // Siege has saved the round, which is when that is over; or it saves none, and time says so.
        for saved in [true, false] {
            let mut g = decided();
            g.later(if saved { 1.0 } else { 3.1 });
            assert!(!g.s.finale(&g.c, "a", saved, g.now) && !g.up().report);
            g.s.card(g.now + secs(15));
            // The same round read once more doesn't bring it back, nor does the card going.
            assert!(!g.ends(6));
            g.later(20.0);
            assert!(!g.s.finale(&g.c, "a", true, g.now) && !g.up().report);
            // The player still can, for as long as they like.
            g.alt_n();
            assert!(!g.s.finale(&g.c, "a", true, g.now) && g.up().report);
            // Another match has all of it again.
            g.s.new_match();
            g.phase(Phase::Action);
            assert!(g.ends(0) && g.up().report && g.s.finale(&g.c, "b", false, g.now));
        }
        // Left while the kill was still being shown: the card needn't wait any longer.
        let mut g = decided();
        g.phase(Phase::Over);
        g.s.left(&g.c);
        assert!(!g.up().report && !g.s.finale(&g.c, "a", false, g.now));
        // Where only the saved rounds tell of a match, that is all over when the first is heard.
        let mut g = Game::new();
        g.phase(Phase::Action);
        assert!(!g.s.finale(&g.c, "a", true, g.now));
        g.s.card(g.now + secs(15));
        assert!(!g.ends(6));
        g.later(16.0);
        assert!(!g.up().report);
        // Not wanted, or with no report that could be up then, the card comes at once.
        let ways: [fn(&mut Cfg); 5] = [|c| c.report.make_way = false, |c| c.report.on = false, |c| c.report.at_end = false, |c| c.report.after_match = false, |c| c.report.hides = Hides::Never];
        for off in ways {
            let mut g = Game::new();
            off(&mut g.c);
            assert!(!g.s.finale(&g.c, "a", false, g.now));
        }
        let mut g = Game::new();
        g.c.report.make_way = false;
        g.s.finale(&g.c, "a", false, g.now);
        g.s.card(g.now + secs(15));
        assert!(g.ends(6) && !g.up().report);
        g.later(15.1);
        g.s.finale(&g.c, "a", true, g.now);
        assert!(g.up().report);
    }

    #[test]
    fn the_last_rounds_report_stays_until_the_player_leaves_the_match() {
        for hides in [Hides::Prep, Hides::Picks, Hides::Action] {
            let mut g = Game::new();
            g.c.report.hides = hides;
            g.phase(Phase::Action);
            assert!(g.ends(6) && g.up().report);
            // The match is over and its last screens are up, for as long as they are.
            g.phase(Phase::Over);
            g.later(60.0);
            assert!(g.up().report);
            g.s.left(&g.c);
            assert!(!g.up().report);
            // Nothing brings it back but the player, and then it stays, whatever is heard again.
            assert!(!g.ends(6) && !g.up().report);
            g.phase(Phase::Over);
            g.s.left(&g.c);
            g.alt_n();
            g.s.left(&g.c);
            assert!(g.up().report);
            // Another match takes that away too, and has reports of its own.
            g.s.new_match();
            assert!(!g.up().report);
            g.phase(Phase::Action);
            assert!(g.ends(0) && g.up().report);
        }
    }

    #[test]
    fn leaving_before_the_report_was_up_leaves_it_out() {
        // The card is still there as the player goes.
        let mut g = Game::new();
        g.phase(Phase::Action);
        g.s.card(g.now + Duration::from_secs(15));
        assert!(g.ends(6));
        g.later(8.0);
        g.phase(Phase::Over);
        g.s.left(&g.c);
        g.later(10.0);
        assert!(!g.up().report);
        // Or the round is only heard of once they have gone.
        let mut g = Game::new();
        g.phase(Phase::Over);
        g.s.left(&g.c);
        assert!(!g.s.round_over(&g.c, ("a".into(), 6), true, g.now) && !g.up().report);
        // One that is to go by hand alone does.
        let mut g = Game::new();
        g.c.report.hides = Hides::Never;
        g.ends(6);
        g.phase(Phase::Over);
        g.s.left(&g.c);
        assert!(g.up().report);
    }

    #[test]
    fn the_last_round_can_go_without_a_report() {
        let mut g = Game::new();
        g.c.report.after_match = false;
        g.phase(Phase::Action);
        assert!(g.ends(5) && g.up().report);
        g.phase(Phase::Action);
        g.phase(Phase::Between);
        // It is known at once that this one decided the match.
        assert!(!g.s.round_over(&g.c, ("a".into(), 6), true, g.now) && !g.up().report);
        g.alt_n();
        assert!(g.up().report);
    }

    #[test]
    fn it_can_have_a_time_of_its_own() {
        let mut g = Game::new();
        (g.c.report.timer, g.c.report.stay, g.c.report.delay) = (true, 10.0, 2.0);
        g.ends(0);
        assert!(!g.up().report);
        g.later(2.1);
        assert!(g.up().report);
        g.later(10.0);
        assert!(!g.up().report);
        // Opened by hand it stays.
        g.alt_n();
        g.later(500.0);
        assert!(g.up().report);
        (g.c.report.hides, g.c.report.at_end) = (Hides::Never, false);
        for p in [Phase::Picks, Phase::Prep, Phase::Action] {
            g.phase(p);
        }
        assert!(g.up().report);
        g.s.close_report();
        assert!(!g.ends(1) && !g.up().report);
    }

    #[test]
    fn the_scoreboard_goes_with_its_key_and_the_report_comes_back() {
        let mut g = Game::new();
        g.ends(0);
        g.tab(true);
        // Held down, the key repeats itself.
        for _ in 0..5 {
            g.tab(true);
        }
        assert_eq!(g.up(), Up { board: true, ..Default::default() });
        g.tab(false);
        assert_eq!(g.up(), Up { report: true, ..Default::default() });
        // One that ran out meanwhile doesn't.
        g.tab(true);
        g.phase(Phase::Prep);
        g.tab(false);
        assert_eq!(g.up(), Up::default());
        // Both, if that is wanted; and gone for good, if that is.
        g.ends(1);
        g.c.report.hide_for_board = false;
        g.tab(true);
        assert!(g.up().board && g.up().report);
        g.tab(false);
        (g.c.report.hide_for_board, g.c.report.back_after_board) = (true, false);
        g.tab(true);
        g.tab(false);
        assert_eq!(g.up(), Up::default());
    }

    #[test]
    fn the_application_comes_before_everything() {
        let mut g = Game::new();
        g.ends(0);
        g.tab(true);
        g.f2();
        assert_eq!(g.up(), Up { app: true, ..Default::default() });
        // The next round ends meanwhile: nothing closes it.
        g.phase(Phase::Prep);
        g.phase(Phase::Action);
        assert!(g.ends(1));
        assert_eq!(g.up(), Up { app: true, ..Default::default() });
        // Closed, the report is there, and not a scoreboard whose key was let go of.
        g.f2();
        assert_eq!(g.up(), Up { report: true, ..Default::default() });
        // One that was closed by hand stays closed.
        g.alt_n();
        g.f2();
        g.f2();
        assert_eq!(g.up(), Up::default());
        // And one whose round is long over isn't brought back.
        g.phase(Phase::Action);
        g.ends(2);
        g.f2();
        g.phase(Phase::Prep);
        g.f2();
        assert_eq!(g.up(), Up::default());
    }

    #[test]
    fn nothing_is_stuck_when_the_game_goes_away() {
        let mut g = Game::new();
        g.ends(0);
        g.tab(true);
        // Alt and Tab: the game is gone before the key is let go of.
        g.s.set_front(&g.c, Front::Other, false);
        assert_eq!(g.up(), Up::default());
        g.s.set_front(&g.c, Front::Game, false);
        assert_eq!(g.up(), Up { report: true, ..Default::default() });
        g.f2();
        assert!(g.up().app);
        g.s.set_front(&g.c, Front::Other, false);
        g.s.set_front(&g.c, Front::Game, false);
        assert_eq!(g.up(), Up { report: true, ..Default::default() });
        g.c.general.restore = false;
        g.s.set_front(&g.c, Front::Other, false);
        g.s.set_front(&g.c, Front::Game, false);
        assert_eq!(g.up(), Up::default());
        // The game closed with everything open.
        g.ends(1);
        g.tab(true);
        g.s.game_over();
        assert_eq!(g.up(), Up::default());
        // Over any window, if that is asked for; not while the game is put away.
        g.c.general.only_siege = false;
        g.s.set_front(&g.c, Front::Other, false);
        g.tab(true);
        assert!(g.up().board);
        g.s.set_front(&g.c, Front::Other, true);
        assert!(!g.up().board);
    }

    #[test]
    fn toggled_it_opens_and_closes() {
        let mut g = Game::new();
        g.c.keys.board_way = Hold::Toggle;
        for up in [true, false, true] {
            g.tab(true);
            g.tab(true);
            g.tab(false);
            assert_eq!(g.up().board, up);
        }
        g.c.keys.report_way = Hold::Hold;
        g.tab(true);
        g.tab(false);
        g.s.report_key(&g.c, true, true, g.now);
        assert!(g.up().report);
        g.s.report_key(&g.c, false, false, g.now);
        assert!(!g.up().report);
        g.c.keys.app_way = Hold::Hold;
        g.s.app_key(&g.c, true, true, false, g.now);
        assert!(g.up().app);
        g.s.app_key(&g.c, false, false, true, g.now);
        assert!(!g.up().app);
    }

    #[test]
    fn the_scoreboard_can_come_up_by_itself() {
        let mut g = Game::new();
        g.phase(Phase::Action);
        g.ends(0);
        assert!(!g.up().board);
        (g.c.board.at_end, g.c.board.after_death, g.c.board.stay) = (true, true, 5.0);
        g.phase(Phase::Action);
        g.s.set_dead(&g.c, true, g.now);
        assert!(g.up().board);
        g.later(6.0);
        assert!(!g.up().board);
        g.ends(1);
        assert!(g.up().board);
        g.phase(Phase::Action);
        assert!(!g.up().board);
        // Never during the action phase, and not while watching others.
        g.c.board.hide_action = true;
        g.tab(true);
        assert!(!g.up().board);
        (g.c.board.hide_action, g.c.general.spectating) = (false, false);
        assert!(g.up().board);
        g.s.set_dead(&g.c, true, g.now);
        assert!(!g.up().board);
    }

    #[test]
    fn after_a_death_the_rounds_before_can_be_looked_at() {
        let mut g = Game::new();
        g.c.report.after_death = true;
        g.phase(Phase::Action);
        g.s.set_dead(&g.c, true, g.now);
        // Of the first round nothing is known yet.
        assert!(!g.up().report);
        g.ends(0);
        g.phase(Phase::Action);
        g.s.set_dead(&g.c, true, g.now);
        assert!(g.up().report);
    }

    #[test]
    fn escape_closes_the_innermost_first() {
        let mut g = Game::new();
        g.c.board.stay_touched = true;
        g.ends(0);
        g.s.report.pinned = true;
        g.s.board.open = true;
        g.s.board.pinned = true;
        g.c.report.hide_for_board = false;
        let mut esc = || g.s.escape(&g.c, g.now);
        assert_eq!([esc(), esc(), esc(), esc(), esc()], [Some(Closed::BoardPin), Some(Closed::Board), Some(Closed::ReportPin), Some(Closed::Report), None]);
        // While its key holds it, Escape doesn't close the scoreboard.
        g.tab(true);
        assert_eq!(g.s.escape(&g.c, g.now), None);
        // Pinned, it stays when the key is let go of.
        g.s.board.pinned = true;
        g.tab(false);
        assert!(g.up().board);
        g.phase(Phase::Action);
        assert!(!g.up().board);
    }

    #[test]
    fn what_is_turned_off_stays_off() {
        for off in [(|c: &mut Cfg| c.general.on = false) as fn(&mut Cfg), |c| (c.board.on, c.report.on, c.app.on) = (false, false, false)] {
            let mut g = Game::new();
            off(&mut g.c);
            g.ends(0);
            g.tab(true);
            assert_eq!(g.up(), Up::default());
            g.s.set_app(&g.c, true, g.now);
            assert_eq!(g.up(), Up::default());
        }
        // One of them alone doesn't take the others with it.
        let mut g = Game::new();
        g.c.board.on = false;
        g.ends(0);
        g.tab(true);
        assert_eq!(g.up(), Up { report: true, ..Default::default() });
        assert_eq!(g.c.report.view, View::Fights);
        // Hidden outside of matches.
        let mut g = Game::new();
        g.c.general.hide_menu = true;
        g.tab(true);
        assert!(!g.up().board);
        g.phase(Phase::Picks);
        assert!(g.up().board);
    }
}
