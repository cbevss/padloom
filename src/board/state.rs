//! The scoreboard between two looks at it: which page and playlist, how it is sorted, what the
//! pointer is on and what is open. Apart from any window, so that the one over the game, the
//! page of the application overlay and a test can all have it.

use super::page::{self, Act, Hot, View};
use super::{Game, Sheet, columns, details, known, sample, tips, with};
use crate::siege::cfg::{BoardTab, Cfg, Col, Hide, Native, Playlist, Which};
use crate::siege::hover::{Hover, Look};
use crate::siege::kit::{Area, Merged, Pal, Piece, Sheet as Drawn, Tip, merge, tip_spot};
use crate::siege::show::{self, About, Ask, Go, Phase};
use crate::siege::spot::{self, Screen};
use crate::siege::windows::Mouse;
use crate::siege::here;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where the board is drawn: the area it may use, on the desk or on a page, and how many dots a
/// measure takes. On a page the board's own corner is where the counting begins, and the area is
/// what can be seen of the page.
#[derive(Clone)]
pub struct Where {
    pub area: Area,
    pub unit: f32,
    /// The screen it is on; none on a page.
    pub screen: Option<Screen>,
    /// How much of a page it fills, and how round the page's lower corners are, in dots.
    pub room: Option<([i32; 2], f32)>,
}

/// What of a player a made-up board has open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Open {
    History,
    Details,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum On {
    Main,
    Card,
}

struct Drag {
    from: [i32; 2],
    corner: [i32; 2],
    going: bool,
}

/// What was pressed on a board that is on a page, for the page to do.
#[derive(Clone, PartialEq, Debug)]
pub enum Want {
    /// A page about somebody.
    Go(Go),
    /// The damage report of a round.
    Round(u32),
}

/// What one look came to.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub new: bool,
    pub moving: bool,
}

pub struct State {
    within: bool,
    pal: Option<(Arc<Cfg>, Pal)>,
    sheet: Option<Sheet>,
    /// Whether a match is on. Without one nothing of the last is shown.
    on: bool,
    /// It is a made-up one, and nothing is looked up for it.
    sample: bool,
    of: Option<([u64; 2], Option<usize>)>,
    pub career: bool,
    turned: bool,
    list: bool,
    /// The playlist chosen, and the match it was chosen in.
    chosen: Option<(String, Playlist)>,
    /// How each page is sorted, the careers' and the match's, and after them those of a match
    /// where everybody plays for themselves: that one always begins with the most kills on top.
    sort: [Option<(Col, bool)>; 4],
    /// The players as they stand, and what they were put in that order for.
    order: [Vec<u64>; 2],
    order_of: Option<(String, bool, Option<(Col, bool)>, bool)>,
    over: Option<(On, Hot)>,
    hover: Hover<u64>,
    open: Option<u64>,
    pinned: bool,
    main: Option<Drawn<Hot>>,
    main_of: Option<String>,
    pub main_at: [i32; 2],
    /// What `main` was drawn for while nobody looked.
    drawn_for: Option<String>,
    pop: Option<Drawn<Hot>>,
    pop_of: Option<String>,
    pop_at: [i32; 2],
    pop_seen: f32,
    card: Option<Drawn<Hot>>,
    card_of: Option<String>,
    card_at: [i32; 2],
    card_seen: f32,
    tip: Option<(Drawn<()>, [i32; 2])>,
    tip_of: Option<(On, Hot, Instant)>,
    tip_gone: Option<Instant>,
    drag: Option<Drag>,
    was_down: bool,
    calm: u64,
    copied: Option<(Hot, Instant)>,
    /// The last time careers were asked for.
    asked: Option<Instant>,
    /// The round whose damage report was opened from here.
    looked: Option<u32>,
    pub wants: Option<Want>,
}

