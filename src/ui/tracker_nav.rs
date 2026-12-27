//! Getting about the tracker: where somebody can be in it, the way back and forward again, and
//! how far down each page was scrolled.
//!
//! The page keeps where it is in plain fields (which tab, whose page, what is chosen on it).
//! Once a frame [`Nav::note`] is told where that is, so every way of getting somewhere ends up in
//! the history by itself. [`Ui::go`] is the one way to send the page somewhere from outside.

use super::theme::{lerp_color, pal};
use super::tracker_look::*;
use super::tracker_page::{Board, Detail, Here, Part, Tab, Ui};
use crate::model::{Config, Player};
use crate::tracker;
use eframe::egui::{self, vec2, Key, Modifiers, PointerButton, Rect, Rounding, Sense, Stroke};

/// Somewhere to be in the tracker. What is chosen there (a season, a playlist) goes with it in
/// the history, but doesn't make it another place.
#[derive(Clone, Debug)]
pub(super) enum Place {
    /// The home, on one of its tabs.
    Home(Part),
    Board,
    /// A player's page, on one of its tabs: your own when it is you.
    Profile { who: Player, part: Part },
    /// One match, one operator or one map of a player's.
    Match { who: Player, id: String },
    Operator { who: Player, slug: String },
    Map { who: Player, slug: String },
    /// Somebody a player has met.
    Encounter { who: Player, with: Player },
    Versus(Player, Player),
    /// The match being played.
    Live,
    /// The Siege section's settings.
    Settings,
}

impl Place {
    /// A player's page, on the tab it opens on.
    pub fn page_of(who: Player) -> Place {
        Place::Profile { who, part: Part::opening() }
    }

    /// Whether two are the same place. A player is the same one under a new name.
    pub fn is(&self, other: &Place) -> bool {
        use Place::*;
        match (self, other) {
            (Home(a), Home(b)) => a == b,
            (Board, Board) | (Live, Live) | (Settings, Settings) => true,
            (Profile { who: a, part: x }, Profile { who: b, part: y }) => a.is(b) && x == y,
            (Match { who: a, id: x }, Match { who: b, id: y }) => a.is(b) && x == y,
            (Operator { who: a, slug: x }, Operator { who: b, slug: y }) | (Map { who: a, slug: x }, Map { who: b, slug: y }) => a.is(b) && x == y,
            (Encounter { who: a, with: x }, Encounter { who: b, with: y }) | (Versus(a, x), Versus(b, y)) => a.is(b) && x.is(y),
            _ => false,
        }
    }
}

/// A place that was visited, as it was left.
#[derive(Clone, Debug)]
struct Stop {
    place: Place,
    here: Here,
    board: Board,
    scroll: f32,
}

/// The most places kept to go back to.
const MOST: usize = 60;
/// How long a page that was just refreshed is left alone, in seconds. stats.cc has nothing new
/// sooner than that.
pub(super) const COOL: f64 = 60.0;

/// Where the page has been.
#[derive(Default)]
pub(super) struct Nav {
    stops: Vec<Stop>,
    at: usize,
    /// How far down the page still has to be scrolled, once there is that much of it.
    want: Option<f32>,
    /// What the page being shown asked stats.cc for.
    pub asked: Vec<String>,
    /// The places refreshed lately, and when.
    cooling: Vec<(Place, f64)>,
}

impl Nav {
    /// Told every frame where the page is and what is chosen there.
    pub fn note(&mut self, place: Place, here: &Here, board: &Board) {
        if let Some(now) = self.stops.get_mut(self.at).filter(|s| s.place.is(&place)) {
            (now.place, now.here, now.board) = (place, here.clone(), board.clone());
            return;
        }
        // Somewhere new: what was ahead is no longer the way forward.
        self.stops.truncate(self.at + 1);
        self.stops.push(Stop { place, here: here.clone(), board: board.clone(), scroll: 0.0 });
        let over = self.stops.len().saturating_sub(MOST);
        self.stops.drain(..over);
        self.at = self.stops.len() - 1;
        self.want = Some(0.0);
    }

