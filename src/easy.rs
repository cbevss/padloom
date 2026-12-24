//! Playing with one hand, and pressing once in place of holding. This stands between the
//! controller and everything else, so it works the same for keys, for the virtual controller
//! and for the on-screen keyboard: they are only ever shown the inputs that come out of here.

use crate::mapping::PadSnapshot;
use crate::model::{Btn, Easy, PadTarget, Side, BTN_COUNT};

/// How long the stick has to stay clicked in for that to be the click itself, in seconds.
/// Let go sooner, it swaps the sides.
pub const CLICK_AFTER: f64 = 0.35;

/// The buttons at one side of a controller, each with the one at the same place on the other.
const PAIRS: [(Btn, Btn); 6] = [(Btn::DUp, Btn::Y), (Btn::DRight, Btn::B), (Btn::DDown, Btn::A), (Btn::DLeft, Btn::X), (Btn::LB, Btn::RB), (Btn::Back, Btn::Start)];

/// The stick whose click swaps the sides, for a hand.
pub fn swap_button(hand: Side) -> Btn {
    if hand == Side::Left { Btn::LStick } else { Btn::RStick }
}

#[derive(Default, Clone, Debug)]
pub struct State {
    /// The hand's inputs stand for the other side's.
    pub swapped: bool,
    swap_down: Option<f64>,
    /// For each input of the hand, which side it stood for when it was pressed: it goes on
    /// standing for that until it is let go, so swapping never lets go of what is held.
    stands: [Option<bool>; PAIRS.len() + 1],
    /// Inputs that stay down by themselves, and whether each was down a moment ago.
    kept: Vec<PadTarget>,
    was: Vec<PadTarget>,
    /// Another button has been pressed since something was kept.
    used: bool,
}

fn is_down(s: &PadSnapshot, t: PadTarget, was: bool) -> bool {
    // A trigger has to come well back up before it can be pressed anew.
    let pulled = |v: f32| v >= if was { 0.25 } else { 0.45 };
    match t {
        PadTarget::Button(b) => s.buttons[b.index()],
        PadTarget::LeftTrigger => pulled(s.triggers[0]),
        PadTarget::RightTrigger => pulled(s.triggers[1]),
    }
}

fn set(s: &mut PadSnapshot, t: PadTarget, down: bool) {
    match t {
        PadTarget::Button(b) => s.buttons[b.index()] = down,
        PadTarget::LeftTrigger => s.triggers[0] = f32::from(u8::from(down)),
        PadTarget::RightTrigger => s.triggers[1] = f32::from(u8::from(down)),
    }
}

impl State {
    /// What the controller is taken to be doing. Says also whether the sides were just swapped.
    pub fn apply(&mut self, e: &Easy, real: &PadSnapshot, now: f64) -> (PadSnapshot, bool) {
        if *e == Easy::default() {
            *self = State::default();
            return (*real, false);
        }
        let mut out = *real;
        let swapped = match e.hand {
            Some(hand) => self.one_hand(e, hand, real, &mut out, now),
            None => {
                (self.swapped, self.swap_down, self.stands) = Default::default();
                false
            }
        };
        self.press_once(e, &mut out);
        (out, swapped)
    }

