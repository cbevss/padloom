use super::*;
use crate::fights::Shown;
use crate::fights::tests::round;

/// The report on a screen, with a pointer and a clock of its own.
struct Try {
    state: State,
    shown: Shown,
    cfg: Arc<Cfg>,
    w: Where,
    now: Instant,
}

impl Try {
    fn new(change: impl FnOnce(&mut Cfg)) -> Try {
        crate::lang::set(crate::lang::Lang::English);
        let mut cfg = Cfg::default();
        change(&mut cfg);
        let mut shown = Shown::default();
        for n in 0..3 {
            shown.take(round("a", n, true), true, true);
        }
        let screen = Screen { area: [0, 0, 1920, 1080], main: true, ..Default::default() };
        let mut t = Try { state: State::new(), shown, w: Where { unit: spot::unit(&cfg, &screen), screen }, cfg: Arc::new(cfg), now: Instant::now() };
        t.look([5, 5], None, false);
        t
    }

    fn look(&mut self, at: [i32; 2], pressed: Option<()>, held: bool) {
        self.now += Duration::from_millis(16);
        let on = self.state.main.as_ref().is_some_and(|m| m.sheet.under((at[0] - self.state.main_at[0], at[1] - self.state.main_at[1])).is_some()) || self.state.near.as_ref().is_some_and(|m| m.sheet.under((at[0] - self.state.near_at[0], at[1] - self.state.near_at[1])).is_some());
        let mouse = Mouse { at: on.then_some((at[0], at[1])), pressed: pressed.filter(|_| on).map(|_| (at[0], at[1])), held, wheel: 0 };
        self.state.gather(&mut self.shown, &self.cfg, self.now);
        self.state.point(&mut self.shown, &self.cfg, &self.w, &mouse, at, true, self.now);
        self.state.gather(&mut self.shown, &self.cfg, self.now);
        self.state.draw(&mut self.shown, &self.cfg, &self.w, true, 0.016, self.now, false);
    }

    fn wait(&mut self, at: [i32; 2], ms: u64) {
        for _ in 0..ms / 16 {
            self.look(at, None, false);
        }
    }

    fn click(&mut self, at: [i32; 2]) {
        self.look(at, Some(()), true);
        self.look(at, None, false);
    }

    fn main(&self, find: impl Fn(Hot) -> bool) -> [i32; 2] {
        middle(self.state.main_at, self.state.main.as_ref().unwrap().sheet.hots.iter().find(|h| find(h.1)).unwrap().0)
    }

    fn near(&self, find: impl Fn(Hot) -> bool) -> [i32; 2] {
        middle(self.state.near_at, self.state.near.as_ref().unwrap().sheet.hots.iter().find(|h| find(h.1)).unwrap().0)
    }

    fn open(&self) -> Option<Open> {
        self.state.hover.open().map(|o| o.what)
    }
}

fn middle(at: [i32; 2], a: Area) -> [i32; 2] {
    [at[0] + (a[0] + a[2]) / 2, at[1] + (a[1] + a[3]) / 2]
}

#[test]
fn it_stands_in_the_middle_of_the_right_edge_and_what_opens_goes_beside_it() {
    let mut t = Try::new(|_| {});
    let p = place(t.state.main_at, t.state.main.as_ref().unwrap().sheet.panel);
    assert_eq!(1920 - p[2], 16);
    assert!(((p[1] + p[3]) / 2 - 540).abs() <= 1, "{p:?}");
    let at = t.main(|h| matches!(h, Hot::Fight(_)));
    t.wait(at, 60);
    assert_eq!(t.open(), None, "not at once: the pointer may only be passing");
    t.wait(at, 120);
    assert!(matches!(t.open(), Some(Open::Fight(_))));
    let q = place(t.state.near_at, t.state.near.as_ref().unwrap().sheet.panel);
    // To the left of the report, which hasn't moved, and on the screen.
    assert!(q[2] < p[0] && q[0] >= 0 && q[1] >= 0 && q[3] <= 1080, "{q:?}");
    assert_eq!(place(t.state.main_at, t.state.main.as_ref().unwrap().sheet.panel), p);
}