    pub fn can_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.stops.len()
    }

    /// The window it is of goes away: what isn't to be there the next time is forgotten.
    pub fn leave(&mut self, history: bool, scroll: bool) {
        if !history {
            let now = self.stops.drain(..).nth(self.at);
            (self.stops, self.at) = (now.into_iter().collect(), 0);
        }
        if !scroll {
            self.stops.iter_mut().for_each(|s| s.scroll = 0.0);
        }
        self.want = self.stops.get(self.at).map(|s| s.scroll);
    }

    /// Moves one place back or forward, and says how it was left.
    fn step(&mut self, forward: bool) -> Option<Stop> {
        if !(if forward { self.can_forward() } else { self.can_back() }) {
            return None;
        }
        self.at = if forward { self.at + 1 } else { self.at - 1 };
        let stop = self.stops[self.at].clone();
        self.want = Some(stop.scroll);
        Some(stop)
    }

    /// The page was drawn and stands `offset` down, of at most `most`.
    fn scrolled(&mut self, offset: f32, most: f32, touched: bool) {
        // Until its answers are in, a page can be too short to be scrolled to where it was.
        if self.want.is_some_and(|w| w > most + 1.0) && !touched {
            return;
        }
        self.want = None;
        if let Some(now) = self.stops.get_mut(self.at) {
            now.scroll = offset;
        }
    }

    /// How many seconds the page being shown is still to be left alone for.
    pub fn cooling(&self, now: f64) -> Option<f64> {
        let here = &self.stops.get(self.at)?.place;
        self.cooling.iter().find(|(p, _)| p.is(here)).map(|(_, at)| COOL - (now - at)).filter(|left| *left > 0.0)
    }

    fn cool(&mut self, now: f64) {
        self.cooling.retain(|(_, at)| now - at < COOL);
        self.cooling.extend(self.stops.get(self.at).map(|s| (s.place.clone(), now)));
    }
}

impl Ui {
    /// Where the page is, from what is chosen on it.
    pub(super) fn place(&self, me: Option<&Player>) -> Place {
        let who = match self.tab {
            Tab::Home => return Place::Home(self.home),
            Tab::Board => return Place::Board,
            Tab::Live => return Place::Live,
            Tab::Settings => return Place::Settings,
            Tab::Versus => return self.versus.clone().map_or(Place::Home(self.home), |[a, b]| Place::Versus(a, b)),
            Tab::Mine => me.cloned().unwrap_or_default(),
            Tab::Player => self.viewing.clone().unwrap_or_default(),
        };
        match self.here.detail.clone() {
            None => Place::Profile { who, part: self.here.part },
            Some(Detail::Match(id)) => Place::Match { who, id },
            Some(Detail::Operator(slug)) => Place::Operator { who, slug },
            Some(Detail::Map(slug)) => Place::Map { who, slug },
            Some(Detail::Encounter(with)) => Place::Encounter { who, with },
        }
    }

    /// Goes somewhere. The page notes where it was by itself.
    pub(super) fn go(&mut self, cfg: &mut Config, to: Place) {
        let mut open = |ui: &mut Ui, who: Player, part: Part, detail: Option<Detail>| {
            ui.turn_to(cfg, who);
            // Older matches were asked for on the page before, not on this one.
            (ui.here.part, ui.here.detail, ui.here.older, ui.here.round) = (part, detail, 0, None);
        };
        match to {
            Place::Home(part) => (self.tab, self.home) = (Tab::Home, part),
            Place::Board => self.tab = Tab::Board,
            Place::Live => self.tab = Tab::Live,
            Place::Settings => self.tab = Tab::Settings,
            Place::Versus(a, b) => self.compare(a, b),
            Place::Profile { who, part } => open(self, who, part, None),
            Place::Match { who, id } => open(self, who, Part::Matches, Some(Detail::Match(id))),
            Place::Operator { who, slug } => open(self, who, Part::Operators, Some(Detail::Operator(slug))),
            Place::Map { who, slug } => open(self, who, Part::Maps, Some(Detail::Map(slug))),
            Place::Encounter { who, with } => open(self, who, Part::Encounters, Some(Detail::Encounter(with))),
        }
        self.find.open = false;
    }

    /// Whether there is anywhere to go back or forward to.
    pub(super) fn can_back(&self) -> bool {
        self.nav.can_back()
    }

    pub(super) fn can_forward(&self) -> bool {
        self.nav.can_forward()
    }

    pub(super) fn back(&mut self, cfg: &mut Config) {
        let stop = self.nav.step(false);
        self.restore(cfg, stop);
    }

    pub(super) fn forward(&mut self, cfg: &mut Config) {
        let stop = self.nav.step(true);
        self.restore(cfg, stop);
    }

    /// Puts a place back as it was left.
    fn restore(&mut self, cfg: &mut Config, stop: Option<Stop>) {
        let Some(stop) = stop else { return };
        self.picking = false;
        let home = matches!(stop.place, Place::Home(_));
        self.go(cfg, stop.place);
        if home {
            // The home is of you, whoever's page came after it.
            (self.other, self.shown) = (None, cfg.tracker.me());
        }
        self.here = Here { letting_go: false, ..stop.here };
        self.board = stop.board;
    }

