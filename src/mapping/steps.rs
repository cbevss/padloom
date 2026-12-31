//! Plays the list of steps of an advanced rebind: what is pressed and for how long, the waits,
//! the part for a longer press, for letting go and for how far a trigger or stick is pushed, and
//! the parts that take turns from one press to the next.

use super::{Ctx, Sink, pop_sets, pulse_down, pulse_up};
use crate::model::{Action, Advanced, MoveDir, SetMode, Step};

/// How much a trigger or stick has to come back before it counts as out of a zone, so that one
/// resting right on the edge doesn't go in and out of it.
const SLACK: f32 = 0.03;

/// One turn of a list: what is for each distance pushed, and what is for letting go after how long.
#[derive(Clone, PartialEq, Debug, Default)]
struct Turn {
    zones: Vec<(f32, Vec<Step>)>,
    releases: Vec<(f64, Vec<Step>)>,
}

/// The turns a list is made of, leaving out those with nothing in them.
fn turns(steps: &[Step]) -> Vec<Turn> {
    steps.split(|s| *s == Step::Cycle).map(turn).filter(|t| t.zones.iter().any(|z| !z.1.is_empty()) || !t.releases.is_empty()).collect()
}

fn turn(steps: &[Step]) -> Turn {
    let mut t = Turn { zones: vec![(0.0, Vec::new())], releases: Vec::new() };
    let (mut far, mut long, mut letting_go) = (0.0, 0.0, false);
    for s in steps {
        match s {
            Step::Distance { percent } => {
                far += *percent as f32 / 100.0;
                // A little under all the way, which not every trigger gets to.
                t.zones.push((far.min(0.97), Vec::new()));
                letting_go = false;
            }
            Step::Release { ms } => {
                long += *ms as f64 / 1000.0;
                t.releases.push((long, Vec::new()));
                letting_go = true;
            }
            _ => {
                // A longer press is about the input held, so it is no longer about letting go.
                letting_go &= !matches!(s, Step::Hold { .. });
                let list = if letting_go { t.releases.last_mut().map(|r| &mut r.1) } else { t.zones.last_mut().map(|z| &mut z.1) };
                if let Some(list) = list {
                    list.push(s.clone());
                }
            }
        }
    }
    t
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum State {
    #[default]
    Idle,
    /// The next step is to be done now.
    Go,
    /// What is pressed stays so until then.
    Delay(f64),
    /// What is pressed is let go of then, and nothing is for so long after.
    Press(f64, f64),
    Pause(f64),
    Hold(f64),
    /// All done; what is pressed stays so for as long as the input is.
    Done,
}

#[derive(Default)]
pub(super) struct Run {
    /// The list this is about, and whose turn it is on the next press.
    list: Vec<Step>,
    next: usize,
    turn: Turn,
    zone: usize,
    steps: Vec<Step>,
    at: usize,
    /// The steps that are down, by their place in the list, and whether they count for sets too.
    down: Vec<(usize, bool)>,
    state: State,
    held: bool,
    since: f64,
    /// What the time of a longer press counts from.
    hold_from: f64,
    let_go_at: f64,
    /// How long what is pressed next is to be, when that was said.
    timed: Option<f64>,
    after: Option<usize>,
    /// The set gone to with a press that is to bring it back too.
    pub went: Option<u8>,
}

impl Run {
    /// One look. `held` is the input with toggle and turbo counted in, `reach` how far it is
    /// pushed, and `sets` whether steps that change sets count (they don't as turbo repeats).
    pub fn look<S: Sink>(&mut self, a: &Advanced, held: bool, reach: f32, sets: bool, now: f64, ctx: &mut Ctx<S>) {
        let press = a.press_ms.clamp(1, 60_000) as f64 / 1000.0;
        if held && !self.held {
            self.begin(a, now, ctx);
        } else if !held && self.held {
            self.let_go_at = now;
            let long = now - self.since;
            self.after = self.turn.releases.iter().rposition(|r| long >= r.0);
            // A list that is pressing something for its time, or pausing, goes on by itself.
            if !matches!(self.state, State::Go | State::Press(..) | State::Pause(_)) {
                self.up(ctx);
                self.state = State::Idle;
            }
        }
        let fresh = held && !self.held;
        self.held = held;
        if held {
            let zone = self.turn.zones.iter().enumerate().rposition(|(i, z)| reach >= z.0 - if i > 0 && i <= self.zone && !fresh { SLACK } else { 1e-4 }).unwrap_or(0);
            if fresh || zone != self.zone {
                self.up(ctx);
                self.zone = zone;
                self.steps = self.turn.zones.get(zone).map(|z| z.1.clone()).unwrap_or_default();
                (self.at, self.timed, self.hold_from) = (0, None, now);
                self.state = State::Go;
            }
        }
        self.play(press, sets, now, ctx);
        // What goes on for as long as it is down.
        for (i, _) in &self.down {
            match &self.steps[*i] {
                Step::Move { dir, speed } => {
                    let by = (*speed).min(20_000) as f32 * reach.clamp(0.0, 1.0);
                    let (x, y) = match dir {
                        MoveDir::Up => (0.0, -by),
                        MoveDir::Down => (0.0, by),
                        MoveDir::Left => (-by, 0.0),
                        MoveDir::Right => (by, 0.0),
                    };
                    ctx.mux.drift[0] += x;
                    ctx.mux.drift[1] += y;
                }
                Step::MouseSpeed { percent } => ctx.mux.speed_next *= (*percent).clamp(1, 1000) as f32 / 100.0,
                _ => {}
            }
        }
    }

    fn begin<S: Sink>(&mut self, a: &Advanced, now: f64, ctx: &mut Ctx<S>) {
        self.up(ctx);
        if self.list != a.steps {
            self.list.clone_from(&a.steps);
            self.next = 0;
        }
        if a.reset && now - self.let_go_at > a.reset_ms as f64 / 1000.0 {
            self.next = 0;
        }
        let all = turns(&a.steps);
        self.turn = all.get(self.next % all.len().max(1)).cloned().unwrap_or_default();
        self.next = (self.next + 1) % all.len().max(1);
        (self.since, self.after, self.state) = (now, None, State::Idle);
    }

    fn play<S: Sink>(&mut self, press: f64, sets: bool, now: f64, ctx: &mut Ctx<S>) {
        // Every step ends in going on or in a wait, so this many looks are more than enough.
        for _ in 0..self.steps.len() * 3 + 64 {
            match self.state {
                State::Idle => match self.after.filter(|_| !self.held) {
                    Some(n) => {
                        self.after = None;
                        self.steps = self.turn.releases[n].1.clone();
                        (self.at, self.timed) = (0, None);
                        self.state = State::Go;
                    }
                    None => return,
                },
                State::Go => self.step(self.timed.unwrap_or(press), sets, now, ctx),
                State::Delay(until) | State::Pause(until) if now >= until => self.state = State::Go,
                State::Press(until, then) if now >= until => {
                    self.up(ctx);
                    self.timed = None;
                    self.state = if then > 0.0 { State::Pause(now + then) } else { State::Go };
                }
                State::Hold(until) if now >= until => {
                    self.up(ctx);
                    self.hold_from = now;
                    self.state = State::Go;
                }
                _ => return,
            }
        }
    }

    /// Does the step whose turn it is, or finds that something has to be waited for first.
    fn step<S: Sink>(&mut self, press: f64, sets: bool, now: f64, ctx: &mut Ctx<S>) {
        let secs = |ms: u32| ms.min(3_600_000) as f64 / 1000.0;
        // What was given a time is let go of before the list goes on to anything but more of it.
        let owed = self.timed.is_some() && !self.down.is_empty();
        let Some(step) = self.steps.get(self.at) else {
            self.state = match self.held {
                _ if !self.down.is_empty() && (owed || !self.held) => State::Press(now + press, 0.0),
                true => State::Done,
                false => State::Idle,
            };
            return;
        };
        match step {
            Step::Do { actions } => {
                pulse_down(actions, ctx, sets);
                if let Some(Action::Set { index, .. }) = actions.iter().find(|a| sets && matches!(a, Action::Set { mode: SetMode::Toggle, .. })) {
                    self.went = Some(*index);
                }
                self.down.push((self.at, sets));
            }
            Step::Move { .. } | Step::MouseSpeed { .. } => self.down.push((self.at, sets)),
            Step::Profile { name } => ctx.mux.sink.load_profile(name),
            Step::Pause { ms } if !self.down.is_empty() => self.state = State::Press(now + press, secs(*ms)),
            Step::Pause { ms } => self.state = State::Pause(now + secs(*ms)),
            Step::PressTime { .. } if !self.down.is_empty() => return self.state = State::Press(now + press, 0.0),
            Step::PressTime { ms } => self.timed = Some(secs(*ms).max(0.001)),
            Step::Delay { .. } | Step::Hold { .. } if owed => return self.state = State::Press(now + press, 0.0),
            Step::Delay { ms } => self.state = State::Delay(now + secs(*ms)),
            Step::Hold { ms } if self.held => self.state = State::Hold(self.hold_from + secs(*ms)),
            // Nobody holds it any more, so what is for a longer press isn't for this one.
            Step::Hold { .. } => return self.at = self.steps.len(),
            Step::Release { .. } | Step::Distance { .. } | Step::Cycle => {}
        }
        self.at += 1;
    }

    /// Lets go of whatever is down.
    fn up<S: Sink>(&mut self, ctx: &mut Ctx<S>) {
        for (i, sets) in std::mem::take(&mut self.down).into_iter().rev() {
            if let Some(Step::Do { actions }) = self.steps.get(i) {
                pulse_up(actions, ctx);
                if sets {
                    pop_sets(actions, ctx);
                }
            }
        }
    }

    /// Ends it here and now.
    pub fn stop<S: Sink>(&mut self, ctx: &mut Ctx<S>) {
        self.up(ctx);
        (self.held, self.after, self.state) = (false, None, State::Idle);
    }
}

#[cfg(test)]
mod tests;