pub fn settle(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn toward(v: f32, to: f32, step: f32, ms: f32, moves: bool) -> f32 {
    if !moves {
        return to;
    }
    let by = step * 1000.0 / ms.max(1.0);
    if v < to { (v + by).min(to) } else { (v - by).max(to) }
}

fn placed(at: [i32; 2], a: Area) -> Area {
    [at[0] + a[0], at[1] + a[1], at[0] + a[2], at[1] + a[3]]
}

fn size(a: Area) -> [i32; 2] {
    [a[2] - a[0], a[3] - a[1]]
}

impl State {
    pub fn new(within: bool) -> Self {
        State {
            within,
            pal: None,
            sheet: None,
            on: true,
            sample: false,
            of: None,
            career: true,
            turned: false,
            list: false,
            chosen: None,
            sort: [None; 4],
            order: Default::default(),
            order_of: None,
            over: None,
            hover: Hover::default(),
            open: None,
            pinned: false,
            main: None,
            main_of: None,
            main_at: [0; 2],
            drawn_for: None,
            pop: None,
            pop_of: None,
            pop_at: [0; 2],
            pop_seen: 0.0,
            card: None,
            card_of: None,
            card_at: [0; 2],
            card_seen: 0.0,
            tip: None,
            tip_of: None,
            tip_gone: None,
            drag: None,
            was_down: false,
            calm: show::calm(),
            copied: None,
            asked: None,
            looked: None,
            wants: None,
        }
    }

    /// It comes up again: on the page it is to open on, with nothing open.
    pub fn begin(&mut self, cfg: &Cfg) {
        let b = &cfg.board;
        let tab = if self.within { cfg.live.tab } else { b.tab };
        if self.alone() {
            (self.career, self.turned) = (false, false);
        } else if !(self.turned && b.remember_tab) {
            self.career = tab == BoardTab::Career;
        }
        let kept = b.sort.filter(|_| b.remember_sort).map(|c| (c, !b.sort_up));
        let [careers, play] = [true, false].map(|career| kept.filter(|k| columns::places(cfg, career, 1076.0, false).iter().any(|p| p.what == k.0)));
        self.sort = [careers, play, None, None];
        self.list = false;
        self.close();
        (self.over, self.tip, self.tip_of) = (None, None, None);
        (self.pop, self.pop_of, self.pop_seen) = (None, None, 0.0);
        (self.card, self.card_of, self.card_seen) = (None, None, 0.0);
        if self.within {
            self.main_of = None;
        }
        self.calm = show::calm();
    }

    /// Everything a picture drawn beforehand has to agree on to be the right one to begin with.
    fn stands_for(&self, cfg: &Arc<Cfg>, w: &Where) -> String {
        let id = with(|s| s.id().map(str::to_string));
        format!("{:p} {} {} {id:?} {:?} {} {:?}", Arc::as_ptr(cfg), self.career, self.on, w.area, w.unit, crate::lang::now())
    }

    /// Draws the match while the board isn't up, if anything about it changed, so that it is there
    /// the moment its key is pressed. Nobody is looked up for it.
    pub fn ready(&mut self, cfg: &Arc<Cfg>, w: &Where, reach: bool, now: Instant) {
        self.take(cfg);
        self.draw(cfg, w, reach, 0.0, now, false);
        self.drawn_for = Some(self.stands_for(cfg, w));
    }

    /// Whether what was drawn like that can be shown as it is.
    pub fn is_ready(&self, cfg: &Arc<Cfg>, w: &Where) -> bool {
        self.main.is_some() && self.drawn_for.as_ref() == Some(&self.stands_for(cfg, w))
    }

    /// Over the game there is only the match that is on. Says whether it was, and is no more.
    pub fn match_is(&mut self, on: bool) -> bool {
        let was = std::mem::replace(&mut self.on, on);
        if was != on {
            self.of = None;
        }
        was && !on
    }

    fn close(&mut self) {
        self.hover.close();
        (self.open, self.pinned) = (None, false);
    }

    pub fn pinned(&self) -> bool {
        self.pinned && self.open.is_some() || self.hover.pinned()
    }

    pub fn touched(&self) -> bool {
        self.over.is_some() || self.list || self.drag.is_some()
    }

    pub fn dragged(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether everybody plays for themselves in the match on it.
    fn alone(&self) -> bool {
        self.sheet.as_ref().is_some_and(|s| s.game == Game::Alone)
    }

    /// Which of `sort` the page that is open goes by.
    fn page(&self) -> usize {
        !self.career as usize + 2 * self.alone() as usize
    }

    /// The match on it, for whoever shows something beside it.
    pub fn sheet(&self) -> Option<&Sheet> {
        self.sheet.as_ref()
    }

    /// How large the board itself is, in dots, without what opens over it.
    pub fn size(&self) -> Option<[i32; 2]> {
        self.main.as_ref().map(|m| size(m.panel))
    }

    fn playlist(&self, cfg: &Cfg, s: &Sheet) -> Playlist {
        match &self.chosen {
            Some((id, p)) if *id == s.id => *p,
            _ => cfg.board.playlist,
        }
    }

    /// Takes the match as it stands, if anything about it changed.
    pub fn gather(&mut self, cfg: &Arc<Cfg>, now: Instant) {
        self.take(cfg);
        if self.asked.is_none_or(|t| now.duration_since(t) > Duration::from_secs(1)) {
            self.asked = Some(now);
            if let Some(s) = self.sheet.as_ref().filter(|_| !self.sample) {
                known::look_up(s, cfg.board.refresh.then(|| Duration::from_secs_f32(cfg.speed.players_min * 60.0)));
            }
        }
    }

    fn take(&mut self, cfg: &Arc<Cfg>) {
        if !self.pal.as_ref().is_some_and(|p| Arc::ptr_eq(&p.0, cfg)) {
            self.pal = Some((cfg.clone(), Pal::of(cfg, Which::Board)));
        }
        let turns = [with(|s| s.turn), known::turn()];
        let of = |s: &Sheet, state: &Self| known::index(state.playlist(cfg, s), &s.kind);
        let same = self.of.as_ref().is_some_and(|o| o.0 == turns && self.sheet.as_ref().is_none_or(|s| of(s, self) == o.1));
        if !same {
            let posed = with(|s| s.posed.clone());
            self.sample = posed.is_some();
            let mut sheet = posed.or_else(|| with(|s| s.sheet()).filter(|_| self.on));
            let playlist = sheet.as_ref().and_then(|s| of(s, self));
            if let Some(s) = sheet.as_mut().filter(|_| !self.sample) {
                known::fill(s, playlist);
            }
            let other = sheet.as_ref().map(|s| &s.id) != self.sheet.as_ref().map(|s| &s.id);
            (self.sheet, self.of) = (sheet, Some((turns, playlist)));
            if other {
                self.close();
                self.looked = None;
                self.career &= !self.alone();
                (self.sort[2], self.sort[3]) = (None, None);
            }
        }
        self.arrange(cfg);
    }

    /// Puts the rows in order. While the pointer is on them they stay where they are.
    fn arrange(&mut self, cfg: &Cfg) {
        let sort = self.sort[self.page()];
        let Some(s) = &mut self.sheet else { return };
        let alone = s.game == Game::Alone;
        let you_top = cfg.board.you_top && !alone;
        let of = (s.id.clone(), self.career, sort, you_top);
        let still = cfg.board.freeze && (self.over.is_some() || self.open.is_some() || self.hover.open().is_some());
        let keeps = still && self.order_of.as_ref() == Some(&of);
        for (team, order) in s.teams.iter_mut().zip(&mut self.order) {
            // Under the headings nobody touched, both pages have the highest score on top.
            columns::sort(&mut team.rows, Some(sort.unwrap_or((Col::Score, true))), you_top);
            if sort.is_none() && alone {
                team.rows.sort_by_key(|r| r.place.wrapping_sub(1));
            } else if sort.is_none() {
                team.rows.sort_by_key(|r| r.gone);
            }
            if keeps {
                team.rows.sort_by_key(|r| order.iter().position(|k| *k == r.key()).unwrap_or(usize::MAX));
            }
            *order = team.rows.iter().map(|r| r.key()).collect();
        }
        self.order_of = Some(of);
    }

    // ---- the pointer ----

    /// One look at the pointer. `at` is where it is, in the measure of the area; `reach` says
    /// whether it can be on anything at all.
    pub fn point(&mut self, cfg: &Cfg, w: &Where, mouse: &Mouse, at: [i32; 2], reach: bool, now: Instant) {
        let on = |corner: [i32; 2]| (at[0] - corner[0], at[1] - corner[1]);
        let there = reach && mouse.at.is_some() || mouse.held && self.drag.is_some();
        let card = self.card.as_ref().filter(|_| there && self.card_seen > 0.3 && self.open.is_some()).and_then(|c| c.under(on(self.card_at)));
        self.over = match card {
            Some(h) => Some((On::Card, h)),
            None => self.main.as_ref().filter(|_| there).and_then(|m| m.under(on(self.main_at))).map(|h| (On::Main, h)),
        };
        let t = &cfg.touch;
        if std::mem::replace(&mut self.calm, show::calm()) != self.calm {
            self.close();
        }
        if self.open.is_some_and(|k| self.view_row(k).is_none()) || self.open.is_some() && page::leads(cfg, self.within) {
            (self.open, self.pinned) = (None, false);
        }
        if mouse.pressed.is_some() && reach {
            show::touched();
            match self.over {
                Some((_, h)) => self.press(cfg, h, at, now),
                None => self.list = false,
            }
        }
        if mouse.held && !self.was_down && self.over.is_none() {
            // A click beside the board goes to the game; it still lets go of things.
            self.list = false;
            if t.outside {
                self.close();
            }
        }
        self.was_down = mouse.held;
        self.dragging(cfg, w, at, mouse.held);
        // ---- the operators somebody played ----
        let own = crate::siege::cfg::Touch { hover_ms: cfg.board.history_ms, hover: t.hover && cfg.board.history, pin: cfg.board.history_pin, safe: false, ..t.clone() };
        let over = match self.over {
            Some((On::Main, Hot::Face(k))) if cfg.board.history && !self.list && self.drag.is_none() => Some(k),
            _ => None,
        };
        let beside = self.pop.as_ref().filter(|_| self.hover.open().is_some()).map(|p| placed(self.pop_at, p.panel));
        let look = Look { at: reach.then_some(at.map(|v| v as f32)), over, inside: false, beside: beside.map(|b| b.map(|v| v as f32)) };
        self.hover.step(&own, look, now);
    }

    fn view_row(&self, key: u64) -> Option<(usize, &super::Row)> {
        self.sheet.as_ref()?.teams.iter().enumerate().find_map(|(t, team)| Some((t, team.rows.iter().find(|r| r.key() == key)?)))
    }

    fn press(&mut self, cfg: &Cfg, h: Hot, at: [i32; 2], now: Instant) {
        let was_list = std::mem::take(&mut self.list);
        let id = self.sheet.as_ref().map(|s| s.id.clone()).unwrap_or_default();
        match h {
            Hot::Menu => self.list = !was_list,
            Hot::Choice(n) => {
                self.chosen = Some((id, Playlist::at(n)));
                self.of = None;
            }
            _ if was_list => {}
            Hot::Tab(career) => self.turn(career),
            Hot::Head(c) if cfg.board.sorting => self.sort_by(cfg, c),
            Hot::Face(k) if cfg.board.history && cfg.board.history_pin && !(cfg.board.details && page::leads(cfg, self.within)) => {
                let own = crate::siege::cfg::Touch { pin: true, ..cfg.touch.clone() };
                self.hover.click(&own, k, now);
            }
            Hot::Met(k) if page::leads(cfg, self.within) => self.go(cfg, k, About::Encounters),
            Hot::Row(k) | Hot::Face(k) | Hot::Name(k) | Hot::Met(k) | Hot::Party(k) | Hot::Slot(k) | Hot::Sign(k) | Hot::Reversed(k) | Hot::Cell(k, ..) if cfg.board.details => {
                self.hover.close();
                if page::leads(cfg, self.within) {
                    self.go(cfg, k, About::Profile);
                } else if self.open == Some(k) { (self.open, self.pinned) = (None, false) } else { self.open = Some(k) }
            }
            Hot::Round(n) if cfg.board.review && self.sheet.as_ref().is_some_and(|s| s.slots.get(n).is_some_and(|s| s.won.is_some())) => {
                if self.within && crate::fights::has_round(&id, n as u32) {
                    (self.wants, self.looked) = (Some(Want::Round(n as u32)), Some(n as u32));
                } else if !self.within && crate::fights::look_at(&id, n as u32) {
                    self.looked = Some(n as u32);
                }
            }
            Hot::Credit => {
                crate::platform::open_url(crate::tracker::SITE);
            }
            Hot::Id => {
                if crate::platform::copy_text(&id) {
                    self.copied = Some((h, now));
                }
            }
            Hot::Pin => self.pinned = !self.pinned,
            Hot::Shut => (self.open, self.pinned) = (None, false),
            Hot::Act(a) => self.act(a, &id, now),
            Hot::Move if !self.within => {
                let still = cfg.touch.lock_play && show::phase() == Phase::Action;
                if cfg.touch.drag && !still {
                    self.drag = Some(Drag { from: at, corner: self.main_at, going: false });
                }
            }
            Hot::Panel | Hot::Move | Hot::Side(_) | Hot::Standing if cfg.touch.outside && !self.pinned => self.close(),
            _ => {}
        }
    }

    pub fn turn(&mut self, career: bool) {
        (self.career, self.turned, self.list) = (career, true, false);
    }

    /// The first press puts the most on top, the next the least, and the third is as it was.
    fn sort_by(&mut self, cfg: &Cfg, c: Col) {
        let (page, alone) = (self.page(), self.alone());
        let at = &mut self.sort[page];
        *at = match *at {
            Some((was, falling)) if was == c && falling == columns::falls(c) => Some((c, !falling)),
            Some((was, _)) if was == c => None,
            _ => Some((c, columns::falls(c))),
        };
        if cfg.board.remember_sort && !self.within && !alone {
            let to = *at;
            crate::siege::change(true, move |c| (c.board.sort, c.board.sort_up) = (to.map(|t| t.0), to.is_some_and(|t| !t.1)));
        }
    }

    /// Opens a page about a player: here, or in the application overlay, which takes the place of
    /// the scoreboard.
    fn go(&mut self, cfg: &Cfg, key: u64, about: About) {
        if let Some((_, r)) = self.view_row(key).filter(|(team, r)| known::opens(cfg, r, *team)) {
            let c = r.career.as_ref();
            let to = Go { id: r.id.clone(), user: c.map(|c| c.user.clone()).unwrap_or_default(), platform: c.map(|c| c.platform.clone()).unwrap_or_default(), name: r.name.clone(), about };
            if self.within { self.wants = Some(Want::Go(to)) } else { show::go(to) }
        }
    }

    fn act(&mut self, a: Act, id: &str, now: Instant) {
        let Some(key) = self.open else { return };
        let Some((_, r)) = self.view_row(key) else { return };
        let (who, name) = (r.id.clone(), r.name.clone());
        match a {
            Act::Copy => {
                if crate::platform::copy_text(&name) {
                    self.copied = Some((Hot::Act(a), now));
                }
            }
            Act::Damage | Act::Fights => {
                crate::fights::look_at_player(id, &who, a == Act::Fights);
            }
        }
    }

    fn dragging(&mut self, cfg: &Cfg, w: &Where, at: [i32; 2], held: bool) {
        let (Some(d), Some(m), Some(screen)) = (&mut self.drag, &self.main, &w.screen) else { return };
        let gone = [at[0] - d.from[0], at[1] - d.from[1]];
        d.going |= (gone[0] as f32).hypot(gone[1] as f32) > cfg.touch.slack * w.unit;
        let p = m.panel;
        let big = size(p).map(|v| v as f32);
        if d.going {
            let to = [d.corner[0] + p[0] + gone[0], d.corner[1] + p[1] + gone[1]];
            let margin = spot::of(&spot::spots(&cfg.place, screen), Which::Board).margin;
            let (to, _) = spot::snap(&cfg.place, w.area, big, to, w.unit, margin, &[]);
            let last = [w.area[2] - big[0] as i32, w.area[3] - big[1] as i32];
            let to = [0, 1].map(|k| to[k].min(last[k]).max(w.area[k]));
            self.main_at = [to[0] - p[0], to[1] - p[1]];
        }
        if !held {
            let going = d.going;
            self.drag = None;
            if going {
                let (to, screen, remember) = ([self.main_at[0] + p[0], self.main_at[1] + p[1]], screen.clone(), cfg.general.remember_spots);
                crate::siege::change(remember, move |c| {
                    let mut spots = spot::spots(&c.place, &screen);
                    let one = spot::of_mut(&mut spots, Which::Board);
                    *one = spot::dropped(one, screen.area, big, to);
                    spot::set_spots(&mut c.place, &screen, spots);
                    // Set down somewhere, it no longer covers the game's own in the middle.
                    c.board.native = Native::Placed;
                });
            }
        }
    }

    /// What the keys asked for.
    pub fn ask(&mut self, a: Ask) {
        match a {
            Ask::BoardOther => self.turn(!self.career),
            Ask::BoardCareer => self.turn(true),
            Ask::BoardPlay => self.turn(false),
            Ask::Pin => self.pinned = self.open.is_some(),
            Ask::Unpin => self.close(),
            _ => {}
        }
    }

    // ---- made up ----

    /// One of a made-up match, turned to a page and with something of a player open, drawn once
    /// so many dots to a measure of its own.
    pub fn sample(cfg: &Arc<Cfg>, stand: sample::Stand, career: bool, open: Option<Open>, scale: f32) -> State {
        let w = Where { area: [0, 0, 20_000, 20_000], unit: scale / cfg.look(Which::Board).scale, screen: None, room: None };
        Self::made_up(cfg, stand, career, open, &w)
    }

    /// The same as it fills a page so large, whose lower corners are so round.
    pub fn sample_page(cfg: &Arc<Cfg>, room: [i32; 2], round: f32, unit: f32) -> State {
        let w = Where { area: [0, 0, room[0], room[1]], unit, screen: None, room: Some((room, round)) };
        Self::made_up(cfg, sample::Stand::Regular, false, None, &w)
    }

    fn made_up(cfg: &Arc<Cfg>, stand: sample::Stand, career: bool, open: Option<Open>, w: &Where) -> State {
        let now = Instant::now();
        let mut s = State::new(w.room.is_some());
        s.begin(cfg);
        (s.sheet, s.sample, s.career) = (Some(sample::sheet(stand)), true, career);
        s.pal = Some((cfg.clone(), Pal::of(cfg, Which::Board)));
        s.arrange(cfg);
        s.draw(cfg, w, true, 1.0, now, false);
        let who = |t: usize, n: usize| s.sheet.as_ref().and_then(|s| s.teams[t].rows.get(n)).map(|r| r.key());
        match open {
            Some(Open::History) => {
                if let Some(k) = who(0, 1) {
                    s.hover.show(k, false, now);
                }
            }
            Some(Open::Details) => s.open = who(1, 0),
            None => return s,
        }
        s.draw(cfg, w, true, 1.0, now, false);
        s
    }

    // ---- the drawing ----

    /// How large it is drawn so that all of it is on the screen.
    fn scale(&self, cfg: &Cfg, w: &Where, plan: &page::Plan) -> f32 {
        let [wide, high] = size(w.area).map(|v| v as f32);
        if self.within {
            return w.unit.max(0.3);
        }
        (w.unit * cfg.look(Which::Board).scale).min((wide - 8.0) / plan.wide).min((high - 8.0) / plan.high).max(0.3)
    }

    /// Draws what changed, and says whether anything did.
    pub fn draw(&mut self, cfg: &Arc<Cfg>, w: &Where, reach: bool, step: f32, now: Instant, moves: bool) -> Step {
        let mut done = Step::default();
        let Some((_, pal)) = self.pal.clone() else { return done };
        let people = if self.sample { Arc::new(sample::here()) } else { here::now() };
        let label = |k: &Option<crate::scripts::Hotkey>| k.as_ref().map(|k| k.label()).unwrap_or_default();
        let (key, touch) = (label(&cfg.keys.board), label(&cfg.keys.mouse));
        let problem = known::problem();
        let over = self.over.filter(|o| o.0 == On::Main).map(|o| o.1).filter(|_| self.drag.is_none());
        let pop = self.hover.open().map(|o| o.what);
        let playlist = self.sheet.as_ref().map_or(cfg.board.playlist, |s| self.playlist(cfg, s));
        let sheet = self.sheet.clone();
        let without = crate::siege::pace::without();
        let mut view = View {
            cfg,
            pal: &pal,
            sheet: sheet.as_ref(),
            career: self.career,
            list: self.list,
            playlist,
            sort: self.sort[self.page()],
            // Its row is marked for as long as the list of a player is open.
            over: over.or(pop.map(Hot::Face)),
            open: self.open,
            reach,
            taken: !self.within && !self.sample && show::hand(),
            key: &key,
            touch: &touch,
            problem: problem.as_deref(),
            waiting: known::busy(),
            here: &people,
            within: self.within,
            playing: self.on,
            without,
            room: None,
            round: 0.0,
            looked: self.looked.filter(|_| crate::fights::has_round(sheet.as_ref().map_or("", |s| &s.id), self.looked.unwrap_or(u32::MAX))),
        };
        let scale = if let Some((room, round)) = w.room {
            let room = room.map(|v| v as f32);
            let scale = w.unit * page::zoom(&view, room, w.unit);
            (view.room, view.round) = (Some(room.map(|v| v / scale)), round / scale);
            scale
        } else {
            self.scale(cfg, w, &page::plan(&view))
        };
        let plan = page::plan(&view);
        let common = format!("{:?} {:?} {without} {:p} {} {playlist:?} {:?} {scale} {:?} {:?} {:?} {}", self.of, (sheet.is_some(), self.on), Arc::as_ptr(cfg), self.career, self.order, view.room, crate::lang::now(), view.looked, people.join(","));
        let same = format!("{common} {} {:?} {:?} {:?} {reach} {} {key} {touch} {problem:?} {}", self.list, view.sort, view.over, self.open, view.taken, view.waiting);
        if self.main_of.as_ref() != Some(&same) {
            (self.main, self.main_of, done.new) = (Some(page::draw(&view, scale)), Some(same), true);
            self.drawn_for = None;
        }
        let Some(m) = &self.main else { return done };
        let panel = m.panel;
        if self.drag.as_ref().is_none_or(|d| !d.going) {
            let big = size(panel);
            let at = match &w.screen {
                Some(screen) if cfg.board.native == Native::Placed => spot::stand(&spot::of(&spot::spots(&cfg.place, screen), Which::Board), w.area, big.map(|v| v as f32), w.unit, cfg.place.inside),
                Some(_) => [0, 1].map(|k| (w.area[k] + w.area[k + 2] - big[k]) / 2),
                None => [0, 0],
            };
            let at = [at[0] - panel[0], at[1] - panel[1]];
            done.new |= at != self.main_at;
            self.main_at = at;
        }
        let board = placed(self.main_at, panel);
        let dots = |v: f32| (v * scale).round() as i32;
        // ---- the operators somebody played ----
        view.over = None;
        if let Some(k) = pop {
            let same = format!("{common} {k}");
            if self.pop_of.as_ref() != Some(&same) {
                (self.pop, self.pop_of, done.new) = (details::history(&view, k, scale), Some(same), true);
            }
        }
        let shown = toward(self.pop_seen, (pop.is_some() && self.pop.is_some()) as u8 as f32, step, cfg.looks.motion_ms * 0.6, moves);
        done.moving |= shown != self.pop_seen;
        done.new |= shown != self.pop_seen;
        self.pop_seen = shown;
        if pop.is_none() && shown == 0.0 {
            done.new |= self.pop.take().is_some();
            self.pop_of = None;
        }
        if let (Some(k), Some(p), Some(m)) = (pop, &self.pop, &self.main)
            && let Some(face) = m.place(|h| *h == Hot::Face(k)).map(|a| placed(self.main_at, a))
        {
            let [_, high] = size(p.panel);
            // At its side, where it hides neither the pictures above nor the ones below.
            let y = (face[1] + dots(2.0)).min(w.area[3] - high - 4).max(w.area[1] + 4);
            let at = [face[2] + dots(4.0) - p.panel[0], y - p.panel[1]];
            done.new |= at != self.pop_at;
            self.pop_at = at;
        }
        // ---- everything of one player ----
        view.over = self.over.filter(|o| o.0 == On::Card).map(|o| o.1);
        if let Some(k) = self.open {
            let same = format!("{common} {k} {} {:?} {}", self.pinned, view.over, crate::fights::turn());
            if self.card_of.as_ref() != Some(&same) {
                (self.card, self.card_of, done.new) = (details::draw(&view, k, self.pinned, scale), Some(same), true);
            }
        }
        let shown = toward(self.card_seen, (self.open.is_some() && self.card.is_some()) as u8 as f32, step, cfg.looks.motion_ms, moves);
        done.moving |= shown != self.card_seen;
        done.new |= shown != self.card_seen;
        self.card_seen = shown;
        if self.open.is_none() && shown == 0.0 {
            done.new |= self.card.take().is_some();
            self.card_of = None;
        }
        if let (Some(k), Some(c)) = (self.open, &self.card)
            && let Some((team, _)) = view.row(k)
        {
            let [wide, high] = size(c.panel);
            let x = board[0] + dots(page::RAIL) + (dots(plan.body - page::RAIL) - wide) / 2;
            // Over the other team, so that the row it is of can still be seen; or else over the
            // other half of the list.
            let row = self.main.as_ref().filter(|_| self.alone()).and_then(|m| m.place(|h| *h == Hot::Row(k))).map(|a| placed(self.main_at, a));
            let y = if let Some([_, up, _, down]) = row {
                if up + down < board[1] + board[3] { down + dots(4.0) } else { up - high - dots(4.0) }
            } else if team == 0 { board[1] + dots(plan.teams[1]) - dots(84.0) } else { board[1] + dots(plan.teams[1]) - high - dots(4.0) };
            let y = y.min(w.area[3] - high).max(w.area[1]);
            let at = [x - c.panel[0], y - c.panel[1]];
            done.new |= at != self.card_at;
            self.card_at = at;
        }
        self.tips(cfg, &pal, &view, w, scale, now, &mut done);
        done
    }

    #[allow(clippy::too_many_arguments)]
    fn tips(&mut self, cfg: &Cfg, pal: &Pal, view: &View, w: &Where, scale: f32, now: Instant, done: &mut Step) {
        let gone = |since: Instant, ms: f32| now.duration_since(since).as_secs_f32() * 1000.0 >= ms;
        if self.copied.is_some_and(|c| gone(c.1, 1400.0)) {
            self.copied = None;
        }
        let hot = self.over.filter(|_| cfg.general.tips && (cfg.board.tips || self.copied.is_some()) && self.drag.is_none() && !self.list);
        let say = |h: Hot| if self.copied.is_some_and(|c| c.0 == h) { Some(Tip::new("").note(crate::lang::tr("Copied"))) } else { tips::tip(view, h) };
        match hot.and_then(|h| Some((h, say(h.1)?))) {
            Some(((on, h), t)) => {
                let fresh = self.tip_of.is_none_or(|o| (o.0, o.1) != (on, h));
                let since = match self.tip_of {
                    Some((_, _, since)) if !fresh => since,
                    // From one to the next there is no waiting again.
                    _ if self.tip.is_some() => now.checked_sub(Duration::from_secs(5)).unwrap_or(now),
                    _ => now,
                };
                (self.tip_of, self.tip_gone) = (Some((on, h, since)), None);
                let due = gone(since, cfg.touch.tip_ms) || self.copied.is_some();
                if due {
                    let made = self.tip_at(&t, on, h, pal, w, scale);
                    done.new |= made.as_ref().map(|m| (m.1, &m.0.dots)) != self.tip.as_ref().map(|m| (m.1, &m.0.dots));
                    self.tip = made;
                }
                done.moving |= !due;
            }
            None => {
                self.tip_of = None;
                if self.tip.is_some() {
                    let since = *self.tip_gone.get_or_insert(now);
                    if gone(since, cfg.touch.tip_gone_ms) {
                        (self.tip, self.tip_gone, done.new) = (None, None, true);
                    }
                    done.moving = true;
                }
            }
        }
    }

    fn tip_at(&self, t: &Tip, on: On, h: Hot, pal: &Pal, w: &Where, scale: f32) -> Option<(Drawn<()>, [i32; 2])> {
        let (sheet, at) = match on {
            On::Main => (self.main.as_ref()?, self.main_at),
            On::Card => (self.card.as_ref()?, self.card_at),
        };
        let of = placed(at, sheet.place(|o| *o == h)?);
        let tip = t.draw(pal, scale, 300.0);
        let spot = tip_spot(of, size(tip.panel), w.area, (4.0 * scale).round() as i32);
        let at = [spot[0] - tip.panel[0], spot[1] - tip.panel[1]];
        Some((tip, at))
    }

    /// Where the board itself is, without its shadow and what is open over it.
    pub fn panel(&self) -> Option<Area> {
        let (p, [x, y]) = (self.main.as_ref()?.panel, self.main_at);
        Some([p[0] + x, p[1] + y, p[2] + x, p[3] + y])
    }

    /// All of it as one picture, with its corner where it goes.
    /// Where the board itself is, without what is open beside it.
    pub fn place(&self) -> Option<[i32; 4]> {
        self.main.as_ref().map(|m| placed(self.main_at, m.panel))
    }

    pub fn picture(&self) -> Option<Merged> {
        let m = self.main.as_ref()?;
        let mut all = vec![Piece::of(m, self.main_at, 1.0)];
        if let Some(c) = &self.card {
            all.push(Piece::of(c, self.card_at, settle(self.card_seen)));
        }
        if let Some(p) = &self.pop {
            all.push(Piece::of(p, self.pop_at, settle(self.pop_seen)));
        }
        if let Some((t, at)) = &self.tip {
            all.push(Piece::of(t, *at, 1.0));
        }
        Some(merge(&all))
    }

    /// Whether the pointer is on something that does something.
    pub fn clicks(&self, cfg: &Cfg) -> bool {
        match self.over.map(|o| o.1) {
            None | Some(Hot::Panel | Hot::Move | Hot::Card | Hot::Side(_) | Hot::Standing | Hot::Gold | Hot::Average(_) | Hot::Places | Hot::Ban(..) | Hot::Season(_) | Hot::Liked(..) | Hot::Played(_) | Hot::Each(_)) => false,
            Some(Hot::Head(_)) => cfg.board.sorting,
            Some(Hot::Row(k) | Hot::Face(k) | Hot::Name(k) | Hot::Met(k) | Hot::Party(k) | Hot::Slot(k) | Hot::Sign(k) | Hot::Reversed(k) | Hot::Cell(k, ..)) if page::leads(cfg, self.within) => {
                cfg.board.details && self.view_row(k).is_some_and(|(team, r)| known::opens(cfg, r, team))
            }
            Some(Hot::Round(n)) => cfg.board.review && self.sheet.as_ref().is_some_and(|s| crate::fights::has_round(&s.id, n as u32)),
            Some(_) => true,
        }
    }
}

/// Dev aid: everything about the board as `look` asks for it, one word each: "c" the careers,
/// "m" the open list of playlists, "h3" the operators of the third player pointed at (the other
/// team's from 5 on), "d3" the details of that one, "s4" sorted by the fourth heading (twice for
/// the other way), "r2" that round pointed at, "a1" an average, "b0" a ban, "t0" a cell of the
/// first row, "compact", "contrast", "streamer", "ot" and "w1280x720" a screen. "none" is with no
/// match on, "off" with nothing to see one by. "speed" tells how long the rest takes once the
/// first is drawn: all of it anew, with another row pointed at, and what the window is handed.
pub fn save(look: &str, high: f32, to: &std::path::Path) -> String {
    let words: Vec<&str> = look.split([',', ' ']).collect();
    let after = |c: &str| words.iter().find_map(|w| w.strip_prefix(c)?.parse::<usize>().ok());
    let mut cfg = (*crate::siege::now()).clone();
    cfg.looks.contrast |= words.contains(&"contrast");
    cfg.board.compact |= words.contains(&"compact");
    cfg.hide = Hide { streamer: words.contains(&"streamer"), ..cfg.hide.clone() };
    cfg.board.party_lit |= words.contains(&"party");
    cfg.board.best |= words.contains(&"best");
    let cfg = Arc::new(cfg);
    let wide = words.iter().find_map(|w| w.strip_prefix('w')?.split_once('x')).and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])).unwrap_or([(high * 16.0 / 9.0) as i32, high as i32]);
    let screen = Screen { area: [0, 0, wide[0], wide[1]], main: true, ..Default::default() };
    let w = if words.contains(&"page") { Where { unit: 1.0, area: screen.area, screen: None, room: Some((wide, 0.0)) } } else { Where { unit: spot::unit(&cfg, &screen), area: screen.area, screen: Some(screen), room: None } };
    let now = Instant::now();
    let mut s = State::new(words.contains(&"page"));
    s.begin(&cfg);
    s.career = words.contains(&"c");
    s.list = words.contains(&"m");
    // What is said in place of a match: that there is none, or what it takes to see one.
    if words.contains(&"none") || words.contains(&"off") {
        s.match_is(false);
        crate::siege::pace::set_without(words.contains(&"off"));
    }
    // Without looking anybody up: that is for "w", see `board::try_out`.
    s.take(&cfg);
    s.career = words.contains(&"c");
    if words.contains(&"signs") {
        here::set(s.sheet.iter().flat_map(|s| &s.teams).flat_map(|t| &t.rows).step_by(3).map(|r| r.id.clone()).collect());
    }
    for n in words.iter().filter_map(|w| w.strip_prefix('x')?.parse::<usize>().ok()) {
        if let Some(r) = s.sheet.as_mut().and_then(|s| if s.game == Game::Alone { s.teams[1].rows.get_mut(n) } else { s.teams[(n > 4) as usize].rows.get_mut(n % 5) }) {
            r.dead = true;
        }
    }
    let began = Instant::now();
    s.draw(&cfg, &w, true, 1.0, now, false);
    let mut took = format!("{:.0?}", began.elapsed());
    if words.contains(&"speed") {
        let rows: Vec<Hot> = s.main.iter().flat_map(|m| &m.hots).map(|h| h.1).filter(|h| matches!(h, Hot::Row(_))).collect();
        let mut best = |what: &str, act: &mut dyn FnMut(&mut State, usize)| {
            let fastest = (0..7).map(|n| {
                let began = Instant::now();
                act(&mut s, n);
                began.elapsed()
            });
            took += &format!(", {what} {:.1?}", fastest.min().unwrap_or_default());
        };
        best("again", &mut |s, _| {
            s.main_of = None;
            s.draw(&cfg, &w, true, 0.0, now, false);
        });
        best("pointed", &mut |s, n| {
            s.over = rows.get(n % rows.len().max(1)).map(|h| (On::Main, *h));
            s.draw(&cfg, &w, true, 0.0, now, false);
        });
        best("handed over", &mut |s, _| {
            std::hint::black_box(s.picture());
        });
        s.over = None;
    }
    for n in words.iter().filter_map(|w| w.strip_prefix('s')?.parse::<usize>().ok()) {
        if let Some(p) = columns::places(&cfg, s.career, 1076.0, false).get(n) {
            s.sort_by(&cfg, p.what);
        }
        s.arrange(&cfg);
    }
    let who = |s: &State, n: usize| s.sheet.as_ref().and_then(|t| if t.game == Game::Alone { t.teams[1].rows.get(n) } else { t.teams[(n > 4) as usize].rows.get(n % 5) }).map(|r| r.key());
    if let Some(k) = after("h").and_then(|n| who(&s, n)) {
        s.hover.show(k, false, now);
    }
    if let Some(k) = after("d").and_then(|n| who(&s, n)) {
        s.open = Some(k);
    }
    let later = |n: u64| now + Duration::from_millis(400 * n);
    for n in 1..5 {
        s.over = after("r").map(Hot::Round).or(after("a").map(Hot::Average)).or(after("b").map(|n| Hot::Ban(n / 3, n % 3))).map(|h| (On::Main, h));
        if let (Some(n), Some(m)) = (after("t"), &s.main) {
            let first = who(&s, 1);
            s.over = m.hots.iter().map(|h| h.1).filter(|h| matches!(h, Hot::Cell(k, ..) | Hot::Met(k) if Some(*k) == first)).nth(n).map(|h| (On::Main, h));
        }
        if let (Some(n), Some(c)) = (after("k"), &s.card) {
            s.over = c.hots.get(n).map(|h| (On::Card, h.1));
        }
        s.draw(&cfg, &w, true, 1.0, later(n), false);
    }
    let Some(p) = s.picture() else { return "nothing to draw".into() };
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
    image::save_buffer(to, &dots, p.size[0] as u32, p.size[1] as u32, image::ColorType::Rgba8).map_or_else(|e| e.to_string(), |_| format!("{:?} at {:?}, {took}", p.size, p.at))
}