    /// Asks stats.cc again for what is on the page now, and for nothing else. What is shown
    /// stays until the new answers are in. Does nothing when that was only just done.
    pub(super) fn refresh(&mut self, now: f64) {
        if self.nav.cooling(now).is_none() {
            tracker::renew(&self.nav.asked);
            self.nav.cool(now);
        }
    }

    /// The keys and mouse buttons that go back and forward, as in a browser.
    pub(super) fn nav_keys(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let (back, forward) = ctx.input_mut(|i| {
            let back = i.consume_key(Modifiers::ALT, Key::ArrowLeft) | i.pointer.button_pressed(PointerButton::Extra1);
            (back, i.consume_key(Modifiers::ALT, Key::ArrowRight) | i.pointer.button_pressed(PointerButton::Extra2))
        });
        if back {
            self.back(cfg);
        } else if forward {
            self.forward(cfg);
        }
    }

    /// Back, forward and refresh, as three small buttons in the row.
    pub(super) fn nav_buttons(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        self.nav_signs(ui, cfg, true, true);
    }

    /// The same with only some of them: the two that go back and forward, and the refresh.
    pub(super) fn nav_signs(&mut self, ui: &mut egui::Ui, cfg: &mut Config, turns: bool, again_too: bool) {
        let now = ui.input(|i| i.time);
        let (back, forward) = (self.can_back(), self.can_forward());
        let left = self.nav.cooling(now);
        let again = left.map_or_else(|| super::theme::ts("Refresh this page"), |s| tf!("Just refreshed. Again in {} seconds", format!("{:.0}", s.ceil())));
        let mut pressed = [false; 3];
        let row = [(0, Turn::Back, back, super::theme::ts("Back (Alt + left arrow)")), (1, Turn::Forward, forward, super::theme::ts("Forward (Alt + right arrow)")), (2, Turn::Again, left.is_none(), again)];
        // The row is laid from the right as often as from the left; the three stay in order.
        let turned = ui.layout().prefer_right_to_left();
        for i in 0..3 {
            let (n, turn, on, says) = &row[if turned { 2 - i } else { i }];
            if !(if *turn == Turn::Again { again_too } else { turns }) {
                continue;
            }
            pressed[*n] = tool(ui, *turn, *on).on_hover_text(says).clicked() && *on;
        }
        if left.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        match pressed {
            [true, ..] => self.back(cfg),
            [_, true, _] => self.forward(cfg),
            [.., true] => self.refresh(now),
            _ => {}
        }
    }

    /// The scrolling part of a page, which comes back to where it was with the way back.
    pub(super) fn scroll(ui: &mut egui::Ui, want: Option<f32>, add: impl FnOnce(&mut egui::Ui)) -> (f32, f32, bool) {
        // As wide as the page and with its bar in the page's margin, as `theme::page_scroll` has it.
        const BAR: f32 = 18.0;
        let room = ui.available_rect_before_wrap();
        let mut whole = room;
        whole.max.x += BAR;
        let mut outer = ui.new_child(egui::UiBuilder::new().max_rect(whole).layout(egui::Layout::top_down(egui::Align::Min)));
        let own = outer.spacing().scroll.floating_allocated_width;
        outer.spacing_mut().scroll.floating_allocated_width = 0.0;
        let mut area = egui::ScrollArea::vertical().id_salt("tracker-scroll").auto_shrink([false, false]);
        if let Some(to) = want {
            area = area.vertical_scroll_offset(to);
        }
        let out = area.show(&mut outer, |ui| {
            ui.spacing_mut().scroll.floating_allocated_width = own;
            ui.set_max_width(room.width());
            add(ui);
        });
        ui.advance_cursor_after_rect(room);
        let touched = ui.input(|i| i.smooth_scroll_delta.y != 0.0 || i.pointer.any_down());
        (out.state.offset.y, (out.content_size.y - out.inner_rect.height()).max(0.0), touched)
    }

    /// How far down the page is to be drawn, when that is not up to whoever scrolls it.
    pub(super) fn wanted(&self) -> Option<f32> {
        self.nav.want
    }

