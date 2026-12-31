use crate::mapping::{KbmRuntime, Mux, PadRuntime, PadSnapshot, Sink};
use crate::model::*;

/// Writes down what is sent, and when: "120 +B" is B going down 120 ms in, to the nearest 10.
#[derive(Default)]
struct Rec {
    now: u32,
    log: Vec<String>,
    moved: [i32; 2],
    profile: Option<String>,
}

impl Rec {
    fn say(&mut self, what: String) {
        self.log.push(format!("{} {what}", self.now / 10 * 10));
    }
}

impl Sink for Rec {
    fn key(&mut self, vk: u16, down: bool) {
        self.say(format!("{}{}", if down { '+' } else { '-' }, vk as u8 as char));
    }
    fn wheel(&mut self, dir: WheelDir, n: i32) {
        self.say(format!("wheel {dir:?} {n}"));
    }
    fn mouse_move(&mut self, dx: i32, dy: i32) {
        self.moved[0] += dx;
        self.moved[1] += dy;
    }
    fn mouse_abs(&mut self, _: f32, _: f32) {}
    fn text(&mut self, t: &str) {
        self.say(format!("types {t}"));
    }
    fn run(&mut self, c: &str) {
        self.say(format!("runs {c}"));
    }
    fn run_macro(&mut self, s: &[MacroStep]) {
        self.say(format!("macro of {}", s.len()));
    }
    fn run_macro_ref(&mut self, n: &str) {
        self.say(format!("macro {n}"));
    }
    fn load_profile(&mut self, name: &str) {
        self.say(format!("profile {name}"));
        self.profile = Some(name.to_string());
    }
}

const X: u16 = b'X' as u16;

fn press(keys: &str) -> Step {
    Step::Do { actions: keys.bytes().map(|k| Action::Key { vk: k as u16 }).collect() }
}

fn does(steps: &[Step]) -> Binding {
    Binding { adv: Advanced { on: true, steps: steps.to_vec(), ..Default::default() }, ..Default::default() }
}

fn profile(b: Binding) -> Profile {
    let mut p = Profile::default();
    p.sets[0].keys.insert(X, b);
    p
}

/// Presses X from and to these times, looking every millisecond.
fn sent(p: &Profile, downs: &[(u32, u32)], until: u32) -> Rec {
    let (mut mux, mut rt) = (Mux::new(Rec::default()), KbmRuntime::default());
    for ms in 0..=until {
        mux.sink.now = ms;
        rt.tick(|vk| vk == X && downs.iter().any(|d| (d.0..d.1).contains(&ms)), p, ms as f64 / 1000.0, &mut mux);
        mux.tick_wheel(0.001, 10.0);
        mux.tick_mouse(0.001);
    }
    mux.sink
}

fn log(b: Binding, downs: &[(u32, u32)], until: u32) -> String {
    sent(&profile(b), downs, until).log.join(", ")
}

#[test]
fn steps_are_held_together_until_the_key_is_let_go_of() {
    let b = does(&[press("A"), press("BC")]);
    assert_eq!(log(b.clone(), &[(0, 300)], 500), "0 +A, 0 +B, 0 +C, 300 -C, 300 -B, 300 -A");
    // What it did before isn't what it does while the steps are on, and it is again after.
    let old = Binding { actions: vec![Action::Key { vk: b'Q' as u16 }], ..b };
    assert_eq!(log(old.clone(), &[(0, 100)], 200), "0 +A, 0 +B, 0 +C, 100 -C, 100 -B, 100 -A");
    assert_eq!(log(Binding { adv: Advanced { on: false, ..old.adv.clone() }, ..old }, &[(0, 100)], 200), "0 +Q, 100 -Q");
}

#[test]
fn a_delay_waits_with_the_keys_down_and_ends_with_the_press() {
    let b = does(&[press("A"), Step::Delay { ms: 200 }, press("B")]);
    assert_eq!(log(b.clone(), &[(0, 400)], 600), "0 +A, 200 +B, 400 -B, 400 -A");
    assert_eq!(log(b, &[(0, 100)], 600), "0 +A, 100 -A");
}