#[cfg(test)]
mod tests {
    use super::super::known::Career;
    use super::*;
    use crate::board::{Line, Past};

    struct Try {
        state: State,
        cfg: Arc<Cfg>,
        w: Where,
        now: Instant,
        mouse: [i32; 2],
        held: bool,
    }

    /// A match of five against five after `rounds` rounds, in the window's own store.
    fn play(id: &str, rounds: u32, score: impl Fn(u32) -> u32) {
        let names = ["Nordwind", "Birch", "Rowan", "Vesper", "Talon", "Rook1", "Pawn2", "Kestrel", "Juniper", "Marlow"];
        for number in 0..rounds {
            let line = |n: usize| Line { id: format!("{n:08}-0000-4000-8000-00000000000{n}"), name: names[n].into(), team: n / 5, you: n == 0, operator: if n < 5 { "ASH" } else { "DOC" }.into(), sums: [score(n as u32), n as u32, 1, 0], kills: 1, dealt: 90, ..Default::default() };
            let past = Past { id: id.into(), number, map: "Villa".into(), kind: "Ranked".into(), mode: "Bomb".into(), rounds: [6, 3], score: Some([number + 1, 0]), won: Some(0), attack: Some((number / 3) as usize % 2), lines: (0..10).map(line).collect(), ..Default::default() };
            with(|s| s.take(past, Some(Duration::ZERO)));
        }
    }