    pub(super) fn scrolled(&mut self, (offset, most, touched): (f32, f32, bool)) {
        self.nav.scrolled(offset, most, touched);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    Back,
    Forward,
    Again,
}

/// A small square button with an arrow on it.
fn tool(ui: &mut egui::Ui, turn: Turn, on: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(32.0, 32.0), if on { Sense::click() } else { Sense::hover() });
    let hot = on && response.hovered();
    ui.painter().rect(r, Rounding::same(8.0), if hot { pal().card_hi } else { egui::Color32::TRANSPARENT }, Stroke::new(1.0_f32, if hot { lerp_color(line(), ink(), 0.2) } else { line() }));
    ring_focus(ui, &response, r, 8.0);
    let colour = if !on { faint().gamma_multiply(0.45) } else if hot { ink() } else { muted() };
    let (c, stroke) = (r.center(), Stroke::new(1.6_f32, colour));
    match turn {
        Turn::Back | Turn::Forward => {
            let way = if turn == Turn::Back { -1.0 } else { 1.0 };
            ui.painter().line_segment([c - vec2(5.5 * way, 0.0), c + vec2(5.5 * way, 0.0)], stroke);
            ui.painter().add(egui::Shape::line(vec![c + vec2(1.0 * way, -4.5), c + vec2(5.5 * way, 0.0), c + vec2(1.0 * way, 4.5)], stroke));
        }
        Turn::Again => {
            // Most of a circle, with an arrowhead where it ends.
            let at = |deg: f32| c + vec2(deg.to_radians().cos(), deg.to_radians().sin()) * 5.6;
            ui.painter().add(egui::Shape::line((0..=20).map(|i| at(-40.0 + 290.0 * i as f32 / 20.0)).collect(), stroke));
            let tip = at(-40.0);
            ui.painter().add(egui::Shape::convex_polygon(vec![tip + vec2(2.4, -4.4), tip + vec2(2.4, 1.6), tip + vec2(-3.4, 1.0)], colour, Stroke::NONE));
        }
    }
    let response = if on { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response };
    let says = match turn { Turn::Back => "Back", Turn::Forward => "Forward", Turn::Again => "Refresh" };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, super::theme::ts(says)));
    response
}

/// The way in to where the page is, at the top of a match's, an operator's or a map's own page:
/// each step of it but the last can be pressed.
pub(super) fn trail(ui: &mut egui::Ui, steps: &[(String, Option<Place>)]) -> Option<Place> {
    let mut to = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (i, (name, place)) in steps.iter().enumerate() {
            if i > 0 {
                let (r, _) = ui.allocate_exact_size(vec2(6.0, 16.0), Sense::hover());
                ui.painter().add(egui::Shape::line(vec![r.center() + vec2(-2.0, -4.0), r.center() + vec2(2.0, 0.0), r.center() + vec2(-2.0, 4.0)], Stroke::new(1.3_f32, faint())));
            }
            match place {
                Some(place) => {
                    if link(ui, name, 13.0, muted()).clicked() {
                        to = Some(place.clone());
                    }
                }
                None => {
                    ui.add(egui::Label::new(bold(plain(name.as_str())).size(13.0).color(ink())).truncate());
                }
            }
        }
    });
    to
}

