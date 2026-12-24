//! Players themselves on the Tracker tab: their picture with the level on it, the box that
//! finds them, and two of them side by side.

use super::marks;
use super::theme::{display, ghost_button, lerp_color, pal, primary_button, rt, segmented, semibold, ts, tx};
use super::tracker_look::*;
use super::tracker_page::{best_queue, encounters_path, waiting, PLATFORMS};
use super::App;
use crate::model::{Config, Player, TrackerCfg};
use crate::tracker::Answer;
use crate::{avatars, tracker};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Key, Layout, Order, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

/// A player's picture in a square, in a frame of a colour when one is given, with their level
/// on a small dark plate at the middle of its foot. Someone with no picture has their initial.
pub(super) fn portrait(ui: &egui::Ui, r: Rect, who: &Player, frame: Option<Color32>) {
    // Out of sight there is nothing to draw, and no picture to fetch.
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter();
    let round = (r.width() * 0.13).clamp(5.0, 13.0);
    let edge = if frame.is_some() { (r.width() * 0.032).clamp(1.5, 3.5) } else { 0.0 };
    if let Some(colour) = frame {
        p.rect_filled(r, Rounding::same(round), colour);
    }
    let inner = r.shrink(edge);
    let inside = Rounding::same((round - edge).max(2.0));
    match avatars::get(ui.ctx(), &who.user_id, inner.width()) {
        Some(texture) => egui::Image::from_texture((texture.id(), inner.size())).rounding(inside).paint_at(ui, inner),
        None => {
            p.rect_filled(inner, inside, lerp_color(pal().card_hi, accent(), 0.10));
            let first: String = who.username.chars().take(1).flat_map(char::to_uppercase).collect();
            p.text(inner.center() - vec2(0.0, r.height() * 0.05), Align2::CENTER_CENTER, first, FontId::new(r.height() * 0.44, display()), muted());
        }
    }
    if who.level > 0 {
        let size = (r.width() * 0.145).clamp(10.5, 16.0);
        let text = p.layout_no_wrap(who.level.to_string(), FontId::new(size, display()), Color32::WHITE);
        let plate = Rect::from_center_size(pos2(r.center().x, r.bottom() - size * 0.22), text.size() + vec2(size * 0.75, size * 0.18));
        p.rect(plate, Rounding::same(size * 0.32), Color32::from_rgb(0x14, 0x15, 0x1E), Stroke::new(1.0_f32, Color32::from_rgb(0x34, 0x36, 0x44)));
        p.galley(plate.center() - text.size() / 2.0, text, Color32::WHITE);
    }
}

/// What a search is for, which is what choosing someone from it does.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum For {
    Look,
    Against,
    Claim,
}

/// What was chosen.
pub(super) enum Found {
    This(Player),
    Compare(Player),
}

/// The box that finds a player: the platform at its left, which drops down to the others, the
/// name, and under it the players looked at lately or, once a few letters are typed, the ones
/// stats.cc finds by them.
#[derive(Default)]
pub(super) struct Finder {
    pub query: String,
    pub platform: usize,
    /// What stats.cc was last asked for: which platform, and a part of the name.
    pub asked: Option<(usize, String)>,
    /// The last of those that was answered, whose players stay up while the next is asked.
    listed: Option<(usize, String)>,
    /// When a letter was last typed.
    typed_at: f64,
    pub open: bool,
    pub platforms: bool,
    /// It was just brought up, and wants what is typed.
    pub focus: bool,
}

/// How little of a name is worth asking for: a letter or two would match half the game.
const LEAST: usize = 3;
/// The most players stats.cc names for one search.
const MOST: usize = 10;
/// How long the typing has to stop for before it is asked, in seconds, so a name typed in one
/// go is one look-up and not one for every letter.
const PAUSE: f64 = 0.35;
const TALL: f32 = 42.0;

/// Where the relay finds players by a part of their name. How it is written doesn't matter.
fn search_path(platform: usize, part: &str) -> String {
    format!("/search?platform={}&username={}", PLATFORMS[platform.min(2)].0, part.to_lowercase().replace(' ', "%20"))
}

fn fits(username: &str, part: &str) -> bool {
    username.to_lowercase().contains(&part.to_lowercase())
}

/// Whether the `hits` players found by one part of a name hold everyone a longer part would
/// find, which they do when nobody was left out. Then there is nothing more to ask.
fn holds(part: &str, hits: usize, longer: &str) -> bool {
    hits < MOST && fits(longer, part)
}

/// The box a list drops down in.
fn sheet() -> egui::Frame {
    egui::Frame::none().fill(pal().card).stroke(Stroke::new(1.0_f32, line())).rounding(Rounding::same(11.0)).shadow(egui::epaint::Shadow { offset: vec2(0.0, 8.0), blur: 26.0, spread: 0.0, color: Color32::from_black_alpha(if pal().light { 45 } else { 130 }) })
}