#[test]
fn the_pointer_can_cross_over_and_a_click_pins() {
    let mut t = Try::new(|_| {});
    let at = t.main(|h| matches!(h, Hot::Fight(_)));
    t.wait(at, 200);
    let what = t.open().unwrap();
    // Across the gap into what opened, in steps, over other lines too.
    let to = t.near(|h| matches!(h, Hot::Row(_)));
    for k in 1..=12 {
        let p = [at[0] + (to[0] - at[0]) * k / 12, at[1] + (to[1] - at[1]) * k / 12];
        t.look(p, None, false);
    }
    t.wait(to, 400);
    assert_eq!(t.open(), Some(what));
    assert!(matches!(t.state.over_near, Some(Hot::Row(_))) && t.state.tip.is_some());
    // Away from both it goes, after a moment.
    t.wait([300, 900], 100);
    assert!(t.open().is_some());
    t.wait([300, 900], 300);
    assert_eq!(t.open(), None);
    // Pinned it stays, until a click outside.
    t.click(at);
    assert!(t.state.hover.pinned());
    t.wait([300, 900], 600);
    assert_eq!(t.open(), Some(what));
    t.look([300, 900], None, true);
    t.look([300, 900], None, false);
    assert_eq!(t.open(), None);
}

#[test]
fn another_round_takes_what_is_open_away_and_a_correction_doesnt() {
    let mut t = Try::new(|_| {});
    let at = t.main(|h| matches!(h, Hot::Fight(_)));
    t.click(at);
    let what = t.open();
    assert!(what.is_some());
    let mut better = round("a", 2, true);
    better.map = "Coastline".into();
    t.shown.take(better, true, true);
    t.look([300, 900], None, false);
    assert_eq!(t.open(), what);
    let back = t.main(|h| h == Hot::Earlier);
    t.click(back);
    assert_eq!((t.shown.picked, t.open()), (1, None));
}

#[test]
fn from_a_player_to_a_fight_and_back() {
    let mut t = Try::new(|_| {});
    let tab = t.main(|h| h == Hot::Tab(1));
    t.click(tab);
    let who = t.main(|h| h == Hot::Player(3));
    t.click(who);
    assert_eq!(t.open(), Some(Open::Player(3)));
    let fight = t.near(|h| matches!(h, Hot::Fight(_)));
    t.click(fight);
    assert!(matches!(t.open(), Some(Open::Fight(_))) && t.state.hover.pinned());
    let back = t.near(|h| h == Hot::Back);
    t.click(back);
    assert_eq!(t.open(), Some(Open::Player(3)));
    let shut = t.near(|h| h == Hot::Shut);
    t.click(shut);
    assert_eq!(t.open(), None);
}

#[test]
fn it_is_dragged_by_its_top_and_a_shaky_click_moves_nothing() {
    let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = Try::new(|c| {
        c.place.snap = 0.0;
        c.general.remember_spots = false;
    });
    let was = t.state.main_at;
    let top = t.main(|h| h == Hot::Move);
    t.look(top, Some(()), true);
    t.look([top[0] - 2, top[1] + 1], None, true);
    assert_eq!(t.state.main_at, was);
    t.look([top[0] - 300, top[1] + 90], None, true);
    assert_eq!(t.state.main_at, [was[0] - 300, was[1] + 90]);
    // Never off the screen.
    t.look([top[0] + 900, top[1]], None, true);
    let p = place(t.state.main_at, t.state.main.as_ref().unwrap().sheet.panel);
    assert_eq!(p[2], 1920);
    t.state.drag = None;
}

#[test]
fn beside_it_is_the_side_with_room() {
    let area = [0, 0, 1920, 1080];
    let size = [450, 500];
    // On the right edge it opens to the left; on the left edge to the right.
    assert_eq!(beside(Side::Auto, area, [1500, 200, 1900, 700], size, 300, 6, 10), [1044, 300]);
    assert_eq!(beside(Side::Auto, area, [20, 200, 420, 700], size, 300, 6, 10), [426, 300]);
    // The side asked for, as long as there is room.
    assert_eq!(beside(Side::Right, area, [700, 200, 1100, 700], size, 300, 6, 10)[0], 1106);
    assert_eq!(beside(Side::Right, area, [1500, 200, 1900, 700], size, 300, 6, 10)[0], 1044);
    // Never under the edge of the screen, nor over it.
    assert_eq!(beside(Side::Auto, area, [1500, 200, 1900, 700], size, 900, 6, 10)[1], 570);
    assert_eq!(beside(Side::Auto, area, [1500, 200, 1900, 700], [450, 1075], 900, 6, 10)[1], 5);
    // On a screen left of the main one.
    assert_eq!(beside(Side::Auto, [-1920, 0, 0, 1080], [-420, 200, -20, 700], size, 300, 6, 10), [-876, 300]);
}