#[test]
fn a_pause_lets_go_and_goes_on_by_itself() {
    let b = does(&[press("A"), Step::Pause { ms: 200 }, press("B")]);
    // Held: the last one stays down. Tapped: the list still plays to its end.
    assert_eq!(log(b.clone(), &[(0, 600)], 800), "0 +A, 100 -A, 300 +B, 600 -B");
    assert_eq!(log(b.clone(), &[(0, 20)], 800), "0 +A, 100 -A, 300 +B, 400 -B");
    // Pressed again before it was over, it starts over.
    assert_eq!(log(b, &[(0, 20), (200, 220)], 900), "0 +A, 100 -A, 200 +A, 300 -A, 500 +B, 600 -B");
}

#[test]
fn a_press_time_is_for_the_steps_after_it() {
    let b = does(&[press("A"), Step::PressTime { ms: 300 }, press("B"), press("C"), Step::Pause { ms: 50 }, press("D")]);
    assert_eq!(log(b, &[(0, 1000)], 1200), "0 +A, 100 -A, 100 +B, 100 +C, 400 -C, 400 -B, 450 +D, 1000 -D");
    // And with nothing after them they are still let go of, however long the key is held.
    let b = does(&[Step::PressTime { ms: 50 }, press("A")]);
    assert_eq!(log(b, &[(0, 500)], 600), "0 +A, 50 -A");
    // The time of what is let go of by itself can be another.
    let mut b = does(&[press("A"), Step::Pause { ms: 100 }, press("B")]);
    b.adv.press_ms = 30;
    assert_eq!(log(b, &[(0, 10)], 600), "0 +A, 30 -A, 130 +B, 160 -B");
}

#[test]
fn a_hold_is_for_a_longer_press_and_one_can_follow_another() {
    let b = does(&[press("A"), Step::Hold { ms: 300 }, press("B"), Step::Hold { ms: 300 }, press("C")]);
    assert_eq!(log(b.clone(), &[(0, 100)], 900), "0 +A, 100 -A");
    assert_eq!(log(b.clone(), &[(0, 400)], 900), "0 +A, 300 -A, 300 +B, 400 -B");
    assert_eq!(log(b, &[(0, 800)], 900), "0 +A, 300 -A, 300 +B, 600 -B, 600 +C, 800 -C");
}

#[test]
fn a_release_is_for_letting_go_after_long_enough() {
    let b = does(&[press("A"), Step::Release { ms: 0 }, press("B"), Step::Release { ms: 300 }, press("C"), Step::Hold { ms: 500 }, press("D")]);
    assert_eq!(log(b.clone(), &[(0, 200)], 900), "0 +A, 200 -A, 200 +B, 300 -B");
    assert_eq!(log(b.clone(), &[(0, 400)], 900), "0 +A, 400 -A, 400 +C, 500 -C");
    // The hold after them is about the press again.
    assert_eq!(log(b, &[(0, 700)], 900), "0 +A, 500 -A, 500 +D, 700 -D, 700 +C, 800 -C");
    // Let go of too soon, nothing; and the part for letting go waits for a list that goes on.
    assert_eq!(log(does(&[Step::Release { ms: 300 }, press("C")]), &[(0, 200)], 900), "");
    assert_eq!(log(does(&[press("A"), Step::Pause { ms: 100 }, press("B"), Step::Release { ms: 0 }, press("C")]), &[(0, 50)], 900), "0 +A, 100 -A, 200 +B, 300 -B, 300 +C, 400 -C");
}

#[test]
fn a_cycle_takes_turns_and_can_start_over() {
    let mut b = does(&[press("A"), Step::Cycle, press("B"), Step::Cycle, press("C")]);
    let downs = [(0, 50), (100, 150), (200, 250), (300, 350), (1000, 1050)];
    assert_eq!(log(b.clone(), &downs, 1200), "0 +A, 50 -A, 100 +B, 150 -B, 200 +C, 250 -C, 300 +A, 350 -A, 1000 +B, 1050 -B");
    (b.adv.reset, b.adv.reset_ms) = (true, 500);
    assert_eq!(log(b, &downs, 1200), "0 +A, 50 -A, 100 +B, 150 -B, 200 +C, 250 -C, 300 +A, 350 -A, 1000 +A, 1050 -A");
    // A turn with nothing in it isn't one.
    assert_eq!(log(does(&[Step::Cycle, press("A"), Step::Cycle]), &[(0, 50), (100, 150)], 300), "0 +A, 50 -A, 100 +A, 150 -A");
}