/// One player in a list. Says whether the row was clicked, and whether its Compare was.
fn person(ui: &mut egui::Ui, config: Option<&Value>, who: &Player, record: Option<&Value>, banned: bool, says: &str, compare: bool) -> (bool, bool) {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.rect_contains_pointer(r) {
        ui.painter().rect_filled(r, Rounding::same(8.0), pal().card_hi);
    }
    let rank = record.and_then(|v| v["rank"].as_str()).unwrap_or("");
    let picture = Rect::from_center_size(pos2(r.left() + 32.0, r.center().y - 1.0), vec2(44.0, 44.0));
    portrait(ui, picture, who, (!rank.is_empty()).then(|| rank_tint(config, rank)));

    let end = ui.painter().text(r.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, ts(says), FontId::proportional(12.5), faint());
    let mut right = end.left() - 10.0;
    let mut compared = false;
    if compare {
        let words = ui.painter().layout_no_wrap(ts("Compare"), FontId::new(12.5, semibold()), Color32::PLACEHOLDER);
        let key = Rect::from_min_size(pos2(right - words.size().x - 20.0, r.center().y - 14.0), vec2(words.size().x + 20.0, 28.0));
        let pressed = ui.interact(key, ui.id().with(("compare", &who.id, &who.username)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Their stats beside yours"));
        let hot = pressed.hovered();
        ui.painter().rect(key, Rounding::same(7.0), if hot { accent() } else { pal().accent_dim }, Stroke::new(1.0_f32, accent()));
        let words_at = key.center() - words.size() / 2.0;
        ui.painter().galley(words_at, words, if hot { pal().on_accent } else { ink() });
        compared = pressed.clicked();
        right = key.left() - 8.0;
    }
    let area = Rect::from_min_max(pos2(picture.right() + 12.0, r.top()), pos2(right, r.bottom()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
    c.set_clip_rect(area.intersect(ui.clip_rect()));
    let under = if banned {
        rt("Banned for cheating").size(12.0).color(loss())
    } else if rank.is_empty() {
        plain(tracker::name(config, "platforms", &who.platform)).size(12.0).color(muted())
    } else {
        let points = record.map_or(0.0, |v| tracker::n(&v["rank_points"]));
        plain(format!("{}   {}", tracker::name(config, "ranks", rank), tf!("{} RP", num(points)))).size(12.0).color(muted())
    };
    two_lines(&mut c, bold(plain(who.username.as_str())).size(14.5).color(ink()), under);
    (response.clicked() && !compared, compared)
}

impl Finder {
    /// Starts again, for the next time it is wanted.
    pub fn done(&mut self) {
        *self = Finder { platform: self.platform, ..Default::default() };
    }

    /// Puts the box in the row, `width` wide, and says who was chosen in it. `not` is someone
    /// it would make no sense to choose.
    pub fn show(&mut self, ui: &mut egui::Ui, config: Option<&Value>, cfg: &mut TrackerCfg, what: For, not: Option<&Player>, width: f32) -> Option<Found> {
        let ctx = ui.ctx().clone();
        let id = ui.id().with(("finder", what as u8));
        let (all, _) = ui.allocate_exact_size(vec2(width, TALL), Sense::hover());
        let tile = Rect::from_min_size(all.min, vec2(TALL + 8.0, TALL));
        let field = Rect::from_min_max(pos2(tile.right() + 6.0, all.top()), all.max);
        let mut mine = vec![tile, field];

        // The platform chosen, and under it the others to choose from.
        let press = ui.interact(tile, id.with("platform"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(PLATFORMS[self.platform.min(2)].1);
        let lit = self.platforms || press.hovered();
        ui.painter().rect(tile, Rounding::same(10.0), if lit { pal().card_hi } else { pal().inset }, Stroke::new(1.0_f32, if self.platforms { accent() } else { line() }));
        marks::platform(ui.painter(), Rect::from_center_size(tile.center() - vec2(5.0, 0.0), vec2(18.0, 18.0)), accent(), PLATFORMS[self.platform.min(2)].0);
        let tip = tile.right_center() - vec2(11.0, 0.0);
        let way = if self.platforms { -1.0 } else { 1.0 };
        ui.painter().add(egui::Shape::line(vec![tip + vec2(-3.2, -1.6 * way), tip + vec2(0.0, 1.6 * way), tip + vec2(3.2, -1.6 * way)], Stroke::new(1.4_f32, muted())));
        if press.clicked() {
            self.platforms = !self.platforms;
        }
        if self.platforms {
            let shown = egui::Area::new(id.with("platforms")).order(Order::Foreground).fixed_pos(tile.left_bottom() + vec2(0.0, 5.0)).show(&ctx, |ui| {
                sheet().inner_margin(egui::Margin::same(4.0)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (i, (slug, name)) in PLATFORMS.iter().enumerate().filter(|(i, _)| *i != self.platform) {
                        let (r, response) = ui.allocate_exact_size(vec2(tile.width() - 8.0, 38.0), Sense::click());
                        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(*name);
                        if response.hovered() {
                            ui.painter().rect_filled(r, Rounding::same(8.0), pal().card_hi);
                        }
                        marks::platform(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), if response.hovered() { ink() } else { muted() }, slug);
                        if response.clicked() {
                            return Some(i);
                        }
                    }
                    None
                })
                .inner
            });
            mine.push(shown.response.rect);
            if let Some(i) = shown.inner {
                self.platform = i;
                self.platforms = false;
                // The same name on the other platform, when one was just looked for.
                if let Some(asked) = &mut self.asked {
                    asked.0 = i;
                }
            }
        }

        // The name.
        ui.painter().rect(field, Rounding::same(10.0), pal().inset, Stroke::new(1.0_f32, if self.open { accent() } else { line() }));
        let glass = field.left_center() + vec2(18.0, -1.0);
        ui.painter().circle_stroke(glass, 4.8, Stroke::new(1.5_f32, muted()));
        ui.painter().line_segment([glass + vec2(3.6, 3.6), glass + vec2(7.0, 7.0)], Stroke::new(1.8_f32, muted()));
        let hint = match what {
            For::Look => "Search a profile",
            For::Against => "Search a player to compare with",
            For::Claim => "Your Ubisoft name",
        };
        let inside = Rect::from_min_max(pos2(field.left() + 34.0, field.top()), pos2(field.right() - if self.query.is_empty() { 10.0 } else { 34.0 }, field.bottom()));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inside).layout(Layout::left_to_right(Align::Center)));
        let typed = c.add(egui::TextEdit::singleline(&mut self.query).id(id.with("name")).frame(false).hint_text(rt(hint).color(faint())).desired_width(inside.width()).char_limit(32));
        if !self.query.is_empty() {
            let at = pos2(field.right() - 18.0, field.center().y);
            let wipe = ui.interact(Rect::from_center_size(at, vec2(24.0, 24.0)), id.with("wipe"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Clear"));
            let colour = if wipe.hovered() { ink() } else { muted() };
            for way in [1.0, -1.0] {
                ui.painter().line_segment([at + vec2(-4.0, -4.0 * way), at + vec2(4.0, 4.0 * way)], Stroke::new(1.5_f32, colour));
            }
            if wipe.clicked() {
                self.query.clear();
                self.focus = true;
            }
        }
        if std::mem::take(&mut self.focus) {
            typed.request_focus();
            self.open = true;
        }
        if typed.gained_focus() || typed.clicked() {
            self.open = true;
        }
        let now = ctx.input(|i| i.time);
        if typed.changed() {
            self.typed_at = now;
            self.open = true;
        }
        let name = tracker::clean_name(&self.query);
        let enter = typed.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
        if name.len() < LEAST {
            (self.asked, self.listed) = (None, None);
        } else if self.open && !self.settled(&name) {
            let left = PAUSE - (now - self.typed_at);
            if enter || left <= 0.0 {
                self.asked = Some((self.platform, name.clone()));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            }
        }

        // What drops down under it.
        let mut found = None;
        if self.open {
            let shown = egui::Area::new(id.with("list")).order(Order::Foreground).fixed_pos(field.left_bottom() + vec2(0.0, 5.0)).show(&ctx, |ui| {
                sheet().inner_margin(egui::Margin::same(6.0)).show(ui, |ui| {
                    dress(ui);
                    ui.set_width(field.width() - 12.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if name.len() >= LEAST { self.answers(ui, &ctx, config, cfg, what, not, &name, enter) } else { self.lately(ui, config, cfg, what, not, &name) }
                })
                .inner
            });
            mine.push(shown.response.rect);
            found = shown.inner;
        }
        if enter && found.is_none() {
            // The keyboard stays with the box: another Enter opens the first one found.
            typed.request_focus();
        }
        let away = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()).is_some_and(|p| !mine.iter().any(|r| r.contains(p)));
        if away || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            self.platforms = false;
        }
        found
    }

    /// Whether stats.cc has been asked for what is typed, or for a part of it that holds it.
    fn settled(&self, name: &str) -> bool {
        self.asked.as_ref().is_some_and(|(platform, part)| {
            let hits = || tracker::kept(&search_path(*platform, part)).and_then(|v| v.as_array().map(Vec::len));
            *platform == self.platform && (part.eq_ignore_ascii_case(name) || hits().is_some_and(|n| holds(part, n, name)))
        })
    }

    /// Before there are players to list: those looked at lately whose names fit what is typed.
    fn lately(&mut self, ui: &mut egui::Ui, config: Option<&Value>, cfg: &mut TrackerCfg, what: For, not: Option<&Player>, name: &str) -> Option<Found> {
        let mut found = None;
        let me = cfg.me();
        let fitting = |p: &&Player| not.is_none_or(|n| !n.is(p)) && fits(&p.username, name);
        // To compare a third player with, you come first.
        let list: Vec<Player> = me.iter().filter(|_| what == For::Against).chain(cfg.recent.iter()).filter(fitting).cloned().collect();
        if list.is_empty() {
            if name.len() < LEAST {
                ui.add_space(4.0);
                egui::Frame::none().inner_margin(egui::Margin::symmetric(8.0, 6.0)).show(ui, |ui| note(ui, "Type at least 3 letters of a name.", muted()));
            }
            return None;
        }
        ui.add_space(4.0);
        let mut clear = false;
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(rt("Recently viewed").size(12.0).color(muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                clear = quiet(ui, "Clear").clicked();
            });
        });
        ui.add_space(2.0);
        egui::ScrollArea::vertical().max_height(372.0).min_scrolled_height(372.0).show(ui, |ui| {
            for p in &list {
                let own = me.as_ref().is_some_and(|m| m.is(p));
                let (opened, compared) = person(ui, config, p, None, false, if own { "You" } else { says(what) }, what == For::Look && me.is_some());
                if compared {
                    found = Some(Found::Compare(p.clone()));
                } else if opened {
                    found = Some(Found::This(p.clone()));
                }
            }
        });
        if clear {
            cfg.recent.clear();
        }
        found
    }

    /// The players stats.cc finds by what is typed. Until its answer is in, the ones already
    /// here that still fit stay up.
    #[allow(clippy::too_many_arguments)]
    fn answers(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, cfg: &mut TrackerCfg, what: For, not: Option<&Player>, name: &str, enter: bool) -> Option<Found> {
        let platform = PLATFORMS[self.platform.min(2)].0;
        let answer = self.asked.as_ref().map_or(Answer::Loading, |(p, part)| tracker::get(ctx, &search_path(*p, part)));
        if answer.ready().is_some() {
            self.listed = self.asked.clone();
        }
        let done = answer.ready().is_some() && self.settled(name);
        let from = self.listed.as_ref().filter(|(p, _)| *p == self.platform);
        let shown = from.and_then(|(p, part)| tracker::kept(&search_path(*p, part)));
        // Asked for exactly this, all of them count, whatever stats.cc went by.
        let whole = from.is_some_and(|(_, part)| part.eq_ignore_ascii_case(name));
        let players: Vec<(Player, &Value)> = shown.as_deref().and_then(Value::as_array).into_iter().flatten().filter_map(|hit| tracker::player_of(&hit["profile"]).map(|p| (p, &hit["profile"]))).filter(|(p, _)| (whole || fits(&p.username, name)) && not.is_none_or(|n| !n.is(p))).collect();
        if !done && (players.is_empty() || matches!(answer, Answer::Problem(_))) {
            let state = if matches!(answer, Answer::Problem(_)) { &answer } else { &Answer::Loading };
            egui::Frame::none().inner_margin(egui::Margin::symmetric(8.0, 8.0)).show(ui, |ui| waiting(ui, state));
            return self.lately(ui, config, cfg, what, not, name);
        }
        let mut found = None;
        let me = cfg.me();
        egui::ScrollArea::vertical().max_height(420.0).min_scrolled_height(420.0).show(ui, |ui| {
            for (p, profile) in &players {
                let own = me.as_ref().is_some_and(|m| m.is(p));
                // Whichever ranked queue the player has more points in.
                let record = [&profile["ranked_season_record"], &profile["ranked_solo_season_record"]].into_iter().filter(|r| r["rank"].is_string()).max_by(|a, b| tracker::n(&a["rank_points"]).total_cmp(&tracker::n(&b["rank_points"])));
                let (opened, compared) = person(ui, config, p, record, profile["is_cheating_banned"].as_bool() == Some(true), if own { "You" } else { says(what) }, what == For::Look && me.is_some() && !own);
                if compared {
                    found = Some(Found::Compare(p.clone()));
                } else if opened {
                    found = Some(Found::This(p.clone()));
                }
            }
        });
        if !done {
            return found;
        }
        let exact = players.iter().find(|(p, _)| p.username.eq_ignore_ascii_case(name));
        if enter {
            found = exact.or(players.first()).map(|(p, _)| Found::This(p.clone()));
        }
        // stats.cc may never have seen a player, and then goes and asks Ubisoft for the exact name.
        if exact.is_none() {
            egui::Frame::none().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 6.0 }).show(ui, |ui| {
                if players.is_empty() {
                    note(ui, tf!("No player with \u{201C}{name}\u{201D} in their name on that platform."), muted());
                    ui.add_space(4.0);
                }
                if quiet(ui, &tf!("Look up exactly \u{201C}{name}\u{201D}")).clicked() {
                    found = Some(Found::This(Player { platform: platform.to_string(), username: name.to_string(), ..Default::default() }));
                }
            });
        }
        found
    }
}

