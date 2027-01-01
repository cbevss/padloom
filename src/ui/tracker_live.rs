//! The match being played, on a page of the tracker: the scoreboard itself, from the same state
//! and drawing as the one over the game, and the damage reports of its rounds.

use super::App;
use super::theme::*;
use super::tracker_look::*;
use super::tracker_nav::Place;
use super::tracker_page::Part;
use crate::board::{Game, Stage};
use crate::board::state::{State, Want, Where};
use crate::fights::Inside;
use crate::model::{Config, Player};
use crate::siege::cfg::{Cfg, Which};
use crate::siege::kit::Merged;
use crate::siege::show::{self, About, Go, Phase};
use crate::siege::windows::Mouse;
use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Sense, Stroke, pos2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How wide a damage report is with a fight open beside it.
const REPORT: f32 = 880.0;

/// Something a panel drew, as egui has it, and where its corner is from the panel's.
struct Picture {
    texture: egui::TextureHandle,
    at: [i32; 2],
    size: [i32; 2],
}

/// What the page remembers.
pub(super) struct Live {
    board: State,
    report: Inside,
    pictures: [Option<Picture>; 2],
    /// The damage reports are open in place of the scoreboard.
    reports: bool,
    /// When it was drawn last: a page that was away begins anew.
    last: Option<Instant>,
    /// Whether Siege has a folder for its replays, looked at now and then.
    replays: Option<(Instant, bool)>,
}

impl Default for Live {
    fn default() -> Self {
        Live { board: State::new(true), report: Inside::new(), pictures: [None, None], reports: false, last: None, replays: None }
    }
}

/// Whether a match is being played as far as can be told.
pub(super) fn on() -> bool {
    !matches!(show::phase(), Phase::Nothing | Phase::Over)
}

/// The page something on a panel leads to.
pub(super) fn place_of(to: Go, me: Option<Player>) -> Place {
    let who = Player { platform: if to.platform.is_empty() { "pc".into() } else { to.platform }, username: to.name, id: to.id, user_id: to.user, level: 0 };
    match (to.about, me) {
        // What the two of them have played is on your side of it.
        (About::Encounters, Some(me)) if !me.is(&who) => Place::Encounter { who: me, with: who },
        (About::Encounters, _) => Place::Profile { who, part: Part::Encounters },
        (About::Profile, _) => Place::page_of(who),
    }
}

fn texture(ctx: &egui::Context, slot: &mut Option<Picture>, name: &str, m: Merged) {
    let dots = m.dots.chunks_exact(4).map(|d| Color32::from_rgba_premultiplied(d[2], d[1], d[0], d[3])).collect();
    let image = egui::ColorImage { size: m.size.map(|v| v as usize), pixels: dots };
    match slot {
        Some(p) => {
            p.texture.set(image, egui::TextureOptions::NEAREST);
            (p.at, p.size) = (m.at, m.size);
        }
        None => *slot = Some(Picture { texture: ctx.load_texture(name, image, egui::TextureOptions::NEAREST), at: m.at, size: m.size }),
    }
}

/// A panel's own drawing on a page: where it begins, dot for dot, and what the mouse does there.
struct Sheet {
    corner: Pos2,
    dots: f32,
    mouse: Mouse,
    at: [i32; 2],
    reach: bool,
}

impl Sheet {
    fn new(ui: &egui::Ui) -> Self {
        let dots = ui.ctx().pixels_per_point();
        let snap = |v: f32| (v * dots).round() / dots;
        let corner = pos2(snap(ui.cursor().left()), snap(ui.cursor().top()));
        let area = ui.clip_rect().intersect(Rect::from_x_y_ranges(ui.max_rect().x_range(), corner.y - 4.0..=f32::INFINITY));
        let reach = ui.rect_contains_pointer(area);
        let (at, pressed, held) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed(), i.pointer.primary_down()));
        let at = at.map_or([-9999; 2], |p| [((p.x - corner.x) * dots).floor() as i32, ((p.y - corner.y) * dots).floor() as i32]);
        let spot = (at[0], at[1]);
        Sheet { corner, dots, mouse: Mouse { at: reach.then_some(spot), pressed: (pressed && reach).then_some(spot), held, wheel: 0 }, at, reach }
    }

    /// What of the page can be seen, from the panel's corner.
    fn seen(&self, ui: &egui::Ui) -> [i32; 4] {
        let c = ui.clip_rect();
        let k = |v: f32| (v * self.dots).round() as i32;
        [0, k(c.top() - self.corner.y), k(ui.available_width()), k(c.bottom() - self.corner.y)]
    }

    fn paint(&self, ui: &egui::Ui, p: &Picture) {
        let k = |v: i32| v as f32 / self.dots;
        let r = Rect::from_min_size(self.corner + vec2(k(p.at[0]), k(p.at[1])), vec2(k(p.size[0]), k(p.size[1])));
        ui.painter().image(p.texture.id(), r, WHOLE, Color32::WHITE);
    }
}