    impl Try {
        fn new(id: &str, change: impl Fn(&mut Cfg)) -> Try {
            with(|s| *s = Default::default());
            play(id, 3, |n| 1000 - 10 * n);
            let mut cfg = Cfg::default();
            cfg.looks.motion = false;
            change(&mut cfg);
            // Small, which is quicker to draw.
            let screen = Screen { area: [0, 0, 960, 540], main: true, ..Default::default() };
            let mut t = Try { state: State::new(false), cfg: Arc::new(cfg), w: Where { area: screen.area, unit: 0.5, screen: Some(screen), room: None }, now: Instant::now(), mouse: [5, 5], held: false };
            t.state.begin(&t.cfg);
            t.state.turn(false);
            t.look(0, false);
            t
        }

        /// One look, so many milliseconds later.
        fn look(&mut self, ms: u64, press: bool) -> Step {
            self.now += Duration::from_millis(ms);
            let at = (self.mouse[0], self.mouse[1]);
            let mouse = Mouse { at: Some(at), pressed: press.then_some(at), held: press || self.held, wheel: 0 };
            // Without looking anybody up.
            self.state.asked = Some(self.now + Duration::from_secs(60));
            self.state.gather(&self.cfg, self.now);
            self.state.point(&self.cfg, &self.w, &mouse, self.mouse, true, self.now);
            self.state.gather(&self.cfg, self.now);
            self.state.draw(&self.cfg, &self.w, true, ms as f32 / 1000.0, self.now, false)
        }