/// What choosing a player does, at the end of their row.
fn says(what: For) -> &'static str {
    match what {
        For::Look => "Profile",
        For::Against => "Compare",
        For::Claim => "This is me",
    }
}

/// One line of a comparison: what it is, both players' figures as numbers and in words, and
/// whether more is better, less is, or neither.
struct Line {
    name: &'static str,
    of: [f64; 2],
    said: [String; 2],
    best: i8,
}

impl Line {
    /// Which side is ahead: 0 or 1, or neither.
    fn ahead(&self) -> Option<usize> {
        let (a, b) = (self.of[0] * self.best as f64, self.of[1] * self.best as f64);
        // A difference that doesn't show in the figures is none.
        (self.best != 0 && self.said[0] != self.said[1]).then_some(usize::from(b > a))
    }
}

/// The figures two players are set side by side in, for one season or for all of them together.
fn lines(config: Option<&Value>, both: [&Value; 2], season: Option<&str>, playlist: Option<&str>) -> Vec<Line> {
    let totals = both.map(|p| {
        let seasons = season.map_or_else(|| tracker::seasons_of(config, p), |s| vec![s.to_string()]);
        seasons.iter().fold(tracker::Totals::default(), |sum, s| sum.and(&tracker::totals(config, p, s, playlist)))
    });
    let line = |name: &'static str, best: i8, value: &dyn Fn(&tracker::Totals) -> f64, say: &dyn Fn(f64) -> String| {
        let of = [value(&totals[0]), value(&totals[1])];
        Line { name, of, said: of.map(|v| say(v)), best }
    };
    let whole = |v: f64| num(v);
    let two = |v: f64| format!("{v:.2}");
    let one = |v: f64| format!("{v:.1}");
    let mut out = Vec::new();
    if let Some(s) = season {
        let of = both.map(|p| best_queue(p, s).map_or(0.0, |(r, _)| tracker::n(&r["rank_points"])));
        out.push(Line { name: "Rank points", of, said: of.map(num), best: 1 });
    }
    out.extend([
        line("Win rate", 1, &|t| t.win_rate(), &pct),
        line("K/D", 1, &|t| t.kd(), &two),
        line("KDA", 1, &|t| tracker::ratio(t.kills + t.assists, t.deaths), &two),
        line("Kills per match", 1, &|t| tracker::ratio(t.kills, t.matches), &one),
        line("Assists per match", 1, &|t| tracker::ratio(t.assists, t.matches), &one),
        line("Headshots", 1, &|t| t.headshot_rate(), &pct),
        line("Matches left early", -1, &|t| tracker::share(t.abandons, t.matches), &pct),
        line("Matches played", 0, &|t| t.matches, &whole),
        line("Wins", 0, &|t| t.wins, &whole),
        line("Kills", 0, &|t| t.kills, &whole),
    ]);
    out
}