    fn one_hand(&mut self, e: &Easy, hand: Side, real: &PadSnapshot, out: &mut PadSnapshot, now: f64) -> bool {
        let (near, far) = (hand.idx(), 1 - hand.idx());
        let own = |pair: (Btn, Btn)| if hand == Side::Left { pair } else { (pair.1, pair.0) };

        // The stick's click: let go at once it swaps the sides, held it is the click itself.
        let click = swap_button(hand);
        let mut turned = false;
        out.buttons[click.index()] = false;
        match (real.buttons[click.index()], self.swap_down) {
            (true, None) => self.swap_down = Some(now),
            (true, Some(since)) if now - since >= CLICK_AFTER => {
                let as_if = if self.swapped { swap_button(if hand == Side::Left { Side::Right } else { Side::Left }) } else { click };
                out.buttons[as_if.index()] = true;
            }
            (false, Some(since)) => {
                self.swap_down = None;
                if now - since < CLICK_AFTER {
                    self.swapped = !self.swapped;
                    turned = true;
                }
            }
            _ => {}
        }

        // Buttons and the trigger, each for the side it was pressed on.
        for (i, pair) in PAIRS.into_iter().enumerate() {
            let (mine, other) = own(pair);
            if !real.buttons[mine.index()] {
                self.stands[i] = None;
                continue;
            }
            if *self.stands[i].get_or_insert(self.swapped) {
                // Unless the other side's own button is down too, it alone is what's pressed.
                out.buttons[mine.index()] = false;
                out.buttons[other.index()] = true;
            }
        }
        let last = PAIRS.len();
        if real.triggers[near] < 0.02 {
            self.stands[last] = None;
        } else if *self.stands[last].get_or_insert(self.swapped) {
            out.triggers[near] = 0.0;
            out.triggers[far] = real.triggers[far].max(real.triggers[near]);
        }

        // The stick, and whatever the other one adds if it is touched at all.
        let [x, y] = real.sticks[near];
        let rest = real.sticks[far];
        let add = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]).clamp(-1.0, 1.0), (a[1] + b[1]).clamp(-1.0, 1.0)];
        let mut sticks = [[0.0; 2]; 2];
        if e.steer {
            // Forward and back walks, to the sides turns; swapped, the stick looks around freely.
            sticks = if self.swapped { [[0.0; 2], [x, y]] } else { [[0.0, y], [x, 0.0]] };
        } else {
            sticks[if self.swapped { far } else { near }] = [x, y];
        }
        sticks[far] = add(sticks[far], rest);
        out.sticks = sticks;
        turned
    }

    /// The inputs that are pressed once to go down and once more to come up.
    fn press_once(&mut self, e: &Easy, out: &mut PadSnapshot) {
        self.kept.retain(|k| e.latch.contains(k));
        let seen = *out;
        let mut down_now = Vec::new();
        for t in &e.latch {
            let before = self.was.contains(t);
            let down = is_down(&seen, *t, before);
            if down {
                down_now.push(*t);
                if !before {
                    match self.kept.iter().position(|k| k == t) {
                        Some(at) => {
                            self.kept.remove(at);
                        }
                        None => {
                            self.kept.push(*t);
                            self.used = false;
                        }
                    }
                }
            }
        }
        self.was = down_now;
        if e.sticky && !self.kept.is_empty() {
            // Any other button, pressed and let go, lets go of what is kept with it.
            let others = (0..BTN_COUNT).any(|i| seen.buttons[i] && !e.latch.iter().any(|t| matches!(t, PadTarget::Button(b) if b.index() == i)))
                || [PadTarget::LeftTrigger, PadTarget::RightTrigger].into_iter().any(|t| !e.latch.contains(&t) && is_down(&seen, t, self.used));
            if others {
                self.used = true;
            } else if std::mem::take(&mut self.used) {
                self.kept.clear();
            }
        }
        for t in &e.latch {
            set(out, *t, self.kept.contains(t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(buttons: &[Btn]) -> PadSnapshot {
        let mut s = PadSnapshot::default();
        for b in buttons {
            s.buttons[b.index()] = true;
        }
        s
    }

    fn held(s: &PadSnapshot) -> Vec<Btn> {
        Btn::ALL.iter().copied().filter(|b| s.buttons[b.index()]).collect()
    }

    #[test]
    fn with_nothing_chosen_the_controller_is_left_alone() {
        let mut s = pad(&[Btn::A, Btn::LStick]);
        s.sticks = [[0.3, -0.4], [1.0, 0.0]];
        s.triggers = [0.2, 1.0];
        assert_eq!(State::default().apply(&Easy::default(), &s, 0.0), (s, false));
    }

    #[test]
    fn one_hand_reaches_both_sides() {
        let e = Easy { hand: Some(Side::Left), ..Default::default() };
        let mut st = State::default();
        assert_eq!(held(&st.apply(&e, &pad(&[Btn::DDown]), 0.0).0), [Btn::DDown]);
        // A short click of the stick swaps, and is not itself a click.
        assert_eq!(held(&st.apply(&e, &pad(&[Btn::DDown, Btn::LStick]), 0.1).0), [Btn::DDown]);
        let (out, swapped) = st.apply(&e, &pad(&[Btn::DDown]), 0.2);
        // What was held before the swap is still what it was.
        assert_eq!((held(&out), swapped), (vec![Btn::DDown], true));
        st.apply(&e, &pad(&[]), 0.3);
        let mut s = pad(&[Btn::DDown, Btn::LB, Btn::Back]);
        s.sticks[0] = [0.5, 0.6];
        s.triggers[0] = 0.7;
        let (out, _) = st.apply(&e, &s, 0.4);
        assert_eq!(held(&out).len(), 3);
        assert!([Btn::A, Btn::RB, Btn::Start].iter().all(|b| out.buttons[b.index()]));
        assert_eq!((out.sticks, out.triggers), ([[0.0; 2], [0.5, 0.6]], [0.0, 0.7]));
        // Held, the click is the other stick's.
        st.apply(&e, &pad(&[Btn::LStick]), 1.0);
        assert_eq!(held(&st.apply(&e, &pad(&[Btn::LStick]), 1.0 + CLICK_AFTER).0), [Btn::RStick]);
        let (out, swapped) = st.apply(&e, &pad(&[]), 1.5);
        assert!(held(&out).is_empty() && !swapped && st.swapped);
    }

    #[test]
    fn the_right_hand_is_the_mirror_of_the_left() {
        let e = Easy { hand: Some(Side::Right), ..Default::default() };
        let mut st = State { swapped: true, ..Default::default() };
        let mut s = pad(&[Btn::Y, Btn::RB]);
        s.sticks[1] = [-0.5, 1.0];
        s.triggers[1] = 1.0;
        let (out, _) = st.apply(&e, &s, 0.0);
        assert!(out.buttons[Btn::DUp.index()] && out.buttons[Btn::LB.index()] && held(&out).len() == 2);
        assert_eq!((out.sticks, out.triggers), ([[-0.5, 1.0], [0.0; 2]], [1.0, 0.0]));
    }

    #[test]
    fn one_stick_walks_and_turns() {
        for hand in [Side::Left, Side::Right] {
            let e = Easy { hand: Some(hand), steer: true, ..Default::default() };
            let mut st = State::default();
            let mut s = PadSnapshot::default();
            s.sticks[hand.idx()] = [0.8, 0.6];
            assert_eq!(st.apply(&e, &s, 0.0).0.sticks, [[0.0, 0.6], [0.8, 0.0]]);
            st.swapped = true;
            assert_eq!(st.apply(&e, &s, 0.0).0.sticks, [[0.0; 2], [0.8, 0.6]]);
        }
    }

    #[test]
    fn pressed_once_it_stays_until_pressed_again() {
        let e = Easy { latch: vec![PadTarget::LeftTrigger, PadTarget::Button(Btn::B)], ..Default::default() };
        let mut st = State::default();
        let mut s = PadSnapshot::default();
        let mut go = |s: &PadSnapshot, t: f64| st.apply(&e, s, t).0;
        s.triggers[0] = 0.9;
        assert_eq!(go(&s, 0.0).triggers[0], 1.0);
        s.triggers[0] = 0.0;
        assert_eq!(go(&s, 0.1).triggers[0], 1.0);
        // Pressing something else changes nothing.
        s.buttons[Btn::A.index()] = true;
        let out = go(&s, 0.2);
        assert!(out.buttons[Btn::A.index()] && out.triggers[0] == 1.0);
        s = PadSnapshot::default();
        s.triggers[0] = 1.0;
        assert_eq!(go(&s, 0.3).triggers[0], 0.0);
        assert_eq!(go(&PadSnapshot::default(), 0.4), PadSnapshot::default());
    }

    #[test]
    fn a_sticky_button_lets_go_after_the_next_press() {
        let e = Easy { latch: vec![PadTarget::Button(Btn::LB)], sticky: true, ..Default::default() };
        let mut st = State::default();
        st.apply(&e, &pad(&[Btn::LB]), 0.0);
        assert_eq!(held(&st.apply(&e, &pad(&[]), 0.1).0), [Btn::LB]);
        let both = st.apply(&e, &pad(&[Btn::X]), 0.2).0;
        assert!(both.buttons[Btn::X.index()] && both.buttons[Btn::LB.index()]);
        assert!(held(&st.apply(&e, &pad(&[]), 0.3).0).is_empty());
    }
}