        fn set(&mut self, change: impl Fn(&mut Cfg)) {
            change(Arc::make_mut(&mut self.cfg));
        }

        fn to(&mut self, h: impl Fn(&Hot) -> bool) -> &mut Self {
            let a = self.state.main.as_ref().unwrap().place(h).expect("there is such a place");
            self.mouse = [self.state.main_at[0] + (a[0] + a[2]) / 2, self.state.main_at[1] + (a[1] + a[3]) / 2];
            self
        }

        fn click(&mut self, h: impl Fn(&Hot) -> bool) {
            self.to(h).look(16, true);
            self.look(16, false);
        }

        fn names(&self, team: usize) -> Vec<String> {
            self.state.sheet().unwrap().teams[team].rows.iter().map(|r| r.name.clone()).collect()
        }

        fn key(&self, team: usize, n: usize) -> u64 {
            self.state.sheet().unwrap().teams[team].rows[n].key()
        }
    }

    #[test]
    fn a_free_for_all_opens_on_its_list_and_goes_by_kills() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("alone", |c| (c.board.tab, c.board.you_top, c.app.on) = (BoardTab::Career, true, false));
        let usual = (t.state.size().unwrap(), t.state.career);
        with(|s| s.posed = Some(sample::sheet(sample::Stand::Alone)));
        with(|s| s.turn += 1);
        // It comes up on the kills, whatever page the scoreboard opens on otherwise.
        t.state.begin(&t.cfg);
        t.look(16, false);
        t.look(16, false);
        assert!(!t.state.career && usual.1 == false);
        let places = |t: &Try| t.state.sheet().unwrap().teams[1].rows.iter().map(|r| r.place).collect::<Vec<_>>();
        let kills: Vec<u32> = t.state.sheet().unwrap().teams[1].rows.iter().map(|r| r.sums[1]).collect();
        assert!(places(&t) == (1..=10).collect::<Vec<_>>() && kills.is_sorted_by(|a, b| a >= b) && t.names(1)[2] == "Nordwind");
        // The list takes up less room than two teams with their rounds between them.
        let size = t.state.size().unwrap();
        assert!(size[1] < usual.0[1] && size[0] <= usual.0[0]);
        assert!(t.state.main.as_ref().unwrap().hots.iter().all(|h| !matches!(h.1, Hot::Side(_) | Hot::Round(_) | Hot::Standing | Hot::Average(_) | Hot::Ban(..))));
        // Another order can be looked at; everybody keeps their place, and the third press ends it.
        t.click(|h| *h == Hot::Head(Col::Deaths));
        t.mouse = [5, 5];
        t.look(16, false);
        assert!(places(&t) != (1..=10).collect::<Vec<_>>() && t.state.sheet().unwrap().teams[1].rows[0].sums[2] == 17);
        t.click(|h| *h == Hot::Head(Col::Deaths));
        t.click(|h| *h == Hot::Head(Col::Deaths));
        t.mouse = [5, 5];
        t.look(16, false);
        assert_eq!(places(&t), (1..=10).collect::<Vec<_>>());
        // The place belongs to the row: what opens for it leaves the row to be seen.
        let (first, last) = (t.key(1, 0), t.key(1, 9));
        for (key, below) in [(first, true), (last, false)] {
            t.state.open = Some(key);
            t.look(16, false);
            t.look(400, false);
            let row = placed(t.state.main_at, t.state.main.as_ref().unwrap().place(|h| *h == Hot::Row(key)).unwrap());
            let card = placed(t.state.card_at, t.state.card.as_ref().unwrap().panel);
            assert!(if below { card[1] >= row[3] } else { card[3] <= row[1] }, "{card:?} {row:?}");
        }
        // The next match with teams is as it always was.
        with(|s| *s = Default::default());
        play("after", 3, |n| 1000 - 10 * n);
        t.state.begin(&t.cfg);
        t.look(16, false);
        t.state.begin(&t.cfg);
        t.look(16, false);
        assert!(t.state.career && t.state.sheet().unwrap().teams[0].rows.len() == 5);
    }

    #[test]
    fn a_heading_sorts_down_then_up_then_not_at_all() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("sorts", |_| {});
        let first = t.names(0);
        assert_eq!(first, ["Nordwind", "Birch", "Rowan", "Vesper", "Talon"]);
        t.click(|h| *h == Hot::Head(Col::Kda));
        assert_eq!((t.names(0)[0].as_str(), t.names(1)[0].as_str()), ("Talon", "Marlow"));
        t.click(|h| *h == Hot::Head(Col::Kda));
        assert_eq!((t.names(0)[0].as_str(), t.names(1)[0].as_str()), ("Nordwind", "Rook1"));
        t.click(|h| *h == Hot::Head(Col::Kda));
        assert_eq!((t.names(0), t.state.sort[1]), (first, None));
        // A name starts with A, and the careers are sorted on their own.
        t.click(|h| *h == Hot::Head(Col::Name));
        assert_eq!(t.names(0)[0], "Birch");
        t.click(|h| *h == Hot::Tab(true));
        assert!(t.state.career && t.state.sort[0].is_none() && t.names(0)[0] == "Nordwind");
        // Turned off, a heading does nothing.
        let mut t = Try::new("sorts", |c| c.board.sorting = false);
        t.click(|h| *h == Hot::Head(Col::Kda));
        assert_eq!(t.names(0)[0], "Nordwind");
    }

    #[test]
    fn rows_stay_where_they_are_under_the_pointer() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("still", |_| {});
        let k = t.key(0, 1);
        t.to(move |h| *h == Hot::Row(k)).look(16, false);
        // The next round turns the order round, which waits until the pointer has gone.
        play("still", 4, |n| 100 + 10 * n);
        t.look(16, false);
        assert_eq!((t.names(0)[0].as_str(), t.state.sheet().unwrap().teams[0].rows[0].sums[0]), ("Nordwind", 100));
        t.mouse = [5, 5];
        t.look(16, false);
        t.look(16, false);
        assert_eq!(t.names(0)[0], "Talon");
    }

    #[test]
    fn it_is_drawn_before_anybody_asks_for_it() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("ready", |_| {});
        let ready = |t: &mut Try| {
            let (cfg, now) = (t.cfg.clone(), t.now);
            t.state.ready(&cfg, &t.w, true, now);
        };
        let comes = |t: &mut Try| {
            t.state.begin(&t.cfg);
            t.state.is_ready(&t.cfg, &t.w)
        };
        // It has been up, and something on it was pointed at: that is no picture to begin with.
        t.to(|h| matches!(h, Hot::Row(_))).look(16, false);
        t.mouse = [5, 5];
        assert!(!comes(&mut t));
        ready(&mut t);
        assert!(comes(&mut t));
        let before = t.state.picture().unwrap().dots;
        // As its key is pressed that is what is there, and nothing has to be drawn for it.
        assert!(!t.look(16, false).new);
        assert_eq!(t.state.picture().unwrap().dots, before);
        // The match goes on: until it was drawn again the picture is a round behind, and still the
        // one to begin with. The next look has it.
        play("ready", 4, |n| 2000 - 10 * n);
        assert!(comes(&mut t));
        assert!(t.look(16, false).new && t.state.sheet().unwrap().teams[0].score == 4);
        ready(&mut t);
        assert!(comes(&mut t) && !t.look(16, false).new);
        // Nobody was looked up for any of it.
        t.state.asked = None;
        ready(&mut t);
        assert!(t.state.asked.is_none());
        // Of another match, on another screen, on the other page or with no match on it is none.
        t.w.area = [0, 0, 961, 540];
        assert!(!comes(&mut t));
        t.w.area = [0, 0, 960, 540];
        assert!(comes(&mut t));
        t.state.match_is(false);
        assert!(!comes(&mut t));
        t.state.match_is(true);
        t.state.turn(!t.state.career);
        assert!(!t.state.is_ready(&t.cfg, &t.w));
        t.state.turn(!t.state.career);
        assert!(t.state.is_ready(&t.cfg, &t.w));
        t.set(|c| c.board.compact = true);
        assert!(!comes(&mut t));
        with(|s| *s = Default::default());
        play("another", 1, |n| n);
        ready(&mut t);
        with(|s| *s = Default::default());
        play("ready", 1, |n| n);
        assert!(!comes(&mut t));
    }

    #[test]
    fn who_left_has_the_games_sign_for_it_and_still_their_operators() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("left", |_| {});
        // How much colour there is at somebody's picture, and how light the lightest of it is.
        let seen = |t: &Try, k: u64| {
            let m = t.state.main.as_ref().unwrap();
            let [l, top, r, b] = m.place(|h| *h == Hot::Face(k)).unwrap();
            let dots = (top..b).flat_map(|y| (l..r).map(move |x| (x, y))).map(|(x, y)| &m.dots[((y * m.w + x) * 4) as usize..][..3]);
            let far = |d: &[u8]| d.iter().max().unwrap() - d.iter().min().unwrap();
            dots.fold((0, 0), |a, d| (a.0.max(far(d)), a.1.max(d[1])))
        };
        let k = t.key(0, 1);
        assert_eq!(t.names(0)[1], "Birch");
        assert!(seen(&t, k).0 > 90);
        // The next round is played without them.
        with(|s| {
            let mut next = s.rounds[2].clone();
            (next.number, next.score) = (3, Some([4, 0]));
            next.lines.retain(|l| l.name != "Birch");
            s.take(next, Some(Duration::ZERO));
        });
        t.look(16, false);
        assert_eq!((t.names(0).last().unwrap().as_str(), t.key(0, 4) == k), ("Birch", true));
        let (colour, light) = seen(&t, k);
        assert!(colour < 30 && light > 110, "{colour} {light}");
        // Whatever stands there otherwise.
        t.set(|c| c.board.ops = false);
        t.look(16, false);
        assert_eq!(seen(&t, k), (colour, light));
        // Pointed at, it opens what they played.
        t.to(move |h| *h == Hot::Face(k)).look(16, false);
        t.look(200, false);
        assert_eq!(t.state.hover.open().map(|o| o.what), Some(k));
        let r = t.state.sheet().unwrap().teams[0].rows[4].clone();
        assert!(t.state.pop.is_some() && r.gone && r.played.iter().map(|p| p.rounds).sum::<u32>() == 3);
    }

    #[test]
    fn reverse_friendly_fire_has_the_games_sign_after_the_name() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("reversed", |_| {});
        let has = |t: &Try, k: u64| t.state.main.as_ref().unwrap().place(|h| *h == Hot::Reversed(k));
        let (a, b, c) = (t.key(0, 1), t.key(1, 0), t.key(0, 2));
        assert!([a, b, c].iter().all(|k| has(&t, *k).is_none()));
        // On either team, once a round has ended with it.
        with(|s| {
            let mut next = s.rounds[2].clone();
            (next.number, next.score) = (3, Some([4, 0]));
            next.lines.iter_mut().for_each(|l| l.reversed = Some([["Birch", "Rook1"].contains(&l.name.as_str()); 2]));
            // A name that would fill the column by itself.
            next.lines.iter_mut().filter(|l| l.name == "Rook1").for_each(|l| l.name = "W".repeat(40));
            s.take(next, Some(Duration::ZERO));
        });
        t.look(16, false);
        assert!(has(&t, a).is_some() && has(&t, b).is_some() && has(&t, c).is_none());
        let m = t.state.main.as_ref().unwrap();
        for k in [a, b] {
            let ([l, top, r, low], name) = (has(&t, k).unwrap(), m.place(|h| *h == Hot::Name(k)).unwrap());
            assert!(l >= name[2] - 2 && top >= 0 && low > top, "{name:?}");
            assert!(m.hots.iter().all(|h| !matches!(h.1, Hot::Cell(o, ..) if o == k) || h.0[0] >= r), "it stays in its column");
            // In red.
            let red = (top..low).flat_map(|y| (l..r).map(move |x| (x, y))).map(|(x, y)| &m.dots[((y * m.w + x) * 4) as usize..][..3]).map(|d| d[2] as i32 - d[1] as i32).max();
            assert!(red > Some(110), "{red:?}");
        }
        // Pointed at, it says what it is.
        t.to(move |h| *h == Hot::Reversed(a)).look(16, false);
        t.look(900, false);
        assert!(t.state.tip.is_some() && t.state.over.map(|o| o.1) == Some(Hot::Reversed(a)));
    }

    #[test]
    fn a_players_operators_open_by_pointing_and_follow_the_pointer() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("points", |_| {});
        let (a, b, c) = (t.key(0, 0), t.key(0, 1), t.key(1, 2));
        t.to(move |h| *h == Hot::Face(a)).look(16, false);
        t.look(60, false);
        assert!(t.state.hover.open().is_none() && t.state.pop.is_none());
        t.look(80, false);
        assert_eq!(t.state.hover.open().map(|o| o.what), Some(a));
        assert!(t.state.pop.is_some());
        // The next one down, and one of the other team; on both pages.
        t.to(move |h| *h == Hot::Face(b)).look(16, false);
        t.look(200, false);
        assert_eq!(t.state.hover.open().map(|o| o.what), Some(b));
        t.click(|h| *h == Hot::Tab(true));
        t.to(move |h| *h == Hot::Face(c)).look(16, false);
        t.look(200, false);
        assert_eq!(t.state.hover.open().map(|o| o.what), Some(c));
        // Looked at again and again, nothing is drawn anew.
        t.look(16, false);
        assert!((0..5).all(|_| !t.look(16, false).new));
        // Where there is no overlay to open their profile in, a click keeps it, and the pointer
        // may go.
        t.set(|c| c.app.on = false);
        t.click(move |h| *h == Hot::Face(c));
        t.mouse = [5, 5];
        t.look(900, false);
        assert!(t.state.pinned() && t.state.hover.open().is_some());
        t.to(|h| *h == Hot::Panel || *h == Hot::Standing).look(16, true);
        t.look(16, false);
        t.look(400, false);
        assert!(t.state.hover.open().is_none() && t.state.pop.is_none());
    }

    #[test]
    fn a_click_on_a_player_opens_their_profile_and_no_card() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("profile", |_| {});
        let k = t.key(1, 2);
        // As with the scoreboard's key held and the mouse on it.
        let c = crate::siege::now();
        assert!(c.app.on && c.general.on, "the settings to begin with");
        let begin = || {
            show::with(|s| *s = Default::default());
            show::with(|s| {
                s.set_front(&c, show::Front::Game, false);
                s.board_key(&c, true, Instant::now());
            });
            assert!(show::up().board && show::went().is_none());
        };
        // Wherever on them: the operator, the name, a figure or the row itself.
        for n in 0..4 {
            begin();
            t.click(move |h| match n {
                0 => *h == Hot::Face(k),
                1 => *h == Hot::Name(k),
                2 => matches!(h, Hot::Cell(p, ..) if *p == k),
                _ => *h == Hot::Row(k),
            });
            let to = show::went().expect("a page to go to");
            assert_eq!((to.name.as_str(), to.about, to.id.as_str()), ("Kestrel", About::Profile, "00000007-0000-4000-8000-000000000007"));
            // The overlay is up, the scoreboard has gone, and nothing little is open on it.
            assert!(show::up().app && !show::up().board);
            assert!(t.state.open.is_none() && t.state.card.is_none() && !t.state.pinned(), "{n}");
        }
        // Whoever hides their name has no profile to open, nor has anybody while names are hidden.
        begin();
        let hide = |t: &mut Try, on: bool| t.state.sheet.as_mut().unwrap().teams[1].rows[2].hidden = on;
        hide(&mut t, true);
        t.state.press(&t.cfg.clone(), Hot::Row(k), [0, 0], t.now);
        assert!(show::went().is_none() && show::up().board && t.state.open.is_none());
        hide(&mut t, false);
        t.set(|c| c.hide.streamer = true);
        t.state.press(&t.cfg.clone(), Hot::Row(k), [0, 0], t.now);
        assert!(show::went().is_none());
        t.set(|c| (c.hide.streamer, c.board.details) = (false, false));
        t.state.press(&t.cfg.clone(), Hot::Row(k), [0, 0], t.now);
        assert!(show::went().is_none());
        // On the page of the live match it is that window which turns to them.
        t.set(|c| (c.board.details, c.app.on) = (true, false));
        t.state.within = true;
        t.state.press(&t.cfg.clone(), Hot::Row(k), [0, 0], t.now);
        assert!(matches!(t.state.wants.take(), Some(Want::Go(to)) if to.name == "Kestrel" && to.about == About::Profile));
        assert!(show::went().is_none() && t.state.open.is_none());
        show::with(|s| *s = Default::default());
    }

    #[test]
    fn without_the_overlay_a_row_opens_the_details_beside_which_it_can_still_be_seen() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("opens", |c| c.app.on = false);
        for team in [0, 1] {
            for n in [0, 4] {
                let k = t.key(team, n);
                t.click(move |h| *h == Hot::Row(k));
                assert_eq!(t.state.open, Some(k));
                let card = placed(t.state.card_at, t.state.card.as_ref().unwrap().panel);
                let row = placed(t.state.main_at, t.state.main.as_ref().unwrap().place(move |h| *h == Hot::Row(k)).unwrap());
                assert!(card[3] <= row[1] + 1 || card[1] >= row[3] - 1, "{card:?} {row:?}");
                assert!(card[0] >= 0 && card[1] >= 0 && card[2] <= 960 && card[3] <= 540, "{card:?}");
                // The same row again closes them.
                t.click(move |h| *h == Hot::Row(k));
                assert!(t.state.open.is_none() && t.state.card.is_none());
            }
        }
        // Pinned, a click beside them leaves them be.
        let k = t.key(0, 2);
        t.click(move |h| *h == Hot::Row(k));
        t.state.pinned = true;
        t.click(|h| *h == Hot::Standing);
        assert_eq!(t.state.open, Some(k));
        // With the overlay turned on a click leads there, and what is still open goes.
        t.set(|c| c.app.on = true);
        t.look(16, false);
        assert!(t.state.open.is_none());
        t.set(|c| c.app.on = false);
        t.click(move |h| *h == Hot::Row(k));
        assert_eq!(t.state.open, Some(k));
        // And with another match they go.
        play("another", 1, |n| n);
        t.look(16, false);
        assert!(t.state.open.is_none());
    }

    #[test]
    fn the_playlist_changes_the_careers_and_nothing_else() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("lists", |_| {});
        t.click(|h| *h == Hot::Menu);
        assert!(t.state.list);
        t.click(|h| *h == Hot::Choice(Playlist::Unranked.place()));
        assert!(!t.state.list && t.state.playlist(&t.cfg, t.state.sheet().unwrap()) == Playlist::Unranked);
        assert_eq!(t.state.of.as_ref().unwrap().1, known::index(Playlist::Unranked, ""));
        let s = t.state.sheet().unwrap();
        assert_eq!((s.kind.as_str(), s.teams[0].score, s.teams[0].rows[0].sums[0]), ("Ranked", 3, 1000));
        // A click beside the open list only closes it.
        t.click(|h| *h == Hot::Menu);
        t.look(16, false);
        let (l, u) = (t.w.area[2] / 2, t.w.area[3] - 100);
        t.mouse = [l, u];
        t.look(16, true);
        t.look(16, false);
        assert!(!t.state.list && t.state.open.is_none());
    }

    #[test]
    fn it_fits_every_screen() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("fits", |_| {});
        for area in [[0, 0, 1280, 720], [0, 0, 1366, 768], [0, 0, 1920, 1200], [-3440, 0, 0, 1440], [1920, -400, 3000, 1520]] {
            let screen = Screen { area, main: false, ..Default::default() };
            t.w = Where { area, unit: spot::unit(&t.cfg, &screen), screen: Some(screen), room: None };
            for career in [true, false] {
                t.state.turn(career);
                t.look(16, false);
                let m = t.state.main.as_ref().unwrap();
                let p = placed(t.state.main_at, m.panel);
                assert!(p[0] >= area[0] && p[1] >= area[1] && p[2] <= area[2] && p[3] <= area[3], "{area:?} {p:?}");
                // In the middle, as it is to begin with.
                assert!(((p[0] + p[2]) - (area[0] + area[2])).abs() <= 2 && ((p[1] + p[3]) - (area[1] + area[3])).abs() <= 2, "{area:?} {p:?}");
            }
        }
    }

    #[test]
    fn on_a_page_it_fills_the_room_there_is() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("fills", |_| {});
        t.state.within = true;
        let mut before: Option<(i32, i32)> = None;
        // From the smallest window there is to one over all of a large screen, wide or high.
        for (room, unit) in [([960, 470], 1.0), ([1240, 640], 1.0), ([1420, 745], 1.0), ([2200, 760], 1.0), ([1100, 1300], 1.0), ([1900, 940], 1.25), ([3840, 2000], 1.5)] {
            t.w = Where { area: [0, 0, room[0], room[1]], unit, screen: None, room: Some((room, 12.0)) };
            for career in [true, false] {
                t.state.turn(career);
                t.state.main_of = None;
                t.look(16, false);
                let m = t.state.main.as_ref().unwrap();
                assert_eq!((m.panel, t.state.main_at), ([0, 0, room[0], room[1]], [0, 0]), "{room:?}");
                // The rows take up the height and the columns the width, whatever the window.
                let rows: Vec<Area> = (0..10).map(|n| m.place(|h| *h == Hot::Row(t.key(n / 5, n % 5))).unwrap()).collect();
                assert!(rows.iter().all(|r| r[2] == rows[0][2] && r[3] - r[1] >= 22) && rows[0][2] > room[0] * 9 / 10, "{room:?} {rows:?}");
                let last = m.hots.iter().filter(|h| matches!(h.1, Hot::Head(_))).map(|h| h.0[2]).max().unwrap();
                assert!((last - rows[0][2]).abs() <= 1, "{room:?} {last} {rows:?}");
                if room == [1240, 640] {
                    before = Some((rows[0][2], rows[0][3] - rows[0][1]));
                } else if room == [2200, 760] && !career {
                    // A wider window makes it wider and no larger than the height allows.
                    let (wide, high) = before.unwrap();
                    assert!(rows[0][2] > wide + 900 && rows[0][3] - rows[0][1] < high * 2);
                }
            }
        }
    }

    #[test]
    fn whoever_dies_is_crossed_out_in_red_until_the_next_round() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        // How many red dots there are on a player's operator, and on their name.
        let red = |t: &Try, team: usize, n: usize| {
            let (k, m) = (t.key(team, n), t.state.main.as_ref().unwrap());
            [Hot::Face(k), Hot::Name(k)].map(|h| {
                let a = m.place(|o| *o == h).unwrap();
                let dots = (a[1]..a[3]).flat_map(|y| (a[0]..a[2]).map(move |x| ((y * m.w + x) * 4) as usize));
                dots.filter(|&d| m.dots[d + 2] > 150 && m.dots[d + 1] < 90 && m.dots[d] < 90).count()
            })
        };
        let dies = |t: &mut Try, team: usize, n: usize, dead: bool| t.state.sheet.as_mut().unwrap().teams[team].rows[n].dead = dead;
        for shown in [true, false] {
            for career in [true, false] {
                let mut t = Try::new("dies", |c| c.board.fallen = shown);
                t.state.turn(career);
                t.look(16, false);
                let before = [red(&t, 0, 2), red(&t, 1, 3)];
                dies(&mut t, 0, 2, true);
                dies(&mut t, 1, 3, true);
                t.state.main_of = None;
                t.look(16, false);
                for (now, was) in [red(&t, 0, 2), red(&t, 1, 3)].iter().zip(before) {
                    assert_eq!((now[0] > was[0] + 20, now[1] > was[1] + 10), (shown, shown), "{now:?} {was:?}");
                }
                assert_eq!(red(&t, 0, 1)[1], 0);
            }
        }
    }

    #[test]
    fn without_a_match_there_is_only_a_word_about_that() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut t = Try::new("no-match", |_| {});
        t.look(16, false);
        let full = size(t.state.main.as_ref().unwrap().panel);
        // It says once that the match is gone.
        assert!(t.state.match_is(false) && !t.state.match_is(false));
        t.state.sheet = None;
        t.look(16, false);
        let m = t.state.main.as_ref().unwrap();
        let small = size(m.panel);
        assert!(small[0] < full[0] / 3 && small[1] < full[1] / 6 && m.hots.is_empty(), "{small:?} {full:?}");
        // One that is on, and has nothing to show yet, says something else.
        let dots = m.dots.clone();
        assert!(!t.state.match_is(true));
        t.look(16, false);
        assert!(t.state.main.as_ref().unwrap().dots != dots);
        // Where Siege keeps nothing to see one by, it says what to do about it.
        t.state.match_is(false);
        crate::siege::pace::set_without(true);
        t.look(16, false);
        crate::siege::pace::set_without(false);
        let m = t.state.main.as_ref().unwrap();
        assert!(m.dots != dots && size(m.panel)[0] > small[0]);
    }

    #[test]
    fn a_rank_that_isnt_known_is_no_rank() {
        let row = crate::board::Row { career: Some(Career::default()), ..Default::default() };
        let cfg = Cfg::default();
        assert_eq!(columns::figure(&cfg, Col::Max, &row), columns::Figure::Unranked("v7-unranked"));
        assert_eq!(columns::figure(&cfg, Col::Max, &crate::board::Row::default()), columns::Figure::Unknown);
    }
}
