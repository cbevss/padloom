//! The window the damage report is in. One window has all of it, the report and what opens beside
//! it, so that nothing of the two can come apart; each is drawn again only when it changed.

use super::closer::{self, Near, Over};
use super::page::{self, Drawn, Hot, Open, View};
use super::{Report, Shown, found, with};
use crate::siege::cfg::{Cfg, Side, Which};
use crate::siege::hover::{Hover, Look};
use crate::siege::kit::{Area, Pal, Piece, Scroll, Sheet, Tip, merge, tip_spot};
use crate::siege::show::{self, Ask, Phase};
use crate::siege::spot::{self, Screen};
use crate::siege::windows::{Mouse, Panel, pointer};
use crate::siege::{here, keys};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The window, once and for as long as Padloom runs; with nothing to show it only waits.
pub fn start() {
    crate::siege::hand::start();
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-report".into()).spawn(run);
    });
}

/// Fast at first, then settling.
fn settle(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// The panel being dragged by its top.
struct Drag {
    from: [i32; 2],
    corner: [i32; 2],
    going: bool,
}

/// Everything about the window between two looks. Apart from Windows, so that a test can move
/// the pointer and the clock.
struct State {
    rounds: Vec<Report>,
    /// What `rounds` was taken for: the state of the list, and the settings.
    of: Option<(u64, Arc<Cfg>)>,
    pal: Option<(Arc<Cfg>, Pal)>,
    hover: Hover<Open>,
    /// Opened by itself: it stays until the pointer looks at something else.
    by_itself: bool,
    back: Option<usize>,
    near_scroll: f32,
    main: Option<Drawn>,
    near: Option<Near>,
    tip: Option<(Sheet<()>, [i32; 2])>,
    main_of: Option<String>,
    near_of: Option<String>,
    /// Where the corner of each is, on the desk.
    main_at: [i32; 2],
    near_at: [i32; 2],
    /// The line what is open belongs to, from the top of the report.
    row: i32,
    seen: f32,
    near_seen: f32,
    ring: f32,
    over: Option<Hot>,
    over_near: Option<Hot>,
    /// What a tooltip is for, and since when the pointer is on it or off it.
    tip_of: Option<(bool, Hot, Instant)>,
    tip_gone: Option<Instant>,
    drag: Option<Drag>,
    calm: u64,
    was_down: bool,
    picked: Option<(String, u32)>,
    /// On a page, where there is nothing to hide it from.
    within: bool,
}

/// The damage report on a page of the application overlay: the same report with a round and a
/// page of its own, at the top left of the room it is given, and what opens on its right.
pub struct Inside {
    state: State,
    shown: Shown,
    told: Option<u64>,
    /// The settings it was given, and as they are for it.
    cfg: Option<(Arc<Cfg>, Arc<Cfg>)>,
}

impl Inside {
    pub fn new() -> Self {
        Inside { state: State::new(), shown: Shown::default(), told: None, cfg: None }
    }

    /// Takes the rounds there are, and says how many.
    pub fn gather(&mut self) -> usize {
        let was = self.told;
        with(|s| {
            if self.told != Some(s.turn) {
                self.told = Some(s.turn);
                if s.rounds != self.shown.rounds {
                    let looked = self.shown.rounds.get(self.shown.picked).filter(|_| self.shown.looking_back).map(|r| (r.id.clone(), r.number));
                    self.shown.rounds = s.rounds.clone();
                    self.shown.picked = self.shown.rounds.iter().position(|r| looked.as_ref().is_some_and(|l| (&l.0, l.1) == (&r.id, r.number))).unwrap_or(self.shown.rounds.len().saturating_sub(1));
                    self.shown.looking_back = self.shown.picked + 1 < self.shown.rounds.len();
                    self.shown.turn += 1;
                }
            }
        });
        if was.is_none() {
            self.shown.come_up(&crate::siege::now().report);
        }
        self.shown.rounds.len()
    }

    /// Turns to a round of a match.
    pub fn round(&mut self, number: u32) {
        if let Some(n) = self.shown.rounds.iter().position(|r| r.number == number) {
            self.shown.pick(n);
        }
    }

    /// Turns to what a player did in the last round they were in, or to what went on between
    /// them and you.
    pub fn player(&mut self, id: &str, with_you: bool) {
        if let Some((n, tab, open)) = found(&self.shown.rounds, id, with_you) {
            self.shown.pick(n);
            self.shown.turn_to(tab);
            self.shown.open = Some(open);
        }
    }

    /// One look: `room` is how much there is, in dots, and `mouse` and `at` are from its corner.
    /// Says whether it has to be drawn anew, and whether anything on it moves.
    pub fn look(&mut self, cfg: &Arc<Cfg>, room: [i32; 2], unit: f32, mouse: &Mouse, at: [i32; 2], step: f32, now: Instant, moves: bool) -> (bool, bool) {
        if !self.cfg.as_ref().is_some_and(|c| Arc::ptr_eq(&c.0, cfg)) {
            let mut own = (**cfg).clone();
            own.place = crate::siege::cfg::Place::default();
            (own.place.spots.report.at, own.place.spots.report.margin) = (crate::siege::cfg::Nine::TopLeft, 0.0);
            (own.detail.side, own.touch.drag, own.touch.wheel) = (Side::Right, false, false);
            self.cfg = Some((cfg.clone(), Arc::new(own)));
        }
        let Some((_, own)) = self.cfg.clone() else { return (false, false) };
        let w = Where { screen: Screen { area: [0, 0, room[0], room[1]], ..Default::default() }, unit };
        self.state.gather(&mut self.shown, &own, now);
        self.state.within = true;
        self.state.point(&mut self.shown, &own, &w, mouse, at, true, now);
        self.state.gather(&mut self.shown, &own, now);
        let done = self.state.draw(&mut self.shown, &own, &w, true, step, now, moves);
        (done.new, done.moving)
    }

    pub fn picture(&self) -> Option<crate::siege::kit::Merged> {
        self.state.picture()
    }

    /// How far down the report and what is open beside it go, in dots.
    pub fn high(&self) -> i32 {
        let main = self.state.main.as_ref().map_or(0, |m| self.state.main_at[1] + m.sheet.panel[3]);
        self.state.near.as_ref().map_or(main, |n| main.max(self.state.near_at[1] + n.sheet.panel[3]))
    }

    /// Whether the pointer is on something that does something.
    pub fn clicks(&self) -> bool {
        !matches!(self.state.over_near.or(self.state.over), None | Some(Hot::Panel | Hot::Move | Hot::Fact(_) | Hot::Zone(..) | Hot::Dot(_) | Hot::Row(_) | Hot::Gun(_)))
    }
}

/// What the state asks of whoever has the window.
#[derive(Default)]
struct Step {
    /// Something is drawn anew.
    new: bool,
    moving: bool,
}

/// Where everything stands: the screen, and how many dots a measure takes.
#[derive(Clone)]
struct Where {
    screen: Screen,
    unit: f32,
}

impl State {
    fn new() -> Self {
        Self {
            rounds: Vec::new(),
            of: None,
            pal: None,
            hover: Hover::default(),
            by_itself: false,
            back: None,
            near_scroll: 0.0,
            main: None,
            near: None,
            tip: None,
            main_of: None,
            near_of: None,
            main_at: [0; 2],
            near_at: [0; 2],
            row: 0,
            seen: 0.0,
            near_seen: 0.0,
            ring: 0.0,
            over: None,
            over_near: None,
            tip_of: None,
            tip_gone: None,
            drag: None,
            calm: show::calm(),
            was_down: false,
            picked: None,
            within: false,
        }
    }

    /// Nothing is up: it begins afresh the next time.
    fn rest(&mut self) {
        let calm = self.calm;
        *self = Self { calm, rounds: std::mem::take(&mut self.rounds), of: self.of.take(), pal: self.pal.take(), ..Self::new() };
    }

    fn close(&mut self) {
        self.hover.close();
        (self.by_itself, self.back, self.near_scroll) = (false, None, 0.0);
    }

    fn open(&mut self, what: Open, pinned: bool, now: Instant) {
        self.hover.show(what, pinned, now);
        self.near_scroll = 0.0;
    }

    /// Takes the rounds as they are to be shown, if they or the settings changed.
    fn gather(&mut self, s: &mut Shown, cfg: &Arc<Cfg>, now: Instant) {
        if !self.of.as_ref().is_some_and(|(t, c)| *t == s.turn && Arc::ptr_eq(c, cfg)) {
            self.rounds = s.rounds.iter().map(|r| r.seen(&cfg.report)).collect();
            self.of = Some((s.turn, cfg.clone()));
        }
        if !self.pal.as_ref().is_some_and(|p| Arc::ptr_eq(&p.0, cfg)) {
            self.pal = Some((cfg.clone(), Pal::of(cfg, Which::Report)));
        }
        let picked = self.rounds.get(s.picked).map(|r| (r.id.clone(), r.number));
        if picked != self.picked {
            // Another round: what was open belongs to the one before.
            self.close();
            self.picked = picked;
            if let Some(r) = self.rounds.get(s.picked)
                && s.tab == 0
                && let Some(o) = open_first(cfg, r)
            {
                self.open(o, false, now);
                self.by_itself = true;
            }
        }
        // What the scoreboard asked for stays until it is closed.
        if let Some(o) = s.open.take() {
            self.back = None;
            self.open(o, cfg.touch.pin, now);
            self.by_itself = true;
        }
    }
}

/// Which fight opens by itself when a round comes up.
fn open_first(cfg: &Cfg, r: &Report) -> Option<Open> {
    page::first_open(cfg, r)
}

/// So much of the way for this step, or all of it when nothing is to move.
fn toward(v: f32, to: f32, step: f32, ms: f32, moves: bool) -> f32 {
    if !moves {
        return to;
    }
    let by = step * 1000.0 / ms.max(1.0);
    if v < to { (v + by).min(to) } else { (v - by).max(to) }
}

fn place(at: [i32; 2], a: Area) -> [i32; 4] {
    [at[0] + a[0], at[1] + a[1], at[0] + a[2], at[1] + a[3]]
}

impl State {
    /// One look at the pointer: what it is on, and what it pressed. `reach` says whether it can
    /// be on anything at all.
    fn point(&mut self, s: &mut Shown, cfg: &Cfg, w: &Where, mouse: &Mouse, at: [i32; 2], reach: bool, now: Instant) {
        let on = |sheet_at: [i32; 2]| (at[0] - sheet_at[0], at[1] - sheet_at[1]);
        let here = reach && mouse.at.is_some() || mouse.held;
        self.over_near = self.near.as_ref().filter(|_| here && self.near_seen > 0.3).and_then(|n| n.sheet.under(on(self.near_at)));
        self.over = if self.over_near.is_some() { None } else { self.main.as_ref().filter(|_| here).and_then(|m| m.sheet.under(on(self.main_at))) };
        let t = &cfg.touch;
        let calm = show::calm();
        if std::mem::replace(&mut self.calm, calm) != calm {
            self.close();
        }
        // ---- the wheel ----
        if mouse.wheel != 0 && t.wheel && reach {
            if let (Some(_), Some(n)) = (self.over_near, &self.near) {
                let mut k = Scroll { at: self.near_scroll };
                k.wheel(mouse.wheel, t.wheel_speed, n.all, n.seen);
                self.near_scroll = k.at;
            } else if let (Some(_), Some(m)) = (self.over, &self.main) {
                let mut k = Scroll { at: s.scroll[s.tab] };
                k.wheel(mouse.wheel, t.wheel_speed, m.all, m.seen);
                s.scroll[s.tab] = k.at;
            }
            show::touched();
        }
        // ---- pressing ----
        if mouse.pressed.is_some() && reach {
            show::touched();
            match (self.over_near, self.over) {
                (Some(Hot::Shut), _) => self.close(),
                (Some(Hot::Pin), _) => self.hover.unpin(),
                (Some(Hot::Back), _) => {
                    if let Some(who) = self.back.take() {
                        self.open(Open::Player(who), self.hover.pinned(), now);
                    }
                }
                (Some(Hot::Fight(k)), _) => {
                    if let Some(Open::Player(who)) = self.hover.open().map(|o| o.what) {
                        self.back = Some(who);
                    }
                    self.open(Open::Fight(k), self.hover.pinned(), now);
                }
                (Some(_), _) => {}
                (None, Some(hot)) => {
                    let was_list = s.list;
                    if hot == Hot::Hide {
                        if !self.within {
                            show::close_report();
                        }
                    } else if let Some(o) = hot.opens().filter(|_| !was_list) {
                        self.back = None;
                        if self.hover.click(t, o, now) {
                            (self.near_scroll, self.by_itself) = (0.0, false);
                        }
                    } else if matches!(hot, Hot::Panel | Hot::Move) && !was_list {
                        // Beside the lines: what was pinned is let go of.
                        if self.hover.pinned() && t.outside {
                            self.close();
                        }
                    }
                    s.press(Some(hot));
                    let may = t.drag && !(t.lock_play && show::phase() == Phase::Action);
                    if hot == Hot::Move && may && !was_list {
                        self.drag = Some(Drag { from: at, corner: self.main_at, going: false });
                    }
                }
                (None, None) => {}
            }
        }
        // A click somewhere else on the screen goes to the game; it still lets go of things.
        let down = mouse.held;
        if down && !self.was_down && self.over.is_none() && self.over_near.is_none() {
            if self.hover.pinned() && t.outside {
                self.close();
            }
            if s.list {
                s.press(None);
            }
        }
        self.was_down = down;
        self.dragging(cfg, w, at, mouse.held);
        // ---- pointing ----
        let over = self.over.and_then(Hot::opens).filter(|_| !s.list && self.drag.is_none());
        let inside = self.over_near.is_some();
        if self.by_itself && over.is_none() && !inside {
            // It came with the report, not with the pointer, and so it doesn't go with it.
        } else {
            if over.is_some() && self.hover.open().map(|o| o.what) != over {
                self.by_itself = false;
            }
            let beside = self.near.as_ref().filter(|_| self.hover.open().is_some()).map(|n| place(self.near_at, n.sheet.panel).map(|v| v as f32));
            let look = Look { at: reach.then_some(at.map(|v| v as f32)), over, inside, beside };
            if self.hover.step(t, look, now) {
                (self.back, self.near_scroll, self.by_itself) = (None, 0.0, false);
            }
        }
    }

    fn dragging(&mut self, cfg: &Cfg, w: &Where, at: [i32; 2], held: bool) {
        let (Some(d), Some(m)) = (&mut self.drag, &self.main) else { return };
        let gone = [at[0] - d.from[0], at[1] - d.from[1]];
        d.going |= (gone[0] as f32).hypot(gone[1] as f32) > cfg.touch.slack * w.unit;
        let p = m.sheet.panel;
        let size = [(p[2] - p[0]) as f32, (p[3] - p[1]) as f32];
        if d.going {
            let to = [d.corner[0] + p[0] + gone[0], d.corner[1] + p[1] + gone[1]];
            let margin = spot::of(&spot::spots(&cfg.place, &w.screen), Which::Report).margin;
            let (to, _) = spot::snap(&cfg.place, w.screen.area, size, to, w.unit, margin, &[]);
            let last = [w.screen.area[2] - size[0] as i32, w.screen.area[3] - size[1] as i32];
            let to = [0, 1].map(|k| to[k].min(last[k]).max(w.screen.area[k]));
            self.main_at = [to[0] - p[0], to[1] - p[1]];
        }
        if !held {
            let going = d.going;
            self.drag = None;
            if going {
                let (to, screen, remember) = ([self.main_at[0] + p[0], self.main_at[1] + p[1]], w.screen.clone(), cfg.general.remember_spots);
                crate::siege::change(remember, move |c| {
                    let mut spots = spot::spots(&c.place, &screen);
                    let one = spot::of_mut(&mut spots, Which::Report);
                    *one = spot::dropped(one, screen.area, size, to);
                    spot::set_spots(&mut c.place, &screen, spots);
                });
            }
        }
    }

    fn ask(&mut self, s: &mut Shown, cfg: &Cfg, ask: Ask, now: Instant) {
        match ask {
            Ask::ReportNext => s.turn_to((s.tab + 1) % 3),
            Ask::ReportPage(n) => s.turn_to(n),
            Ask::Earlier if s.picked > 0 => s.pick(s.picked - 1),
            Ask::Later => s.pick(s.picked + 1),
            Ask::Latest => s.pick(s.rounds.len().saturating_sub(1)),
            Ask::Pin => {
                // What is open, or else the last fight there was.
                let last = || self.rounds.get(s.picked).and_then(|r| r.fights().last().map(|f| Open::Fight(f.key())));
                if let Some(o) = self.hover.open().map(|o| o.what).or_else(last).filter(|_| cfg.detail.expand) {
                    self.open(o, true, now);
                }
            }
            Ask::Unpin => self.close(),
            _ => {}
        }
    }

    /// Draws what changed, and says where everything stands.
    fn draw(&mut self, s: &mut Shown, cfg: &Arc<Cfg>, w: &Where, reach: bool, step: f32, now: Instant, moves: bool) -> Step {
        let mut done = Step::default();
        let Some((_, pal)) = self.pal.clone() else { return done };
        let scale = w.unit * cfg.look(Which::Report).scale;
        let people = here::now();
        let key = cfg.keys.report.as_ref().map(|k| k.label()).unwrap_or_default();
        let open = self.hover.open().map(|o| o.what);
        let beat = here::beat(&cfg.presence, now, moves);
        let taken = !self.within && show::hand();
        // ---- the report ----
        let over = if open.is_some() && self.over.is_some_and(|o| o.opens().is_some()) { None } else { self.over };
        let view = |scroll: f32, room: f32| View { cfg, pal: &pal, rounds: &self.rounds, picked: s.picked, tab: s.tab, list: s.list, scroll, over, open, pinned: self.hover.pinned(), room, reach, taken, key: &key, here: &people, beat, within: self.within };
        let high = w.screen.high() / scale - 16.0;
        let same = format!("{} {:p} {} {} {} {:?} {:?} {} {} {} {} {} {} {:?} {:.2}", s.turn, Arc::as_ptr(cfg), s.picked, s.tab, s.list, over, open, self.hover.pinned(), reach, taken, s.scroll[s.tab], scale, high, crate::lang::now(), beat) + &people.join(",");
        if self.main_of.as_ref() != Some(&same) {
            let v = view(s.scroll[s.tab], high);
            self.main = page::draw(&v, scale);
            if let Some(m) = &self.main {
                let mut k = Scroll { at: s.scroll[s.tab] };
                k.fit(m.all, m.seen);
                if k.at != s.scroll[s.tab] {
                    // The page got shorter than it was scrolled.
                    s.scroll[s.tab] = k.at;
                    self.main = page::draw(&view(k.at, high), scale);
                }
            }
            (self.main_of, done.new) = (Some(same), true);
        }
        let Some(m) = &self.main else { return done };
        let panel = m.sheet.panel;
        if self.drag.as_ref().is_none_or(|d| !d.going) {
            let one = spot::of(&spot::spots(&cfg.place, &w.screen), Which::Report);
            let size = [(panel[2] - panel[0]) as f32, (panel[3] - panel[1]) as f32];
            let mut at = spot::stand(&one, w.screen.area, size, w.unit, cfg.place.inside);
            if let Some(board) = spot::board().filter(|_| cfg.place.apart && !cfg.report.hide_for_board) {
                at = spot::aside(w.screen.area, place(at, [0, 0, size[0] as i32, size[1] as i32]), board, (8.0 * w.unit).round() as i32);
            }
            let at = [at[0] - panel[0], at[1] - panel[1]];
            done.new |= at != self.main_at;
            self.main_at = at;
        }
        // ---- what is open beside it ----
        let near_scale = scale * cfg.detail.scale;
        let dotted = self.over_near.is_some_and(|h| matches!(h, Hot::Dot(_) | Hot::Row(_)));
        let ring = toward(self.ring, dotted as u8 as f32, step, 90.0, moves);
        done.moving |= ring != self.ring;
        self.ring = ring;
        if let Some(what) = open {
            let over = Over { hot: self.over_near, ring: settle(ring) };
            let same = format!("{} {:p} {} {what:?} {over:?} {} {} {} {near_scale} {high} {:?} {:.2}", s.turn, Arc::as_ptr(cfg), s.picked, self.near_scroll, self.hover.pinned(), self.back.is_some(), crate::lang::now(), beat) + &people.join(",");
            if self.near_of.as_ref() != Some(&same) {
                let first = self.near_of.is_none();
                self.near = closer::draw(&view(0.0, high), what, over, self.near_scroll, self.back.is_some(), w.screen.high() / near_scale - 16.0, near_scale);
                (self.near_of, done.new) = (Some(same), true);
                if first {
                    self.near_seen = 0.0;
                }
                if let Some(n) = &self.near {
                    let mut k = Scroll { at: self.near_scroll };
                    k.fit(n.all, n.seen);
                    self.near_scroll = k.at;
                }
            }
        }
        // The line it belongs to; scrolled out of sight, where that was last.
        if let (Some(what), Some(m)) = (open, &self.main)
            && let Some(a) = m.sheet.hots.iter().find(|h| h.1.opens().is_some_and(|o| matches(o, what))).map(|h| h.0)
        {
            self.row = a[1];
        }
        let shown = toward(self.near_seen, open.is_some() as u8 as f32, step, cfg.looks.motion_ms * 0.6, moves);
        done.moving |= shown != self.near_seen;
        done.new |= shown != self.near_seen;
        self.near_seen = shown;
        if open.is_none() && shown == 0.0 && self.near.take().is_some() {
            (self.near_of, done.new) = (None, true);
        }
        if let (Some(n), Some(m)) = (&self.near, &self.main) {
            let at = beside(cfg.detail.side, w.screen.area, place(self.main_at, m.sheet.panel), [n.sheet.panel[2] - n.sheet.panel[0], n.sheet.panel[3] - n.sheet.panel[1]], self.main_at[1] + self.row, (5.0 * w.unit).round() as i32, (8.0 * w.unit) as i32);
            let at = [at[0] - n.sheet.panel[0], at[1] - n.sheet.panel[1]];
            done.new |= at != self.near_at;
            self.near_at = at;
        }
        // ---- a tooltip ----
        let hot = self.over_near.map(|h| (true, h)).or(self.over.map(|h| (false, h))).filter(|_| cfg.general.tips && self.drag.is_none());
        let v = view(0.0, high);
        let tip = |(near, h): (bool, Hot)| closer::tip(&v, h, if near { self.near.as_ref().map_or(&[], |n| &n.groups) } else { &[] });
        let wanted = hot.and_then(|h| Some((h, tip(h)?)));
        match wanted {
            Some(((near, h), t)) => {
                let since = match self.tip_of {
                    Some((n, o, since)) if (n, o) == (near, h) => since,
                    // From one to the next there is no waiting again.
                    _ if self.tip.is_some() => now.checked_sub(Duration::from_secs(5)).unwrap_or(now),
                    _ => now,
                };
                let fresh = self.tip_of.is_none_or(|o| (o.0, o.1) != (near, h));
                (self.tip_of, self.tip_gone) = (Some((near, h, since)), None);
                let due = now.duration_since(since).as_secs_f32() * 1000.0 >= cfg.touch.tip_ms;
                if due && (fresh || self.tip.is_none() || done.new) {
                    let made = self.make_tip(&t, near, h, &pal, w, scale);
                    done.new |= made.as_ref().map(|m| (m.1, &m.0.dots)) != self.tip.as_ref().map(|m| (m.1, &m.0.dots));
                    self.tip = made;
                }
                done.moving |= !due;
            }
            None => {
                self.tip_of = None;
                if self.tip.is_some() {
                    let since = *self.tip_gone.get_or_insert(now);
                    if now.duration_since(since).as_secs_f32() * 1000.0 >= cfg.touch.tip_gone_ms {
                        (self.tip, self.tip_gone, done.new) = (None, None, true);
                    }
                    done.moving = true;
                }
            }
        }
        done
    }

    fn make_tip(&self, t: &Tip, near: bool, h: Hot, pal: &Pal, w: &Where, scale: f32) -> Option<(Sheet<()>, [i32; 2])> {
        let (sheet, at) = if near { (&self.near.as_ref()?.sheet, self.near_at) } else { (&self.main.as_ref()?.sheet, self.main_at) };
        let of = place(at, sheet.hots.iter().rev().find(|o| o.1 == h)?.0);
        let tip = t.draw(pal, scale, 260.0);
        let size = [tip.panel[2] - tip.panel[0], tip.panel[3] - tip.panel[1]];
        let gap = (5.0 * w.unit).round() as i32;
        // Beside a line of a panel, not over the ones under it that are looked at next.
        let spot = tip_spot(of, size, w.screen.area, gap);
        Some((Sheet { panel: tip.panel, ..tip }, [spot[0] - tip.panel[0], spot[1] - tip.panel[1]]))
    }

    /// All of it as one picture, with its corner on the desk.
    fn picture(&self) -> Option<crate::siege::kit::Merged> {
        let m = self.main.as_ref()?;
        let mut all = vec![Piece::of(&m.sheet, self.main_at, 1.0)];
        if let Some(n) = &self.near {
            all.push(Piece::of(&n.sheet, self.near_at, settle(self.near_seen)));
        }
        if let Some((t, at)) = &self.tip {
            all.push(Piece::of(t, *at, 1.0));
        }
        Some(merge(&all))
    }
}

/// Whether what a line opens is what is open, whichever way round its two are.
pub fn matches(a: Open, b: Open) -> bool {
    match (a, b) {
        (Open::Fight(a), Open::Fight(b)) => closer::same(a, b),
        (a, b) => a == b,
    }
}

/// Where what opens beside the report goes, its corner: the side asked for, or the one with room,
/// level with its line and always on the screen.
pub fn beside(side: Side, area: [i32; 4], main: [i32; 4], [w, h]: [i32; 2], row: i32, gap: i32, edge: i32) -> [i32; 2] {
    let (left, right) = (main[0] - gap - w, main[2] + gap);
    let (fits_left, fits_right) = (left >= area[0], right + w <= area[2]);
    let to_left = match side {
        Side::Left => fits_left || !fits_right,
        Side::Right => fits_left && !fits_right,
        Side::Auto if fits_left && fits_right => main[0] - area[0] >= area[2] - main[2],
        Side::Auto if fits_left || fits_right => fits_left,
        Side::Auto => main[0] - area[0] >= area[2] - main[2],
    };
    let x = if to_left { left } else { right };
    let y = row.min(area[3] - edge - h).max(area[1] + edge.min((area[3] - area[1] - h).max(0)));
    [x.min(area[2] - w).max(area[0]), y]
}

fn run() {
    let Some(mut panel) = Panel::new(Which::Report) else { return };
    let mut state = State::new();
    let mut last = Instant::now();
    let mut place: Option<(Where, Arc<Cfg>, Instant)> = None;
    loop {
        let cfg = crate::siege::now();
        let up = super::wanted() && show::up().report;
        let now = Instant::now();
        let step = now.duration_since(last).as_secs_f32().min(0.05);
        last = now;
        let moves = show::moves(&cfg);
        let ms = cfg.looks.motion_ms;
        let there = with(|s| !s.rounds.is_empty());
        state.seen = toward(state.seen, (up && there) as u8 as f32, step, if up { ms } else { ms * 0.7 }, moves);
        if state.seen == 0.0 {
            if panel.is_up() {
                panel.hide();
                state.rest();
                place = None;
            }
            panel.look();
            // Asked for while it isn't up: nothing it could do.
            show::asks(|a| matches!(a, Ask::ReportNext | Ask::Earlier | Ask::Later | Ask::Latest | Ask::Pin | Ask::Unpin));
            std::thread::sleep(Duration::from_millis(if super::wanted() { 40 } else { 250 }));
            continue;
        }
        if !place.as_ref().is_some_and(|p| Arc::ptr_eq(&p.1, &cfg) && p.2.elapsed() < Duration::from_millis(500)) {
            let screen = spot::screen(&cfg);
            let unit = spot::unit(&cfg, &screen);
            place = Some((Where { screen, unit }, cfg.clone(), now));
        }
        let Some((w, _, _)) = &place else { continue };
        let reach = up && keys::reaches(&cfg);
        panel.let_through(!reach && state.drag.is_none());
        let mouse = {
            let mut m = panel.look();
            // Where nothing is drawn the click goes to what is behind, and only its state is seen.
            m.held |= reach && crate::siege::windows::primary_down();
            m
        };
        let done = with(|s| {
            state.gather(s, &cfg, now);
            for a in show::asks(|a| matches!(a, Ask::ReportNext | Ask::ReportPage(_) | Ask::Earlier | Ask::Later | Ask::Latest | Ask::Pin | Ask::Unpin)) {
                state.ask(s, &cfg, a, now);
            }
            state.point(s, &cfg, w, &mouse, pointer(), reach, now);
            state.gather(s, &cfg, now);
            state.draw(s, &cfg, w, reach, step, now, moves)
        });
        show::report_pinned(state.hover.pinned());
        let over = state.over.is_some() || state.over_near.is_some();
        if cfg.report.pause_hover && over || cfg.report.pause_pin && state.hover.pinned() {
            show::hold_report(Duration::from_secs_f32(step));
        }
        // It comes the last few dots of the way from its side of the screen.
        let seen = settle(state.seen);
        let slide = if moves { (1.0 - seen) * 10.0 * w.unit } else { 0.0 };
        if done.new || state.seen < 1.0 || !panel.is_up() || state.drag.is_some() {
            if let Some(p) = state.picture() {
                let from_right = state.main_at[0] + state.main.as_ref().map_or(0, |m| m.sheet.w / 2) > (w.screen.area[0] + w.screen.area[2]) / 2;
                let x = p.at[0] + (slide * if from_right { 1.0 } else { -1.0 }).round() as i32;
                panel.put([x, p.at[1]], p.size, &p.dots, seen, true);
            }
        }
        let moving = done.new || done.moving || state.seen < 1.0 || !up || state.drag.is_some();
        let hz = cfg.speed.hz * if cfg.speed.low { 0.5 } else { 1.0 };
        let rests = !moving && cfg.speed.idle && !over;
        std::thread::sleep(Duration::from_secs_f32(if rests { (2.0 / hz).max(0.033) } else { 1.0 / hz }));
    }
}

/// Dev aid: draws the report of the round `picked` as it is on screen, and saves the picture.
/// `look` is words: "t1" the page, "l" the list of rounds, "f0" the fight on that line looked at
/// closer, "p2" a player, "h1" the dot of that hit pointed at, "z" the first part of a body, "s"
/// pinned, "left" the report on the left, "w1280x720" a screen.
pub fn save(rounds: Vec<Report>, picked: usize, look: &str, scale: f32, to: &std::path::Path) -> String {
    let words: Vec<&str> = look.split([',', ' ']).collect();
    let after = |c: &str| words.iter().find_map(|w| w.strip_prefix(c)?.parse::<usize>().ok());
    let mut cfg = (*crate::siege::now()).clone();
    if words.contains(&"left") {
        cfg.place.spots.report.at = crate::siege::cfg::Nine::Left;
    }
    if words.contains(&"compact") {
        cfg.detail.compact = true;
    }
    if words.contains(&"contrast") {
        cfg.looks.contrast = true;
    }
    if words.contains(&"streamer") {
        cfg.hide.streamer = true;
    }
    let cfg = Arc::new(cfg);
    let size = words.iter().find_map(|w| w.strip_prefix('w')?.split_once('x')).and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])).unwrap_or([(1280.0 * scale) as i32, (1080.0 * scale) as i32]);
    let screen = Screen { area: [0, 0, size[0], size[1]], main: true, ..Default::default() };
    let w = Where { unit: spot::unit(&cfg, &screen), screen };
    let now = Instant::now();
    let mut s = Shown { picked, rounds, turn: 1, tab: after("t").unwrap_or(0), list: words.contains(&"l"), ..Default::default() };
    let mut state = State::new();
    state.gather(&mut s, &cfg, now);
    let Some(r) = state.rounds.get(picked).cloned() else { return "nothing to draw".into() };
    let pal = Pal::of(&cfg, Which::Report);
    let view = View { cfg: &cfg, pal: &pal, rounds: &state.rounds, picked, tab: s.tab, list: false, scroll: 0.0, over: None, open: None, pinned: false, room: 1000.0, reach: true, taken: false, key: "", here: &[], beat: 1.0, within: false };
    let fights = if s.tab == 0 { page::listed(&view, &r) } else { r.everybodys() };
    let what = after("f").and_then(|n| fights.get(n)).map(|f| Open::Fight(f.key())).or(after("p").filter(|p| *p < r.players.len()).map(Open::Player));
    if let Some(o) = what {
        state.open(o, words.contains(&"s"), now);
    }
    let later = |n: u64| now + Duration::from_millis(400 * n);
    for n in 1..6 {
        state.draw(&mut s, &cfg, &w, true, 1.0, later(n), false);
        if let Some(near) = &state.near {
            let dots: Vec<Hot> = near.sheet.hots.iter().map(|h| h.1).filter(|h| matches!(h, Hot::Dot(_))).collect();
            let zone = near.sheet.hots.iter().map(|h| h.1).find(|h| matches!(h, Hot::Zone(..)));
            state.over_near = after("h").and_then(|n| dots.get(n).copied()).or(zone.filter(|_| words.contains(&"z")));
        }
        if let Some(n) = after("head") {
            state.over = Some(Hot::Head(n));
        }
        if let Some(n) = after("fact") {
            state.over = Some(Hot::Fact(n));
        }
    }
    let Some(p) = state.picture() else { return "nothing to draw".into() };
    let mut dots = p.dots;
    dots.chunks_exact_mut(4).for_each(|d| {
        d.swap(0, 2);
        // On the dark brown of a wall in the game, to see the shadow and the corners.
        let clear = 255 - d[3] as u32;
        for (k, wall) in [92u32, 78, 66].into_iter().enumerate() {
            d[k] = (d[k] as u32 + wall * clear / 255).min(255) as u8;
        }
        d[3] = 255;
    });
    image::save_buffer(to, &dots, p.size[0] as u32, p.size[1] as u32, image::ColorType::Rgba8).map_or_else(|e| e.to_string(), |_| format!("{:?} at {:?}", p.size, p.at))
}

#[cfg(test)]
mod tests;