/// How the match stands, in words, with whether it is going on.
fn standing(c: &Cfg, s: &crate::board::Sheet) -> (String, bool) {
    if s.over {
        let [a, b] = [s.teams[0].score, s.teams[1].score];
        return (if !c.live.done || a == b { tr("The match is over").into() } else if a > b { tf!("Victory, {} to {}", a, b) } else { tf!("Defeat, {} to {}", a, b) }, false);
    }
    if s.game != Game::Rounds {
        let words = match s.stage {
            Some(Stage::Planning) => tr("Operators are being chosen"),
            Some(Stage::Playing) => tr("The match is being played"),
            _ => tr("The match is about to begin"),
        };
        return (words.into(), true);
    }
    match s.stage {
        Some(Stage::Planning) => (tf!("Round {}: operators are being chosen", s.round), true),
        Some(Stage::Playing) if show::phase() == Phase::Prep => (tf!("Round {}: preparation", s.round), true),
        Some(Stage::Playing) => (tf!("Round {} is being played", s.round), true),
        Some(Stage::Between) if s.round > 0 => (tf!("Round {} is over", s.round), true),
        Some(Stage::Between) => (tr("The match is about to begin").into(), true),
        Some(Stage::Over) => (tr("The match is over").into(), false),
        None if s.round > 0 => (tf!("As of the end of round {}", s.round), on()),
        None => (tr("The first round is being played").into(), true),
    }
}