#[test]
fn everything_else_a_step_can_do() {
    let one = |a: Action| does(&[Step::Do { actions: vec![a] }]);
    assert_eq!(log(one(Action::Text { text: "gg".into() }), &[(0, 100)], 200), "0 types gg");
    assert_eq!(log(one(Action::Run { command: "\"a.exe\" -b".into() }), &[(0, 100)], 200), "0 runs \"a.exe\" -b");
    assert_eq!(log(one(Action::MacroRef { name: "jump".into() }), &[(0, 100)], 200), "0 macro jump");
    assert_eq!(log(one(Action::Wheel { dir: WheelDir::Up }), &[(0, 250)], 400), "0 wheel Up 1, 90 wheel Up 1, 190 wheel Up 1");
    assert_eq!(log(does(&[press("A"), Step::Profile { name: "Shooter".into() }]), &[(0, 100)], 200), "0 +A, 0 profile Shooter, 100 -A");
}

#[test]
fn the_mouse_moves_for_as_long_as_it_is_held_and_at_the_speed_said() {
    let right = Step::Move { dir: MoveDir::Right, speed: 1000 };
    let close = |r: Rec, x: i32, y: i32| assert!((r.moved[0] - x).abs() <= 2 && (r.moved[1] - y).abs() <= 2, "{:?}, not {x},{y}", r.moved);
    close(sent(&profile(does(std::slice::from_ref(&right))), &[(0, 500)], 900), 500, 0);
    close(sent(&profile(does(&[right.clone(), Step::Move { dir: MoveDir::Up, speed: 200 }])), &[(0, 500)], 900), 500, -100);
    close(sent(&profile(does(&[Step::MouseSpeed { percent: 50 }, right.clone()])), &[(0, 500)], 900), 250, 0);
    // It is over when the step is.
    close(sent(&profile(does(&[Step::PressTime { ms: 200 }, right])), &[(0, 500)], 900), 200, 0);
}

#[test]
fn the_speed_step_slows_a_stick_too() {
    let mut p = Profile::default();
    p.sets[0].buttons.insert(Btn::LB, does(&[Step::MouseSpeed { percent: 25 }]));
    p.sets[0].sticks[1] = StickCfg { mode: StickMode::Mouse, sensitivity: 1000.0, accel: 0.0, ..Default::default() };
    let go = |slow: bool| {
        let (mut mux, mut rt) = (Mux::new(Rec::default()), PadRuntime::default());
        let mut s = PadSnapshot::default();
        s.sticks[1] = [1.0, 0.0];
        s.buttons[Btn::LB.index()] = slow;
        for ms in 0..1000 {
            rt.tick(&s, &p, ms as f64 / 1000.0, 0.001, &mut mux);
            mux.tick_mouse(0.001);
        }
        mux.sink.moved[0]
    };
    assert!((go(false) - 1000).abs() < 5 && (go(true) - 250).abs() < 5, "{} {}", go(false), go(true));
}

#[test]
fn toggle_turbo_and_a_key_without_steps() {
    let toggled = Binding { toggle: true, ..does(&[press("A"), Step::Release { ms: 0 }, press("B")]) };
    assert_eq!(log(toggled, &[(0, 50), (300, 350)], 600), "0 +A, 300 -A, 300 +B, 400 -B");
    let quick = Binding { turbo: true, turbo_gap_ms: 100, ..does(&[press("A"), Step::Cycle, press("B")]) };
    assert_eq!(log(quick.clone(), &[(0, 220)], 400), "0 +A, 50 -A, 100 +B, 150 -B, 200 +A, 220 -A");
    let two = Binding { turbo_limit: true, turbo_count: 2, ..quick };
    assert_eq!(log(two, &[(0, 900)], 1000), "0 +A, 50 -A, 100 +B, 150 -B");
    // Turbo with no steps repeats the key itself.
    assert_eq!(log(Binding { turbo: true, ..does(&[]) }, &[(0, 120)], 300), "0 +X, 50 -X, 100 +X, 120 -X");
    // With neither, the key is left alone.
    let p = profile(does(&[]));
    assert!(KbmRuntime::default().bound(&p).is_empty() && sent(&p, &[(0, 100)], 200).log.is_empty());
}