/// Whether what comes next on the page is on screen. What is further down isn't asked for until
/// it is scrolled to; its answers stay once they are there.
pub(super) fn in_sight(ui: &egui::Ui, high: f32) -> bool {
    ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, vec2(ui.available_width().max(1.0), high)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(name: &str) -> Player {
        Player { platform: "pc".into(), username: name.into(), id: format!("id-{name}"), ..Default::default() }
    }

    fn claimed(name: &str) -> Config {
        let mut cfg = Config::default();
        cfg.tracker.claim(&who(name));
        cfg
    }

    /// One frame of the page: it notes where it is.
    fn frame(ui: &mut Ui, cfg: &Config) {
        let place = ui.place(cfg.tracker.me().as_ref());
        ui.nav.note(place, &ui.here, &ui.board);
        ui.nav.scrolled(ui.nav.want.unwrap_or(0.0), 10_000.0, false);
    }

    fn at(ui: &Ui, cfg: &Config) -> Place {
        ui.place(cfg.tracker.me().as_ref())
    }

    #[test]
    fn the_way_back_goes_through_every_place() {
        let (mut ui, mut cfg) = (Ui::default(), claimed("Nordwind"));
        let me = who("Nordwind");
        frame(&mut ui, &cfg);
        assert!(!ui.can_back() && !ui.can_forward());
        let way = [Place::Board, Place::Profile { who: who("Birch"), part: Part::Matches }, Place::Match { who: who("Birch"), id: "m1".into() }, Place::Operator { who: me.clone(), slug: "ash".into() }, Place::Map { who: me.clone(), slug: "villa".into() }, Place::Encounter { who: me.clone(), with: who("Birch") }, Place::Versus(me.clone(), who("Birch")), Place::Live, Place::Settings];
        for p in &way {
            ui.go(&mut cfg, p.clone());
            frame(&mut ui, &cfg);
            assert!(at(&ui, &cfg).is(p), "{p:?}");
            // Drawing it again is not another visit.
            frame(&mut ui, &cfg);
        }
        // Your own things are on your own page, and others' on theirs.
        assert!(!ui.can_forward());
        for p in way.iter().rev().skip(1) {
            ui.back(&mut cfg);
            frame(&mut ui, &cfg);
            assert!(at(&ui, &cfg).is(p), "{p:?}");
        }
        ui.back(&mut cfg);
        frame(&mut ui, &cfg);
        assert!(at(&ui, &cfg).is(&Place::Home(Part::Home)) && !ui.can_back());
        // And all the way forward again.
        for p in &way {
            ui.forward(&mut cfg);
            frame(&mut ui, &cfg);
            assert!(at(&ui, &cfg).is(p), "{p:?}");
        }
        assert!(!ui.can_forward());
        // Turning off half-way ends the way that was ahead.
        ui.back(&mut cfg);
        ui.back(&mut cfg);
        frame(&mut ui, &cfg);
        assert!(ui.can_forward());
        ui.go(&mut cfg, Place::Board);
        frame(&mut ui, &cfg);
        assert!(!ui.can_forward() && ui.can_back());
    }

    #[test]
    fn a_place_comes_back_as_it_was_left() {
        let (mut ui, mut cfg) = (Ui::default(), claimed("Nordwind"));
        ui.go(&mut cfg, Place::Profile { who: who("Birch"), part: Part::Operators });
        frame(&mut ui, &cfg);
        // A choice made there is no new place.
        ui.here.filters.playlist = Some("ranked".into());
        frame(&mut ui, &cfg);
        assert!(!ui.can_back());
        ui.nav.scrolled(640.0, 2_000.0, true);
        ui.go(&mut cfg, Place::Profile { who: who("Rowan"), part: Part::Home });
        // Another player's page starts without it.
        assert_eq!(ui.here.filters.playlist, None);
        frame(&mut ui, &cfg);
        assert_eq!(ui.nav.stops[ui.nav.at].scroll, 0.0);
        ui.back(&mut cfg);
        assert_eq!((ui.here.filters.playlist.as_deref(), ui.wanted()), (Some("ranked"), Some(640.0)));
        // While its answers are still being asked for the page is too short, and it waits.
        let place = at(&ui, &cfg);
        ui.nav.note(place, &ui.here, &ui.board);
        ui.nav.scrolled(0.0, 80.0, false);
        assert_eq!(ui.wanted(), Some(640.0));
        ui.nav.scrolled(640.0, 2_000.0, false);
        assert_eq!((ui.wanted(), ui.nav.stops[ui.nav.at].scroll), (None, 640.0));
        // Whoever scrolls in the meantime has the say.
        ui.nav.want = Some(640.0);
        ui.nav.scrolled(30.0, 80.0, true);
        assert_eq!((ui.wanted(), ui.nav.stops[ui.nav.at].scroll), (None, 30.0));
    }

    #[test]
    fn only_so_many_places_are_kept() {
        let (mut ui, mut cfg) = (Ui::default(), claimed("Nordwind"));
        for i in 0..MOST + 25 {
            ui.go(&mut cfg, Place::Match { who: who("Birch"), id: i.to_string() });
            frame(&mut ui, &cfg);
        }
        assert_eq!((ui.nav.stops.len(), ui.nav.at), (MOST, MOST - 1));
        (0..MOST * 2).for_each(|_| ui.back(&mut cfg));
        assert!(!ui.can_back() && at(&ui, &cfg).is(&Place::Match { who: who("Birch"), id: "25".into() }));
    }

    #[test]
    fn a_page_just_refreshed_is_left_alone_for_a_while() {
        let (mut ui, mut cfg) = (Ui::default(), claimed("Nordwind"));
        frame(&mut ui, &cfg);
        ui.refresh(100.0);
        assert_eq!((ui.nav.cooling(100.0), ui.nav.cooling(130.0), ui.nav.cooling(100.0 + COOL)), (Some(COOL), Some(COOL - 30.0), None));
        // Another page can be refreshed meanwhile, and doesn't let this one go sooner.
        ui.go(&mut cfg, Place::Board);
        frame(&mut ui, &cfg);
        assert_eq!(ui.nav.cooling(110.0), None);
        ui.refresh(110.0);
        ui.back(&mut cfg);
        frame(&mut ui, &cfg);
        assert_eq!(ui.nav.cooling(120.0), Some(COOL - 20.0));
    }
}