/// The two sides' colours.
fn sides() -> [Color32; 2] {
    [accent(), gold()]
}

impl App {
    /// Two players side by side: who they are, then figure by figure, and rank by season.
    pub(super) fn tracker_versus(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>) {
        let Some([a, b]) = self.tracker.versus.clone() else { return };
        let answers = [&a, &b].map(|p| tracker::get(ctx, &tracker::path_of(p)));
        for answer in &answers {
            if !waiting(ui, answer) {
                ui.add_space(GAP);
                self.versus_picker(ui, cfg, config, &a);
                return;
            }
        }
        let (Some(pa), Some(pb)) = (answers[0].ready(), answers[1].ready()) else { return };
        let both = [pa, pb];
        let known = [tracker::player_of(pa).unwrap_or(a.clone()), tracker::player_of(pb).unwrap_or(b.clone())];
        let hidden = both.iter().position(|p| p["hidden"].as_bool() == Some(true));
        let current = tracker::current_season(config);
        let scope = if self.tracker.versus_all { None } else { current.clone() };
        let playlist = [None, Some("ranked"), Some("ranked-solo")][self.tracker.versus_queue.min(2)];
        let figures = lines(config, both, scope.as_deref(), playlist);
        let score = |side: usize| figures.iter().filter(|l| l.ahead() == Some(side)).count();

        // The two of them, face to face.
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 172.0), Sense::hover());
        let tints = both.map(|p| current.as_deref().and_then(|s| best_queue(p, s)).and_then(|(r, _)| r["rank"].as_str()).map_or_else(faint, |r| rank_tint(config, r)));
        let card = pal().card;
        gradient(ui.painter(), rect, 14.0, |x, _| if x < 0.5 { lerp_color(card, tints[0], 0.26 * (1.0 - x / 0.5)) } else { lerp_color(card, tints[1], 0.26 * (x - 0.5) / 0.5) });
        ui.painter().rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, line()));
        let mid = rect.center();
        for side in 0..2 {
            let left = side == 0;
            let picture = Rect::from_center_size(pos2(if left { rect.left() + 76.0 } else { rect.right() - 76.0 }, mid.y - 4.0), vec2(104.0, 104.0));
            portrait(ui, picture, &known[side], Some(tints[side]));
            let area = if left { Rect::from_min_max(pos2(picture.right() + 18.0, rect.top()), pos2(mid.x - 62.0, rect.bottom())) } else { Rect::from_min_max(pos2(mid.x + 62.0, rect.top()), pos2(picture.left() - 18.0, rect.bottom())) };
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(if left { Align::Min } else { Align::Max })));
            c.set_clip_rect(area.intersect(ui.clip_rect()));
            c.spacing_mut().item_spacing.y = 4.0;
            c.add_space(48.0);
            c.add(egui::Label::new(din(plain(known[side].username.as_str())).size(25.0).color(ink())).truncate());
            let best = current.as_deref().and_then(|s| best_queue(both[side], s));
            let said = best.map_or_else(|| ts("No ranked matches this season."), |(r, _)| format!("{}   {}", tracker::name(config, "ranks", r["rank"].as_str().unwrap_or("")), tf!("{} RP", num(tracker::n(&r["rank_points"])))));
            c.add(egui::Label::new(bold(plain(said)).size(14.0).color(if best.is_some() { legible(tints[side]) } else { muted() })).truncate());
            c.add(egui::Label::new(plain(tracker::name(config, "platforms", &known[side].platform)).size(12.5).color(muted())).truncate());
        }
        // Who is ahead in how many, between them.
        let p = ui.painter();
        p.text(mid - vec2(0.0, 32.0), Align2::CENTER_CENTER, "VS", FontId::new(15.0, display()), muted());
        for side in 0..2 {
            let way = if side == 0 { -1.0 } else { 1.0 };
            let more = score(side) > score(1 - side);
            p.text(mid + vec2(way * 24.0, 0.0), Align2::CENTER_CENTER, score(side).to_string(), FontId::new(38.0, display()), if more { legible(sides()[side]) } else { muted() });
        }
        p.text(mid, Align2::CENTER_CENTER, "\u{2013}", FontId::new(22.0, display()), faint());
        p.text(mid + vec2(0.0, 32.0), Align2::CENTER_CENTER, ts("Categories won"), FontId::proportional(12.0), faint());
        ui.add_space(GAP);
        if hidden.is_some() {
            return note(ui, "This player has hidden their stats.", muted());
        }

        ui.horizontal(|ui| {
            segmented(ui, &mut self.tracker.versus_all, &[(false, "This season"), (true, "Every season")]);
            segmented(ui, &mut self.tracker.versus_queue, &[(0, "All playlists"), (1, "Ranked Flex"), (2, "Ranked Solo/Duo")]);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(ghost_button("Close")).clicked() {
                    self.tracker.stop_comparing();
                }
                if ui.add(ghost_button("Someone else")).on_hover_text(tx("Choose another player to compare with")).clicked() {
                    self.tracker.picking = !self.tracker.picking;
                    self.tracker.pick.done();
                    self.tracker.pick.focus = true;
                }
            });
        });
        ui.add_space(GAP);
        if self.tracker.picking {
            self.versus_picker(ui, cfg, config, &a);
        }

        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (n, l) in figures.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
                let p = ui.painter();
                if n > 0 {
                    p.hline(r.x_range(), r.top(), Stroke::new(1.0_f32, line().gamma_multiply(0.6)));
                }
                let half = (r.width() * 0.10).clamp(62.0, 92.0);
                p.text(r.center(), Align2::CENTER_CENTER, ts(l.name), FontId::proportional(13.0), muted());
                let most = l.of[0].max(l.of[1]);
                for side in 0..2 {
                    let way = if side == 0 { -1.0 } else { 1.0 };
                    let ahead = l.ahead() == Some(side);
                    let edge = if side == 0 { r.left() + 74.0 } else { r.right() - 74.0 };
                    let start = r.center().x + way * half;
                    p.text(pos2(edge, r.center().y), if side == 0 { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER }, &l.said[side], FontId::new(18.0, display()), if ahead { ink() } else { muted() });
                    // Each bar starts at the middle and reaches towards its own player.
                    let full = (edge - start).abs() - 8.0;
                    let track = Rect::from_x_y_ranges(egui::Rangef::new(start.min(start + way * full), start.max(start + way * full)), egui::Rangef::new(r.center().y - 2.0, r.center().y + 4.0));
                    p.rect_filled(track, Rounding::same(3.0), line());
                    let reach = full * if most > 0.0 { (l.of[side] / most).clamp(0.0, 1.0) as f32 } else { 0.0 };
                    if reach > 2.0 {
                        let colour = if ahead || l.best == 0 { sides()[side] } else { lerp_color(pal().card, sides()[side], 0.42) };
                        p.rect_filled(Rect::from_x_y_ranges(egui::Rangef::new(start.min(start + way * reach), start.max(start + way * reach)), track.y_range()), Rounding::same(3.0), colour);
                    }
                }
            }
        });
        ui.add_space(GAP);

        // How often they met, when who the first one plays with is known already.
        let met = [("team", "with"), ("enemy", "against")].map(|(kind, _)| tracker::kept(&encounters_path(&known[0].id, kind)).and_then(|v| v.as_array().and_then(|l| l.iter().find(|e| e["profile"]["id"].as_str() == Some(&known[1].id)).map(|e| tracker::n(&e["count"])))));
        if met.iter().any(Option::is_some) {
            boxed(ui, "Matches together", Some(ts("over the last 90 days")), |ui| {
                stats(ui, 2, &[("On the same team", met[0].map_or_else(|| "\u{2013}".to_string(), num), String::new(), ink()), ("Against each other", met[1].map_or_else(|| "\u{2013}".to_string(), num), String::new(), ink())]);
            });
        }

        // Each season's highest rank, the two beside one another.
        let mut seasons: Vec<String> = both.iter().flat_map(|p| tracker::seasons_of(config, p)).collect();
        let started = |s: &String| config.and_then(|c| c["seasons"][s.as_str()]["started_at"].as_str()).unwrap_or("").to_string();
        seasons.sort_by_key(|s| std::cmp::Reverse(started(s)));
        seasons.dedup();
        let peak = |p: &Value, s: &str| -> Option<(String, f64)> {
            ["ranked_season_records", "ranked_solo_season_records", "legend_season_records"].iter().map(|k| &p[*k][s]).filter(|r| r["max_rank"].is_string() && tracker::n(&r["max_rank_points"]) > 0.0).max_by(|a, b| tracker::n(&a["max_rank_points"]).total_cmp(&tracker::n(&b["max_rank_points"]))).map(|r| (r["max_rank"].as_str().unwrap_or("").to_string(), tracker::n(&r["max_rank_points"])))
        };
        let rows: Vec<_> = seasons.iter().map(|s| (s, [peak(pa, s), peak(pb, s)])).filter(|(_, r)| r.iter().any(Option::is_some)).collect();
        if !rows.is_empty() {
            boxed(ui, "Highest rank, season by season", None, |ui| {
                for (n, (season, ranks)) in rows.iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
                    if n > 0 {
                        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, line().gamma_multiply(0.6)));
                    }
                    let of = |i: usize| ranks[i].as_ref().map_or(0.0, |x| x.1);
                    for side in 0..2 {
                        let left = side == 0;
                        let badge = Rect::from_center_size(pos2(if left { r.left() + 20.0 } else { r.right() - 20.0 }, r.center().y), vec2(38.0, 38.0));
                        let (at, by) = if left { (badge.right_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER) } else { (badge.left_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER) };
                        match &ranks[side] {
                            Some((rank, points)) => {
                                paint_rank(ui, badge, rank, Color32::WHITE);
                                let ahead = of(side) > of(1 - side);
                                ui.painter().text(at - vec2(0.0, 8.0), by, tracker::name(config, "ranks", rank), FontId::new(14.0, if ahead { semibold() } else { egui::FontFamily::Proportional }), if ahead { ink() } else { muted() });
                                ui.painter().text(at + vec2(0.0, 9.0), by, tf!("{} RP", num(*points)), FontId::proportional(12.0), if ahead { legible(sides()[side]) } else { faint() });
                            }
                            None => {
                                ui.painter().text(at, by, ts("Not ranked"), FontId::proportional(12.5), faint());
                            }
                        }
                    }
                    ui.painter().text(r.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, tracker::name(config, "seasons", season), FontId::new(13.5, semibold()), legible(season_tint(config, season)));
                    ui.painter().text(r.center() + vec2(0.0, 9.0), Align2::CENTER_CENTER, season_code(config, season), FontId::proportional(12.0), faint());
                }
            });
        }
    }

    /// The search bar that asks who to compare `with`.
    pub(super) fn versus_picker(&mut self, ui: &mut egui::Ui, cfg: &mut Config, config: Option<&Value>, with: &Player) {
        let mut close = false;
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(TALL);
                ui.label(din(plain(tf!("Compare {} with", with.username))).size(super::theme::SECTION).color(ink()));
                ui.add_space(8.0);
                let wide = (ui.available_width() - 110.0).clamp(220.0, 460.0);
                if let Some(Found::This(p) | Found::Compare(p)) = self.tracker.pick.show(ui, config, &mut cfg.tracker, For::Against, Some(with), wide) {
                    self.tracker.compare(with.clone(), p);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.add(ghost_button("Cancel")).clicked());
            });
        });
        ui.add_space(GAP);
        if close {
            self.tracker.picking = false;
            if self.tracker.versus.is_some() && self.tracker.tab != super::tracker_page::Tab::Versus {
                self.tracker.versus = None;
            }
        }
    }

    /// Asked once: which player is you. Everyone ranked stands under the question.
    pub(super) fn tracker_who(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, still: bool) {
        use super::tracker_charts::{skyline, Crowd};
        panel().inner_margin(egui::Margin::same(24.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(din(rt("Which player are you?")).size(27.0).color(ink()));
            ui.add_space(4.0);
            note(ui, "Your Ubisoft name, as it shows in Siege. Padloom looks it up on stats.cc and remembers it as yours: one player, until you unclaim it. Nothing else about you is sent anywhere.", muted());
            ui.add_space(12.0);
            let wide = ui.available_width().min(460.0);
            if let Some(Found::This(p) | Found::Compare(p)) = self.tracker.claim.show(ui, config, &mut cfg.tracker, For::Claim, None, wide) {
                if !still && cfg.tracker.claim(&p) {
                    self.tracker.claim.done();
                    self.tracker.tab = super::tracker_page::Tab::Mine;
                }
            }
            if let Some(crowd) = tracker::get(ctx, &super::tracker_page::crowd_path("pc", "ranked")).ready().and_then(Crowd::of) {
                ui.add_space(24.0);
                head(ui, "Everyone ranked this season", Some(tf!("{} players on PC", num(crowd.total))));
                skyline(ui, config, &crowd, None, vec2(ui.available_width(), 250.0), true, still);
            }
        });
        ui.add_space(GAP);
    }

    /// The top of the page: what it is, and looking a player up, at hand whatever tab is open.
    pub(super) fn tracker_top(&mut self, ui: &mut egui::Ui, cfg: &mut Config, config: Option<&Value>) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.heading(rt("Siege Tracker"));
                // The credit stats.cc asks for, on the same screen as its numbers.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(rt("Powered by").size(12.5).color(muted()));
                    ui.hyperlink_to(plain("stats.cc").size(12.5), tracker::SITE);
                    if tracker::busy() {
                        ui.add_space(4.0);
                        ui.add(egui::Spinner::new().size(12.0));
                    }
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let wide = (ui.available_width() - 20.0).clamp(260.0, 440.0);
                match self.tracker.find.show(ui, config, &mut cfg.tracker, For::Look, None, wide) {
                    Some(Found::This(p)) => self.tracker.show(cfg, p),
                    Some(Found::Compare(p)) => {
                        if let Some(me) = cfg.tracker.me() {
                            self.tracker.compare(me, p);
                        }
                    }
                    None => {}
                }
            });
        });
    }

    /// The button beside a player's name that sets them beside another: you, when you are
    /// known and this is someone else, and otherwise whoever is searched for next.
    pub(super) fn compare_button(&mut self, ui: &mut egui::Ui, cfg: &Config, who: &Player, me: bool) {
        match cfg.tracker.me().filter(|_| !me) {
            Some(own) => {
                if ui.add(primary_button("Compare with me")).on_hover_text(tx("Their stats beside yours")).clicked() {
                    self.tracker.compare(own, who.clone());
                }
            }
            None => {
                if ui.add(primary_button("Compare with\u{2026}")).on_hover_text(tx("Search for a player to set beside this one")).clicked() {
                    self.tracker.picking = !self.tracker.picking;
                    self.tracker.pick.done();
                    self.tracker.pick.focus = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn player(wins: u32, matches: u32, kills: u32, deaths: u32, points: u32) -> Value {
        json!({ "ranked_season_records": { "s": { "rank": "v7-gold-iv", "rank_points": points } }, "season_mode_records": { "s": { "ranked-bomb": { "matches": matches, "wins": wins, "losses": matches - wins, "kills": kills, "deaths": deaths, "assists": 10, "headshots": kills / 2, "abandons": 0 } } } })
    }

    #[test]
    fn a_short_list_answers_for_every_longer_name() {
        // Three found by "kryq" are all there are, so "Kryqp" is among them. Ten may not be all.
        assert!(holds("kryq", 3, "Kryqp") && holds("evs", 0, "cbevs9") && !holds("kry", MOST, "kryq"));
        // Letters taken away or changed can find others.
        assert!(!holds("kryqp", 1, "kryq") && !holds("kryqp", 1, "cbevs"));
        assert_eq!(search_path(2, "Some Name"), "/search?platform=xbox&username=some%20name");
        let finder = Finder { asked: Some((0, "Kryq".into())), ..Default::default() };
        assert!(finder.settled("kryq") && !finder.settled("kryqp"));
        assert!(!Finder { platform: 1, ..finder }.settled("kryq"));
    }

    #[test]
    fn the_better_figure_is_the_one_ahead() {
        let config = json!({ "modes": { "ranked-bomb": { "playlist": "ranked" } }, "seasons": { "s": { "started_at": "2026-12-01" } } });
        let (a, b) = (player(6, 10, 80, 50, 2600), player(5, 10, 80, 40, 2600));
        let of = lines(Some(&config), [&a, &b], Some("s"), Some("ranked"));
        let ahead = |name: &str| of.iter().find(|l| l.name == name).unwrap().ahead();
        assert_eq!((ahead("Win rate"), ahead("K/D"), ahead("Rank points"), ahead("Kills")), (Some(0), Some(1), None, None));
        // Every season together has no one figure of rank points.
        assert!(lines(Some(&config), [&a, &b], None, None).iter().all(|l| l.name != "Rank points"));
        // Leaving early is the one where less is better.
        let l = Line { name: "Matches left early", of: [5.0, 0.0], said: ["5.0%".into(), "0.0%".into()], best: -1 };
        assert_eq!(l.ahead(), Some(1));
    }
}