/// Pulls the right trigger as told, looking every millisecond.
fn pulled(b: Binding, at: impl Fn(u32) -> f32, until: u32) -> String {
    let mut p = Profile::default();
    p.sets[0].triggers[1] = TriggerCfg { threshold: 0.2, binding: b, ..Default::default() };
    let (mut mux, mut rt) = (Mux::new(Rec::default()), PadRuntime::default());
    for ms in 0..=until {
        mux.sink.now = ms;
        let mut s = PadSnapshot::default();
        s.triggers[1] = at(ms);
        rt.tick(&s, &p, ms as f64 / 1000.0, 0.001, &mut mux);
    }
    mux.sink.log.join(", ")
}

#[test]
fn a_distance_is_for_how_far_a_trigger_is_pushed() {
    let b = does(&[press("A"), Step::Distance { percent: 50 }, press("B"), Step::Distance { percent: 50 }, press("C")]);
    // Out past each of them and back again: 0.2 is where it counts as pressed.
    let there_and_back = |ms: u32| [0.3, 0.7, 1.0, 0.7, 0.3, 0.0][(ms / 100).min(5) as usize];
    assert_eq!(pulled(b.clone(), there_and_back, 700), "0 +A, 100 -A, 100 +B, 200 -B, 200 +C, 300 -C, 300 +B, 400 -B, 400 +A, 500 -A");
    // Resting on the edge it doesn't go in and out.
    let shaking = |ms: u32| if ms < 100 { 0.61 } else if ms < 300 { 0.6 + (ms % 2) as f32 * 0.01 - 0.005 } else { 0.0 };
    assert_eq!(pulled(b.clone(), shaking, 400), "0 +B, 300 -B");
    // A key is pushed all the way at once.
    assert_eq!(log(b, &[(0, 100)], 200), "0 +C, 100 -C");
}

#[test]
fn turbo_can_go_with_how_far_a_trigger_is_pushed() {
    let b = |pace| {
        let mut b = Binding { turbo: true, turbo_gap_ms: 100, ..does(&[press("A")]) };
        b.adv.pace = pace;
        b
    };
    // A quarter of the way past where it counts as pressed.
    assert_eq!(pulled(b(Pace::Steady), |_| 0.4, 120), "0 +A, 50 -A, 100 +A");
    assert_eq!(pulled(b(Pace::Longer), |_| 0.4, 120), "0 +A, 20 -A, 100 +A");
    assert_eq!(pulled(b(Pace::Faster), |_| 0.4, 270), "0 +A, 50 -A, 250 +A");
    // All the way it stays down, or goes as often as was said.
    assert_eq!(pulled(b(Pace::Longer), |_| 1.0, 900), "0 +A");
    assert_eq!(pulled(b(Pace::Faster), |_| 1.0, 120), "0 +A, 50 -A, 100 +A");
}

#[test]
fn sets_are_changed_for_good_there_and_back_or_while_held() {
    let to = |mode| {
        let mut p = profile(does(&[Step::Do { actions: vec![Action::Set { index: 1, mode }] }]));
        p.sets[1].keys.insert(b'Y' as u16, does(&[press("B")]));
        p
    };
    let at = |mode, downs: &[(u32, u32)], until: u32| {
        let (p, mut mux, mut rt) = (to(mode), Mux::new(Rec::default()), KbmRuntime::default());
        let mut sets = Vec::new();
        for ms in 0..=until {
            rt.tick(|vk| vk == X && downs.iter().any(|d| (d.0..d.1).contains(&ms)), &p, ms as f64 / 1000.0, &mut mux);
            assert!(!rt.is_down(X) || rt.bound(&p).contains(&X), "the game gets it at {ms}");
            if sets.last().is_none_or(|s: &(u32, usize)| s.1 != rt.sets.current()) {
                sets.push((ms / 10 * 10, rt.sets.current()));
            }
        }
        (sets, rt.bound(&p).contains(&X))
    };
    assert_eq!(at(SetMode::Hold, &[(100, 200)], 300), (vec![(0, 0), (100, 1), (200, 0)], true));
    assert_eq!(at(SetMode::Switch, &[(100, 200), (300, 400)], 500), (vec![(0, 0), (100, 1)], false));
    // The same for a rebind without steps, and what is on the key there isn't pressed meanwhile.
    let mut p = profile(Binding { actions: vec![Action::Set { index: 1, mode: SetMode::Hold }, Action::Key { vk: b'A' as u16 }], ..Default::default() });
    assert_eq!(sent(&p, &[(100, 200)], 300).log.join(", "), "100 +A, 200 -A");
    p.sets[1].keys.insert(X, does(&[press("Q")]));
    assert_eq!(sent(&p, &[(100, 200)], 300).log.join(", "), "100 +A, 200 -A");
    // Nothing is on the key in the other set: pressing it again comes back, and games don't get it.
    assert_eq!(at(SetMode::Toggle, &[(100, 200)], 250), (vec![(0, 0), (100, 1)], true));
    assert_eq!(at(SetMode::Toggle, &[(100, 200), (300, 400), (500, 600)], 700), (vec![(0, 0), (100, 1), (300, 0), (500, 1)], true));
}