/// One of two buttons that stand together, for turning between two halves of a page.
fn half(ui: &mut egui::Ui, r: Rect, name: &str, chosen: bool, left: bool) -> bool {
    let response = ui.interact(r, ui.id().with(("half", name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let round = if left { Rounding { nw: 7.0, sw: 7.0, ne: 0.0, se: 0.0 } } else { Rounding { nw: 0.0, sw: 0.0, ne: 7.0, se: 7.0 } };
    let fill = if chosen { pal().raised } else if response.hovered() { pal().card_hi } else { pal().card };
    ui.painter().rect(r, round, fill, Stroke::new(1.0_f32, line()));
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ts(name), egui::FontId::new(13.0, semibold()), if chosen { ink() } else { muted() });
    ring_focus(ui, &response, r, 7.0);
    response.clicked()
}

impl App {
    /// The live match. Until there is one to show, it says what it is waiting for.
    pub(super) fn tracker_live(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config) {
        let c = crate::siege::now();
        let mut live = self.tracker.live.take().unwrap_or_default();
        let now = Instant::now();
        if live.last.is_none_or(|t| now.duration_since(t) > Duration::from_millis(1500)) {
            live.board.begin(&c);
            live.reports = false;
        }
        live.last = Some(now);
        live.board.gather(&c, now);
        let rounds = if c.live.report { live.report.gather() } else { 0 };
        let there = live.board.sheet().is_some() && (on() || c.live.keep);
        if !there || !c.live.on {
            if live.replays.is_none_or(|r| now.duration_since(r.0) > Duration::from_secs(4)) {
                live.replays = Some((now, crate::replay::folder(false).is_some()));
            }
            self.live_waiting(ui, cfg, &c, live.replays.is_some_and(|r| r.1));
            // A match may be found any moment.
            ctx.request_repaint_after(Duration::from_millis(500));
            self.tracker.live = Some(live);
            return;
        }
        live.reports &= rounds > 0;
        // Where the page goes to the window's own edges, the words keep off them.
        let edge = if ui.max_rect().left() <= ctx.screen_rect().left() + 1.0 { 16.0 } else { 0.0 };
        self.live_top(ui, &c, &mut live, rounds, edge);
        // The board fills all that is left of the window. It only scrolls where that is so
        // small that nothing could be read any more.
        let room = ui.available_size();
        let area = egui::ScrollArea::vertical().id_salt(("live", live.reports)).auto_shrink([false, false]);
        area.show(ui, |ui| self.live_panel(ui, ctx, cfg, &c, &mut live, room, edge));
        self.tracker.live = Some(live);
    }

    /// The scoreboard, as wide and as high as the room is, or the damage reports.
    #[allow(clippy::too_many_arguments)]
    fn live_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, c: &Arc<Cfg>, live: &mut Live, room: egui::Vec2, edge: f32) {
        let now = Instant::now();
        let step = ctx.input(|i| i.stable_dt).min(0.05);
        if live.reports {
            // In the middle, and with room for what opens beside it.
            ui.add_space(8.0);
            let side = ((ui.available_width() - REPORT) / 2.0).max(edge);
            let mut r = ui.available_rect_before_wrap();
            r.min.x += side;
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
            let used = self.live_drawn(&mut inner, ctx, cfg, c, live, room, edge, step, now);
            ui.allocate_exact_size(vec2(ui.available_width(), used + GAP), Sense::hover());
        } else {
            let used = self.live_drawn(ui, ctx, cfg, c, live, room, edge, step, now);
            ui.allocate_exact_size(vec2(ui.available_width(), used.min(room.y).max(used - 1.0)), Sense::hover());
        }
    }

    /// Draws the panel that is open and does what is pressed on it. Says how high it is.
    #[allow(clippy::too_many_arguments)]
    fn live_drawn(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, c: &Arc<Cfg>, live: &mut Live, room: egui::Vec2, edge: f32, step: f32, now: Instant) -> f32 {
        let sheet = Sheet::new(ui);
        let moves = c.moves();
        let (high, clicks, moving) = if live.reports {
            let room = [(ui.available_width() * sheet.dots) as i32, ((ui.clip_rect().height().max(1700.0)) * sheet.dots) as i32];
            let (new, moving) = live.report.look(c, room, sheet.dots, &sheet.mouse, sheet.at, step, now, moves);
            if (new || live.pictures[1].is_none())
                && let Some(p) = live.report.picture()
            {
                texture(ctx, &mut live.pictures[1], "live-report", p);
            }
            (live.report.high(), live.report.clicks(), moving)
        } else {
            let round = if edge > 0.0 { c.look(Which::App).round.min(16.0) } else { 0.0 };
            let fills = [room.x, room.y].map(|v| (v * sheet.dots) as i32);
            let w = Where { area: sheet.seen(ui), unit: sheet.dots, screen: None, room: Some((fills, round * sheet.dots)) };
            live.board.point(c, &w, &sheet.mouse, sheet.at, sheet.reach, now);
            live.board.gather(c, now);
            let done = live.board.draw(c, &w, sheet.reach, step, now, moves);
            if (done.new || live.pictures[0].is_none())
                && let Some(p) = live.board.picture()
            {
                texture(ctx, &mut live.pictures[0], "live-board", p);
            }
            (live.board.size().map_or(0, |s| s[1]), live.board.clicks(c), done.moving)
        };
        if let Some(p) = &live.pictures[live.reports as usize] {
            sheet.paint(ui, p);
        }
        if clicks && sheet.reach {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        match live.board.wants.take() {
            Some(Want::Go(to)) => self.tracker.next = Some(place_of(to, cfg.tracker.me())),
            Some(Want::Round(n)) if c.live.report => {
                live.report.round(n);
                live.reports = true;
            }
            _ => {}
        }
        if moving {
            ctx.request_repaint();
        } else {
            // The match goes on by itself.
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        high as f32 / sheet.dots
    }

    /// The line over the board: how the match stands, and the way to the damage reports.
    fn live_top(&mut self, ui: &mut egui::Ui, c: &Arc<Cfg>, live: &mut Live, rounds: usize, edge: f32) {
        let Some(s) = live.board.sheet() else { return };
        if !c.live.status && rounds == 0 {
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(6.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let r = r.shrink2(vec2(edge, 0.0));
        if c.live.status {
            let (words, going) = standing(c, s);
            let [a, b] = [s.teams[0].score, s.teams[1].score];
            let colour = if !s.over || s.game == Game::Alone { ink() } else if a > b { win() } else { loss() };
            let mut x = r.left() + 2.0;
            if going {
                ui.painter().circle_filled(pos2(x + 4.0, r.center().y), 4.0, pal().danger);
                x += 17.0;
            }
            let at = ui.painter().text(pos2(x, r.center().y), egui::Align2::LEFT_CENTER, words, egui::FontId::new(14.5, semibold()), colour);
            if s.stage.is_none() && !s.over {
                ui.painter().text(pos2(at.right() + 14.0, r.center().y), egui::Align2::LEFT_CENTER, ts("Siege writes a round down once it is over."), egui::FontId::proportional(13.0), faint());
            }
        }
        if rounds > 0 {
            let wide = |name: &str| ui.painter().layout_no_wrap(ts(name), egui::FontId::new(13.0, semibold()), Color32::PLACEHOLDER).size().x + 28.0;
            let (a, b) = (wide("Scoreboard"), wide("Damage reports"));
            let right = Rect::from_min_max(pos2(r.right() - b, r.top()), r.max);
            let left = Rect::from_min_max(pos2(right.left() - a, r.top()), pos2(right.left(), r.bottom()));
            if half(ui, left, "Scoreboard", !live.reports, true) {
                live.reports = false;
            }
            if half(ui, right, "Damage reports", live.reports, false) {
                live.reports = true;
            }
        }
        ui.add_space(6.0);
    }

    fn live_waiting(&mut self, ui: &mut egui::Ui, cfg: &mut Config, c: &Arc<Cfg>, replays: bool) {
        let playing = crate::siege::spot::game().is_some();
        let (title, says, settings) = if !c.general.on || !c.live.on {
            ("Live Match is turned off", "Turn it on in the settings and the match you are in is shown here.", true)
        } else if !replays {
            ("Siege keeps no match replays yet", "Live Match reads the rounds Siege writes down. Turn on Match Replay in Siege's options, under General, and play a round.", false)
        } else if playing {
            ("Waiting for a match", "Siege is running. Teams, bans and rounds show up here as soon as a match gives something to show.", false)
        } else {
            ("Waiting for Siege", "Once you are in a match, its teams, bans and rounds are shown here.", false)
        };
        ui.add_space((ui.clip_rect().height() * 0.16).min(120.0));
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
            ui.painter().rect(r, Rounding::same(12.0), pal().card, Stroke::new(1.0_f32, line()));
            Glyph::Live.paint(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), muted());
            ui.add_space(12.0);
            ui.label(din(rt(title)).size(24.0).color(ink()));
            ui.add_space(2.0);
            ui.scope(|ui| {
                ui.set_max_width(460.0);
                ui.label(rt(says).size(14.0).color(muted()));
            });
            ui.add_space(14.0);
            if settings {
                if quiet(ui, "Open the settings").clicked() {
                    self.tracker.next = Some(Place::Settings);
                }
            } else if let Some(who) = cfg.tracker.me()
                && quiet(ui, "Your last matches").clicked()
            {
                self.tracker.next = Some(Place::Profile { who, part: Part::Matches });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn go(about: About) -> Go {
        Go { id: "id-Birch".into(), user: "u".into(), platform: String::new(), name: "Birch".into(), about }
    }

    #[test]
    fn a_player_on_the_board_leads_to_their_pages() {
        let me = Player { platform: "pc".into(), username: "Nordwind".into(), id: "id-Nordwind".into(), ..Default::default() };
        let Place::Profile { who, part: Part::Home } = place_of(go(About::Profile), Some(me.clone())) else { panic!() };
        assert_eq!((who.username.as_str(), who.platform.as_str(), who.id.as_str()), ("Birch", "pc", "id-Birch"));
        // The matches with somebody are yours with them; without knowing who you are, theirs.
        assert!(matches!(place_of(go(About::Encounters), Some(me.clone())), Place::Encounter { who, with } if who.is(&me) && with.username == "Birch"));
        assert!(matches!(place_of(go(About::Encounters), None), Place::Profile { part: Part::Encounters, .. }));
    }

    #[test]
    fn how_the_match_stands_is_said_as_it_is_known() {
        let _one = crate::siege::ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let c = Cfg::default();
        let mut s = crate::board::Sheet { round: 4, stage: Some(Stage::Playing), ..Default::default() };
        assert_eq!(standing(&c, &s), ("Round 4 is being played".into(), true));
        s.stage = Some(Stage::Planning);
        assert!(standing(&c, &s).0.contains("operators"));
        // From the replays alone only what is over is known.
        s.stage = None;
        assert_eq!(standing(&c, &s).0, "As of the end of round 4");
        (s.over, s.teams[0].score, s.teams[1].score) = (true, 4, 2);
        assert_eq!(standing(&c, &s), ("Victory, 4 to 2".into(), false));
        let quiet = Cfg { live: crate::siege::cfg::Live { done: false, ..c.live.clone() }, ..c.clone() };
        assert_eq!(standing(&quiet, &s).0, "The match is over");
    }
}