#[test]
fn letting_go_of_everything_leaves_nothing_down() {
    let p = profile(does(&[press("A"), Step::Pause { ms: 100 }, press("B"), Step::Delay { ms: 100 }, press("C")]));
    for stop in [10, 150, 250, 450] {
        let (mut mux, mut rt) = (Mux::new(Rec::default()), KbmRuntime::default());
        for ms in 0..stop {
            rt.tick(|vk| vk == X, &p, ms as f64 / 1000.0, &mut mux);
        }
        rt.release_all(&mut mux);
        assert_eq!(mux.held_keys(), 0, "after {stop} ms");
        // A key kept for another profile does nothing there until it was let go of.
        let mut other = rt.kept();
        other.tick(|_| false, &p, 1.0, &mut mux);
    }
    let (mut mux, mut rt) = (Mux::new(Rec::default()), KbmRuntime::default());
    rt.tick(|vk| vk == X, &p, 0.0, &mut mux);
    let mut other = rt.kept();
    rt.release_all(&mut mux);
    let before = mux.sink.log.len();
    for ms in 0..50 {
        other.tick(|vk| vk == X, &p, ms as f64 / 1000.0, &mut mux);
    }
    assert_eq!(mux.sink.log.len(), before);
    other.tick(|_| false, &p, 0.05, &mut mux);
    other.tick(|vk| vk == X, &p, 0.06, &mut mux);
    assert_eq!(mux.sink.log.len(), before + 1);
}

#[test]
fn an_old_profile_and_an_old_padloom_get_on_with_it() {
    // Written before there were steps.
    let b: Binding = serde_json::from_str(r#"{"actions":[{"type":"Key","vk":65}]}"#).unwrap();
    assert_eq!((b.adv.on, b.is_empty(), b.adv.press_ms), (false, false, 100));
    // All of them written down and read again.
    let mut all = does(&[
        press("AB"),
        Step::Move { dir: MoveDir::Left, speed: 300 },
        Step::MouseSpeed { percent: 40 },
        Step::Profile { name: "Other".into() },
        Step::Delay { ms: 1 },
        Step::Pause { ms: 2 },
        Step::PressTime { ms: 3 },
        Step::Hold { ms: 4 },
        Step::Release { ms: 5 },
        Step::Distance { percent: 6 },
        Step::Cycle,
    ]);
    (all.adv.pace, all.adv.reset, all.adv.name) = (Pace::Faster, true, "Peek".into());
    assert_eq!(serde_json::from_str::<Binding>(&serde_json::to_string(&all).unwrap()).unwrap(), all);
    // Going over from the ordinary actions keeps what the rebind did.
    let old = Binding { hold_actions: vec![Action::Key { vk: 66 }], hold_ms: 400, ..b };
    assert_eq!(Advanced::from_basic(&old), vec![press("A"), Step::Hold { ms: 400 }, press("B")]);
    // Programs in the steps are counted when a profile comes from somebody else.
    let mut p = profile(does(&[Step::Do { actions: vec![Action::Run { command: "a".into() }] }]));
    p.sets[0].chords.push(Chord { binding: Binding { actions: vec![Action::Run { command: "b".into() }], ..Default::default() }, ..Default::default() });
    assert_eq!(crate::bundle::programs_run(&p), 2);
}
