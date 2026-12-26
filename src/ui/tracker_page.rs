//! The Tracker tab: Rainbow Six Siege stats from stats.cc, for you or any player you look up.
//! This file is the page, the home and a match opened up; a player's own page with its tabs is
//! in `tracker_profile`, finding and comparing players in `tracker_people`, the tables of
//! operators, maps and the leaderboard in `tracker_tables`, the charts in `tracker_charts`, the
//! look in `tracker_look`.

use super::theme::{figures, ghost_button, lerp_color, page_frame, page_scroll, pal, rt, toggle, ts, tx};
use super::tracker_charts::*;
use super::tracker_look::*;
use super::tracker_people::{portrait, Finder};
use super::App;
use crate::lang::meant;
use crate::model::{Config, Player};
use crate::tracker::{self, Answer};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    Home,
    Board,
    /// The claimed player's own page.
    Mine,
    /// The page of someone looked up.
    Player,
    /// Two players side by side.
    Versus,
}

/// The tabs of a player's own page.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Part {
    #[default]
    Home,
    Matches,
    Seasons,
    Encounters,
    Operators,
    Maps,
}

/// What the page remembers while the app is open.
#[derive(Default)]
pub(super) struct Ui {
    pub(super) tab: Tab,
    /// Someone looked up, with a tab of their own beside yours.
    pub(super) viewing: Option<Player>,
    /// The two being compared.
    pub(super) versus: Option<[Player; 2]>,
    pub(super) versus_all: bool,
    pub(super) versus_queue: usize,
    /// Whether the search for who to compare with is open.
    pub(super) picking: bool,
    /// The search at the top, the one for a comparison and the one that asks who you are.
    pub(super) find: Finder,
    pub(super) pick: Finder,
    pub(super) claim: Finder,
    /// The season and playlist the home is for; none is the current season and every playlist.
    season: Option<String>,
    playlist: Option<String>,
    /// The leaderboard's game mode, what it is by, whose players, which region and which page.
    pub(super) board_mode: Option<String>,
    pub(super) board_stat: Option<String>,
    pub(super) board_platform: usize,
    pub(super) board_region: Option<String>,
    pub(super) board_page: usize,
    /// Which ranked queue a profile's cards and its chart are of, and how its ranks of old are shown.
    pub(super) queue: usize,
    pub(super) final_ranks: bool,
    pub(super) every_rank: bool,
    pub(super) tall_chart: bool,
    /// How far back the line of figures over the matches reaches.
    pub(super) window: usize,
    /// What the operators and maps are sorted by, and which side is shown.
    pub(super) operator_side: usize,
    pub(super) chart_side: usize,
    pub(super) operator_sort: usize,
    pub(super) map_sort: usize,
    pub(super) hide_empty: bool,
    pub(super) encounters: usize,
    /// The after-match card was asked for, to see it.
    preview: bool,
    /// Whose page was last drawn, and what was chosen on it: starts again with another player.
    shown: Option<Player>,
    pub(super) here: Here,
    /// Dev aid: a snapshot has been posed.
    posed: bool,
}

/// What is chosen on one player's page.
#[derive(Default)]
pub(super) struct Here {
    pub(super) part: Part,
    /// The match that is open in the list, whose matches are listed, and how many pages of
    /// older ones have been asked for.
    pub(super) open_match: Option<String>,
    pub(super) match_playlist: Option<String>,
    pub(super) match_kind: usize,
    pub(super) older: usize,
    /// The season the season table has open.
    pub(super) season: Option<String>,
    pub(super) season_playlist: Option<String>,
    /// The operators' and maps' season (none is the current one, an empty name every one),
    /// playlist and map, and what is typed to find a map.
    pub(super) table_season: Option<String>,
    pub(super) table_playlist: Option<String>,
    pub(super) table_map: Option<String>,
    pub(super) map_query: String,
    /// Unclaiming was pressed once, and waits to be confirmed.
    pub(super) letting_go: bool,
}

impl Ui {
    /// Opens a player's page: your own when it is you.
    pub(super) fn show(&mut self, cfg: &mut Config, p: Player) {
        self.here = Here::default();
        self.shown = Some(p.clone());
        self.picking = false;
        self.find.done();
        if cfg.tracker.me().is_some_and(|me| me.is(&p)) {
            self.tab = Tab::Mine;
        } else {
            cfg.tracker.looked_at(&p);
            self.viewing = Some(p);
            self.tab = Tab::Player;
        }
    }

    /// Sets two players side by side.
    pub(super) fn compare(&mut self, a: Player, b: Player) {
        if a.is(&b) {
            return;
        }
        self.versus = Some([a, b]);
        self.picking = false;
        self.pick.done();
        self.find.done();
        self.tab = Tab::Versus;
    }

    pub(super) fn stop_comparing(&mut self) {
        self.versus = None;
        self.picking = false;
        self.tab = if self.viewing.is_some() { Tab::Player } else { Tab::Mine };
    }

    /// Opens one part of a page of the claimed player's.
    fn mine(&mut self, part: Part) {
        self.tab = Tab::Mine;
        self.here.part = part;
    }
}

pub(super) const PLATFORMS: [(&str, &str); 3] = [("pc", "PC"), ("playstation", "PlayStation"), ("xbox", "Xbox")];

/// Whether Siege is on this PC, so the tab is worth showing. Looked up once.
pub(super) fn siege_installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| crate::games::installed().iter().any(|g| g.name.to_lowercase().contains("rainbow six")))
}

/// What an answer is doing, said in place of it. True when there is something to show.
pub(super) fn waiting(ui: &mut egui::Ui, answer: &Answer) -> bool {
    match answer {
        Answer::Ready(_) => true,
        Answer::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(rt("Asking stats.cc").size(12.5).color(muted()));
            });
            false
        }
        Answer::Problem(why) => {
            note(ui, why.clone(), gold());
            false
        }
    }
}

/// A mode's name as a player knows it: its playlist, and the mode when the lists have it.
pub(super) fn mode_label(config: Option<&Value>, mode: &str) -> (String, String) {
    match config.and_then(|c| c["modes"][mode]["playlist"].as_str()) {
        Some(playlist) => (tracker::name(config, "playlists", playlist), tracker::name(config, "modes", mode)),
        None => (tracker::name(config, "modes", mode.rsplit('_').next().unwrap_or(mode)), String::new()),
    }
}

/// How far through a rank a player is: the share, the points still to go, and the next rank.
pub(super) fn progress<'a>(config: Option<&'a Value>, season: &str, rank: &str, points: f64) -> Option<(f64, f64, &'a str)> {
    let config = config?;
    let list = config["seasons"][season]["ranks"].as_array()?;
    let next = list.get(list.iter().position(|r| r.as_str() == Some(rank))? + 1)?.as_str()?;
    let (lo, hi) = (config["ranks"][rank]["min_points"].as_f64()?, config["ranks"][rank]["max_points"].as_f64()?);
    (hi > lo && next != "legend-division" && points >= lo).then(|| (((points - lo) / (hi + 1.0 - lo)).clamp(0.0, 1.0), (hi + 1.0 - points).max(0.0), next))
}

/// A stretch of time in hours and minutes.
pub(super) fn hours(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round();
    // Of hundreds of hours, nobody counts the minutes.
    if minutes >= 6000.0 {
        return tf!("{} h", num((minutes / 60.0).round()));
    }
    if minutes >= 60.0 { tf!("{} h {} min", num((minutes / 60.0).floor()), num(minutes % 60.0)) } else { tf!("{} min", num(minutes)) }
}

/// The matches of a list gathered by the day they ended, oldest first: the day, how many
/// matches, and the kills and deaths in them.
fn by_day(list: &[Value]) -> Vec<(String, f64, f64, f64)> {
    let mut days = std::collections::BTreeMap::<String, (f64, f64, f64)>::new();
    for m in list {
        let Some(day) = m["ended_at"].as_str().and_then(|t| t.get(..10)) else { continue };
        let d = days.entry(day.to_string()).or_default();
        d.0 += 1.0;
        d.1 += tracker::n(&m["player_summary"]["kills"]);
        d.2 += tracker::n(&m["player_summary"]["deaths"]);
    }
    days.into_iter().map(|(day, d)| (day, d.0, d.1, d.2)).collect()
}

/// What the overview's blocks are all about: the player, the season and playlist chosen.
pub(super) struct Seen<'a> {
    pub(super) config: Option<&'a Value>,
    pub(super) profile: &'a Value,
    pub(super) id: &'a str,
    pub(super) season: String,
    pub(super) playlist: Option<String>,
    pub(super) when: (u8, u8),
    /// Each ranked playlist's own record for the season.
    pub(super) ranks: [(&'static str, &'a Value); 3],
    pub(super) totals: tracker::Totals,
    /// The same for the season before, when there was one.
    pub(super) before: Option<tracker::Totals>,
}

/// Whose ranked players to set someone among: the lists keep PC and the consoles apart.
pub(super) fn crowd_path(platform: &str, playlist: &str) -> String {
    format!("/distribution/ranks?platform={}&playlist={playlist}", match platform { "pc" | "all" => platform, _ => "console" })
}

/// Of a season's three queues, the one the player stands highest in: its record and playlist.
pub(super) fn best_queue<'a>(profile: &'a Value, season: &str) -> Option<(&'a Value, &'static str)> {
    [("ranked_season_records", "ranked"), ("ranked_solo_season_records", "ranked-solo"), ("legend_season_records", "legend-division")]
        .iter()
        .map(|(k, playlist)| (&profile[*k][season], *playlist))
        .filter(|(r, _)| r["rank"].is_string())
        .max_by(|a, b| tracker::n(&a.0["rank_points"]).total_cmp(&tracker::n(&b.0["rank_points"])))
}

/// One headline figure, with whether it is up or down on the season before.
fn headline(ui: &mut egui::Ui, width: f32, label: &str, value: String, colour: Color32, now: f64, before: Option<(f64, String)>) {
    ui.allocate_ui_with_layout(vec2(width, 60.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add(egui::Label::new(rt(label).size(12.5).color(muted())).truncate());
        ui.label(din(plain(value)).size(27.0).color(colour));
        if let Some((was, said)) = before {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if (now - was).abs() > 1e-9 {
                    let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
                    arrow(ui.painter(), r.center(), now > was, if now > was { win() } else { loss() });
                }
                ui.add(egui::Label::new(plain(tf!("{} last season", said)).size(12.0).color(faint())).truncate());
            });
        }
    });
}

/// How a list of matches went, in the row above its chart: what the two colours are and how
/// many of each, the kills to deaths, and the rank points.
fn tally(ui: &mut egui::Ui, list: &[Value]) {
    let count = |what: &str| list.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some(what)).count();
    let sum = |k: &str| list.iter().map(|m| tracker::n(&m["player_summary"][k])).sum::<f64>();
    let rp: f64 = list.iter().filter_map(session_of).filter_map(gained).sum();
    let kd = tracker::ratio(sum("kills"), sum("deaths"));
    ui.spacing_mut().item_spacing.x = 6.0;
    // Given right to left.
    ui.label(din(plain(tf!("{} RP", signed(rp)))).size(15.0).color(way_colour(rp)));
    ui.add_space(12.0);
    ui.label(din(plain(format!("{kd:.2}"))).size(15.0).color(kd_colour(kd)));
    ui.label(plain("K/D").size(12.5).color(muted()));
    for (text, colour) in [(tf!("{} lost", count("loss")), loss()), (tf!("{} won", count("win")), win())] {
        ui.add_space(12.0);
        ui.label(plain(text).size(12.5).color(ink()));
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().rect_filled(r, Rounding::same(3.0), colour);
    }
}

/// The latest matches side by side, open on the page. Says which one was clicked.
fn form(ui: &mut egui::Ui, config: Option<&Value>, list: &[Value]) -> Option<String> {
    ui.horizontal(|ui| {
        ui.label(din(plain(tf!("Latest {} matches", list.len()))).size(super::theme::SECTION).color(ink()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| tally(ui, list));
    });
    ui.add_space(2.0);
    let clicked = form_chart(ui, config, list);
    ui.add_space(GAP);
    clicked
}

/// Where the relay has a player's operators or maps, for a season, a playlist and a map. The
/// same question is always written the same way, so its answer is asked for once.
pub(super) fn part_path(id: &str, part: &str, season: Option<&str>, playlist: Option<&str>, map: Option<&str>) -> String {
    let asked: Vec<String> = [("map", map), ("playlist", playlist), ("season", season)].into_iter().filter_map(|(k, v)| v.filter(|v| !v.is_empty()).map(|v| format!("{k}={v}"))).collect();
    format!("/profile/{id}/{part}{}{}", if asked.is_empty() { "" } else { "?" }, asked.join("&"))
}

/// Who a player has met: the relay's address for it, one for each kind.
pub(super) fn encounters_path(id: &str, kind: &str) -> String {
    let only = if kind.is_empty() { String::new() } else { format!("&type={kind}") };
    format!("/profile/{id}/encounters?limit=40{only}")
}

/// A playlist's name. Since ranked was split in two, its first half goes by a name of its own.
pub(super) fn playlist_name(config: Option<&Value>, slug: &str) -> String {
    if slug == "ranked" && config.is_some_and(|c| c["playlists"]["ranked-solo"].is_object()) { crate::ranks::Playlist::RankedFlex.name().to_string() } else { tracker::name(config, "playlists", slug) }
}

/// A player's part in a match, as tags: an ace, several kills in a round and how often, a clutch.
fn feats(me: &Value) -> Vec<(String, Color32)> {
    let g = |k: &str| tracker::n(&me[k]);
    let times = |what: String, n: f64| if n > 1.0 { format!("{what} \u{00D7}{n:.0}") } else { what };
    let mut out = Vec::new();
    for (key, what, colour) in [("kills_5k", ts("Ace"), gold()), ("kills_4k", "4K".to_string(), gold()), ("kills_3k", "3K".to_string(), accent())] {
        if g(key) > 0.0 {
            out.push((times(what, g(key)), colour));
        }
    }
    if let Some(n) = (1..=5).rev().find(|i| g(&format!("clutch_1v{i}_wins")) > 0.0) {
        out.push((format!("1v{n}"), win()));
    }
    out
}

/// One match in a list, whichever tab it is on: washed in the colour of how it went, with the
/// map, the score and what stood out, the rank it left the player at, and their own figures.
pub(super) fn match_row(ui: &mut egui::Ui, config: Option<&Value>, m: &Value, open: bool) -> egui::Response {
    let me = &m["player_summary"];
    let g = |k: &str| tracker::n(&me[k]);
    let outcome = me["outcome"].as_str().unwrap_or("");
    let tint = outcome_colour(outcome);
    let (kills, deaths) = (g("kills"), g("deaths"));
    let kd = tracker::ratio(kills, deaths);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
    let lit = if open || response.hovered() { 0.07 } else { 0.0 };
    let card = pal().card;
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    gradient(&p, rect, 10.0, |x, _| lerp_color(card, tint, lit + 0.07 + 0.13 * (1.0 - x / 0.6).max(0.0)));
    p.rect_stroke(rect.shrink(0.5), Rounding::same(10.0), Stroke::new(1.0_f32, lerp_color(line(), tint, if open { 0.6 } else { 0.35 })));
    // A solid edge at the left, as round as the box is.
    let edge = Rect::from_min_size(rect.min, vec2(4.0, rect.height()));
    p.with_clip_rect(edge.intersect(p.clip_rect())).rect_filled(rect, Rounding::same(10.0), tint);

    let across = |share: f32| rect.left() + rect.width() * share;
    let wide = rect.width() >= 620.0;
    // Which mode, which map and how long ago.
    let (name, kind) = mode_label(config, m["mode"].as_str().unwrap_or(""));
    let name = m["playlist"].as_str().map_or(name, |s| playlist_name(config, s));
    let area = Rect::from_min_max(pos2(rect.left() + 18.0, rect.top()), pos2(across(if wide { 0.38 } else { 0.42 }), rect.bottom()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
    c.set_clip_rect(area.intersect(ui.clip_rect()));
    c.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(13.0);
        ui.add(egui::Label::new(plain(if kind.is_empty() { name } else { format!("{name} / {kind}") }).size(12.0).color(muted())).truncate());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(bold(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or("")))).size(15.0).color(ink()));
            let mut told = tracker::ago(m["ended_at"].as_str().unwrap_or(""));
            if !matches!(outcome, "win" | "loss") {
                told = format!("{told}   {}", tracker::name(config, "profile_match_outcomes", outcome));
            }
            ui.add(egui::Label::new(plain(told).size(12.0).color(faint())).truncate());
        });
    });

    // The score, and under it what stood out.
    let mid = across(if wide { 0.49 } else { 0.55 });
    let tags = feats(me);
    let y = rect.center().y - if tags.is_empty() { 0.0 } else { 12.0 };
    p.text(pos2(mid, y), Align2::CENTER_CENTER, score_of(m), FontId::new(21.0, super::theme::display()), if matches!(outcome, "win" | "loss") { legible(tint) } else { muted() });
    if !tags.is_empty() {
        let laid: Vec<_> = tags.into_iter().map(|(text, colour)| (p.layout_no_wrap(text, FontId::new(11.5, super::theme::semibold()), colour), colour)).collect();
        let whole: f32 = laid.iter().map(|(g, _)| g.size().x + 12.0).sum::<f32>() + 4.0 * (laid.len() as f32 - 1.0);
        let mut x = mid - whole / 2.0;
        for (text, colour) in laid {
            let r = Rect::from_min_size(pos2(x, rect.center().y + 5.0), text.size() + vec2(12.0, 4.0));
            p.rect_filled(r, Rounding::same(5.0), colour.gamma_multiply(0.16));
            x = r.right() + 4.0;
            p.galley(r.min + vec2(6.0, 2.0), text, colour);
        }
    }

    // The rank it left them at, and what it gave or took.
    if let (true, Some(s)) = (wide, session_of(m)) {
        let badge = Rect::from_center_size(pos2(across(0.645), rect.center().y), vec2(42.0, 42.0));
        paint_rank(ui, badge, s["rank"].as_str().unwrap_or(""), Color32::WHITE);
        let points = p.text(badge.right_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, num(tracker::n(&s["rank_points"])), FontId::new(17.0, super::theme::display()), ink());
        if let Some(rp) = gained(s).filter(|rp| *rp != 0.0) {
            let text = p.layout_no_wrap(signed(rp), FontId::new(13.0, super::theme::semibold()), way_colour(rp));
            let r = Rect::from_min_size(pos2(points.right() + 7.0, rect.center().y - text.size().y / 2.0 - 2.0), text.size() + vec2(12.0, 4.0));
            p.rect(r, Rounding::same(6.0), way_colour(rp).gamma_multiply(0.13), Stroke::new(1.0_f32, way_colour(rp).gamma_multiply(0.45)));
            p.galley(r.min + vec2(6.0, 2.0), text, way_colour(rp));
        }
    }

    // Their own figures, and the way in.
    let right = rect.right() - 40.0;
    p.text(pos2(right, rect.center().y - 9.0), Align2::RIGHT_CENTER, format!("{} / {} / {}", num(kills), num(deaths), num(g("assists"))), FontId::new(17.0, super::theme::display()), ink());
    p.text(pos2(right, rect.center().y + 11.0), Align2::RIGHT_CENTER, format!("{kd:.2} K/D"), FontId::proportional(12.0), kd_colour(kd));
    let tip = pos2(rect.right() - 20.0, rect.center().y);
    let shape = if open { [vec2(-4.5, -2.2), vec2(0.0, 2.2), vec2(4.5, -2.2)] } else { [vec2(-2.2, -4.5), vec2(2.2, 0.0), vec2(-2.2, 4.5)] };
    p.add(egui::Shape::line(shape.map(|v| tip + v).to_vec(), Stroke::new(1.6_f32, muted())));
    let long = tracker::length(m["started_at"].as_str().unwrap_or(""), m["ended_at"].as_str().unwrap_or(""));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if open || long.is_empty() { response } else { response.on_hover_text(tf!("Took {}. Click for both teams and every round", long)) }
}

impl App {
    pub(super) fn tracker_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let still = self.snapshot.is_some();
        // Dev aid: a snapshot poses as a player; what is set for it is put back at the end, so
        // nothing of the pose is ever saved.
        let real = still.then(|| cfg.tracker.clone());
        if still {
            self.tracker_pose(cfg);
        }
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            dress(ui);
            let config = tracker::get(ctx, "/config");
            let config = config.ready().cloned();
            let config = config.as_ref();
            self.tracker_top(ui, cfg, config);
            ui.add_space(8.0);

            let me = cfg.tracker.me();
            let mut names = vec![(Tab::Home, ts(meant("Home", "Home page")), Glyph::Home), (Tab::Board, ts("Leaderboard"), Glyph::Bars)];
            if me.is_some() {
                names.push((Tab::Mine, ts("My Profile"), Glyph::Person));
            }
            if let Some(p) = &self.tracker.viewing {
                names.push((Tab::Player, p.username.clone(), Glyph::Person));
            }
            if self.tracker.versus.is_some() {
                names.push((Tab::Versus, ts("Compare"), Glyph::Versus));
            }
            if !names.iter().any(|n| n.0 == self.tracker.tab) {
                self.tracker.tab = Tab::Home;
            }
            // The tabs stay where they are while the page under them scrolls.
            tabs(ui, &mut self.tracker.tab, &names);

            // What was chosen on one player's page is not carried over to another's.
            let who = match self.tracker.tab {
                Tab::Home | Tab::Mine => me.clone(),
                Tab::Player => self.tracker.viewing.clone(),
                _ => None,
            };
            if let Some(p) = &who {
                if !self.tracker.shown.as_ref().is_some_and(|s| s.is(p)) {
                    self.tracker.here = Here::default();
                    self.tracker.picking = false;
                }
                self.tracker.shown = Some(p.clone());
            }

            page_scroll(ui, |ui| {
                ui.add_space(GAP);
                match (self.tracker.tab, &who) {
                    (Tab::Board, _) => {
                        let mine = me.as_ref().map(|p| tracker::get(ctx, &tracker::path_of(p)));
                        self.tracker_board(ui, ctx, cfg, config, mine.as_ref().and_then(Answer::ready), still);
                    }
                    (Tab::Versus, _) => self.tracker_versus(ui, ctx, cfg, config),
                    (tab, Some(who)) => {
                        let answer = tracker::get(ctx, &tracker::path_of(who));
                        let profile = answer.ready();
                        // Their name, level and picture change now and then: what is kept keeps up.
                        let fresh = profile.and_then(tracker::player_of);
                        if let Some(p) = &fresh {
                            if tab == Tab::Player {
                                if self.tracker.viewing.as_ref() != Some(p) {
                                    self.tracker.viewing = Some(p.clone());
                                    cfg.tracker.looked_at(p);
                                }
                            } else if cfg.tracker.me().as_ref() != Some(p) {
                                cfg.tracker.know(p);
                            }
                        }
                        let who = fresh.as_ref().unwrap_or(who);
                        if tab == Tab::Home {
                            match profile {
                                Some(profile) => self.tracker_home(ui, ctx, cfg, config, profile, who, still),
                                None => {
                                    waiting(ui, &answer);
                                    ui.add_space(GAP);
                                }
                            }
                        } else {
                            self.tracker_person(ui, ctx, cfg, config, &answer, who, tab == Tab::Mine);
                        }
                    }
                    _ => self.tracker_who(ui, ctx, cfg, config, still),
                }
                ui.add_space(4.0);
                note(ui, "Rainbow Six Siege stats for you or any player: seasons, finished matches, operators and maps. stats.cc has a match a minute or two after it ends, not while it is played.", faint());
                ui.add_space(6.0);
            });
        });
        if let Some(real) = real {
            cfg.tracker = real;
        }
    }

    /// Dev aid: PADLOOM_SNAPSHOT_TRACKER="pc|Name|matches||mine" poses a snapshot as that player
    /// on that tab. The fourth part is a match to open or a name to search for; without "mine"
    /// the player is someone looked up. A sixth is which stretch of time the figures over the
    /// matches are of, by its number.
    fn tracker_pose(&mut self, cfg: &mut Config) {
        let Ok(pose) = std::env::var("PADLOOM_SNAPSHOT_TRACKER") else { return };
        let parts: Vec<&str> = pose.split('|').collect();
        let part = |n: usize| parts.get(n).copied().unwrap_or("");
        let who = Player { platform: part(0).to_string(), username: part(1).to_string(), ..Default::default() };
        let other = |name: &str, level: u32| Player { platform: "pc".into(), username: name.into(), level, ..Default::default() };
        let mine = part(4) == "mine";
        cfg.tracker.unclaim();
        cfg.tracker.recent = vec![other("Nordwind", 184), other("Rook.main", 96), other("tachanka_lmg", 412)];
        if part(2) != "who" {
            cfg.tracker.claim(&if mine { who.clone() } else { other("Nordwind", 184) });
        }
        if std::mem::replace(&mut self.tracker.posed, true) {
            return;
        }
        let t = &mut self.tracker;
        if !mine && part(2) != "who" {
            t.viewing = Some(who.clone());
        }
        t.shown = Some(who.clone());
        t.window = part(5).parse().unwrap_or(0);
        let on = |part: Part| (if mine { Tab::Mine } else { Tab::Player }, part);
        (t.tab, t.here.part) = match part(2) {
            "profile" => on(Part::Home),
            "matches" => on(Part::Matches),
            "seasons" => on(Part::Seasons),
            "encounters" => on(Part::Encounters),
            "operators" => on(Part::Operators),
            "maps" => on(Part::Maps),
            "leaderboard" => (Tab::Board, Part::Home),
            "compare" => (Tab::Versus, Part::Home),
            _ => (Tab::Home, Part::Home),
        };
        match part(2) {
            "compare" => t.versus = Some([who, other("Nordwind", 184)]),
            "search" => {
                t.find.query = part(3).to_string();
                t.find.asked = (!part(3).is_empty()).then(|| (0, part(3).to_string()));
                t.find.open = true;
                t.find.platforms = true;
            }
            "pick" => {
                t.tab = Tab::Mine;
                t.picking = true;
                t.pick.open = true;
            }
            _ => t.here.open_match = Some(part(3).to_string()).filter(|m| !m.is_empty()),
        }
    }

    /// The season the page is showing: the one picked, or the one being played.
    pub(super) fn chosen_season(&self, config: Option<&Value>, profile: &Value) -> Option<String> {
        let seasons = tracker::seasons_of(config, profile);
        let current = tracker::current_season(config).filter(|s| seasons.contains(s)).or_else(|| seasons.first().cloned());
        self.tracker.season.clone().filter(|s| seasons.contains(s)).or(current)
    }

    /// You, in the light of your rank: how far it is to the next one, where you stand among
    /// everyone ranked, and the season's headline figures.
    fn tracker_hero(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen, who: &Player, (seasons, playlists): (&[String], &[String]), still: bool) {
        let (config, profile) = (seen.config, seen.profile);
        let best = best_queue(profile, &seen.season);
        let rank = best.and_then(|(r, _)| r["rank"].as_str()).unwrap_or("");
        let points = best.map_or(0.0, |(r, _)| tracker::n(&r["rank_points"]));
        let tier = rank_tint(config, rank);

        let wide = ui.available_width() >= 820.0;
        const EDGE: f32 = 24.0;
        let top_h = 168.0;
        let foot_h = if wide { 84.0 } else { 128.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), top_h + foot_h), Sense::hover());
        let picture = Rect::from_center_size(pos2(rect.left() + EDGE + 58.0, rect.top() + top_h / 2.0), vec2(116.0, 116.0));
        let card = pal().card;
        gradient(ui.painter(), rect, 14.0, |x, _| lerp_color(card, tier, 0.13 * (1.0 - x / 0.8).max(0.0)));
        glow(&ui.painter().with_clip_rect(rect.shrink(1.0).intersect(ui.clip_rect())), picture.center(), 176.0, tier, if pal().light { 0.34 } else { 0.42 });
        ui.painter().rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, lerp_color(line(), tier, 0.35)));
        portrait(ui, picture, who, Some(if rank.is_empty() { line() } else { tier }));

        // Where they stand among everyone, at the right.
        let mut left_end = rect.right() - EDGE;
        if let (true, Some((_, playlist))) = (wide, best) {
            if tracker::current_season(config).as_deref() == Some(seen.season.as_str()) && playlist != "legend-division" {
                let crowd = tracker::get(ctx, &crowd_path(&who.platform, playlist));
                if let Some((crowd, at)) = crowd.ready().and_then(Crowd::of).and_then(|c| c.place(rank).map(|at| (c, at))) {
                    let w = (rect.width() * 0.40).clamp(330.0, 460.0);
                    let area = Rect::from_min_max(pos2(rect.right() - EDGE - w, rect.top() + 18.0), pos2(rect.right() - EDGE, rect.top() + top_h));
                    let mut r = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
                    r.spacing_mut().item_spacing.y = 0.0;
                    r.horizontal(|ui| {
                        ui.label(din(plain(top_text(crowd.top(at)))).size(22.0).color(ink()));
                        ui.label(plain(tf!("of {} ranked players", num(crowd.total))).size(12.5).color(muted()));
                    });
                    let room = r.available_height();
                    skyline(&mut r, config, &crowd, Some((rank, &ts("You're here"))), vec2(w, room), false, still);
                    left_end = area.left() - 24.0;
                }
            }
        }

        // Who, their rank, and the way to the rest.
        let area = Rect::from_min_max(pos2(picture.right() + 22.0, rect.top()), pos2(left_end, rect.top() + top_h));
        let mut l = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
        l.set_clip_rect(area.intersect(ui.clip_rect()));
        l.spacing_mut().item_spacing.y = 5.0;
        l.add_space(14.0);
        l.add(egui::Label::new(din(plain(tf!("Welcome back, {}", who.username))).size(29.0).color(ink())).truncate());
        if !rank.is_empty() {
            l.horizontal(|ui| {
                rank_badge(ui, config, rank, 30.0);
                ui.label(din(plain(tracker::name(config, "ranks", rank))).size(18.0).color(legible(tier)));
                ui.label(din(plain(tf!("{} RP", num(points)))).size(18.0).color(ink()));
            });
        }
        if let Some((share, to_go, next)) = progress(config, &seen.season, rank, points) {
            l.horizontal(|ui| {
                let width = (ui.available_width() * 0.5).clamp(90.0, 210.0);
                bar(ui, width, share, tier);
                ui.add(egui::Label::new(plain(tf!("{} RP to {}", num(to_go), tracker::name(config, "ranks", next))).size(12.5).color(muted())).truncate());
            });
        }
        if let Some(at) = profile["last_played_at"].as_str() {
            l.add(egui::Label::new(plain(tf!("last played {}", tracker::ago(at))).size(12.5).color(muted())).truncate());
        }
        l.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if quiet(ui, "Open my profile").clicked() {
                self.tracker.mine(Part::Home);
            }
            if quiet(ui, "Refresh").on_hover_text(tx("Asks stats.cc again. Its own numbers change a minute or two after a match ends")).clicked() {
                tracker::forget(who);
            }
        });

        // The season in four figures, and the choice of which season that is.
        let foot = Rect::from_min_max(pos2(rect.left() + EDGE, rect.top() + top_h), pos2(rect.right() - EDGE, rect.bottom()));
        ui.painter().hline(rect.shrink(1.0).x_range(), foot.top(), Stroke::new(1.0_f32, lerp_color(line(), tier, 0.15)));
        let (t, b) = (seen.totals, seen.before);
        let per_match = |t: &tracker::Totals| tracker::ratio(t.kills, t.matches);
        let four = [
            ("Matches played", num(t.matches), ink(), t.matches, b.map(|b| (b.matches, num(b.matches)))),
            ("Win rate", pct(t.win_rate()), rate_colour(t.win_rate()), t.win_rate(), b.map(|b| (b.win_rate(), pct(b.win_rate())))),
            ("K/D", format!("{:.2}", t.kd()), kd_colour(t.kd()), t.kd(), b.map(|b| (b.kd(), format!("{:.2}", b.kd())))),
            ("Kills per match", format!("{:.1}", per_match(&t)), ink(), per_match(&t), b.map(|b| (per_match(&b), format!("{:.1}", per_match(&b))))),
        ];
        let room = if wide { foot.width() - 390.0 } else { foot.width() };
        let mut f = ui.new_child(egui::UiBuilder::new().max_rect(foot.with_max_x(foot.left() + room).translate(vec2(0.0, 9.0))).layout(Layout::left_to_right(Align::Min)));
        f.spacing_mut().item_spacing.x = 12.0;
        for (label, value, colour, now, was) in four {
            headline(&mut f, ((room - 36.0) / 4.0).min(150.0), label, value, colour, now, was);
        }
        let area = if wide { foot.with_min_x(foot.right() - 380.0) } else { foot.with_min_y(foot.bottom() - 48.0) };
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(if wide { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) }));
        self.season_pickers(&mut c, seen, seasons, playlists);
    }

    /// What the overview and the profile are about: the season and playlist chosen, with the
    /// seasons and the playlists there are to choose from.
    pub(super) fn tracker_seen<'a>(&self, config: Option<&'a Value>, profile: &'a Value, id: &'a str) -> Option<(Seen<'a>, Vec<String>, Vec<String>)> {
        let seasons = tracker::seasons_of(config, profile);
        let season = self.chosen_season(config, profile)?;
        // The playlists this player has anything in that season.
        let mut playlists: Vec<String> = profile["season_mode_records"][&season].as_object().into_iter().flatten().filter_map(|(mode, _)| config?["modes"][mode.as_str()]["playlist"].as_str().map(str::to_string)).collect();
        playlists.sort();
        playlists.dedup();
        let playlist = self.tracker.playlist.clone().filter(|p| playlists.contains(p));
        let seen = self.tracker_season(config, profile, id, &season, playlist)?;
        Some((seen, seasons, playlists))
    }

    /// One season of a player's, in one playlist or in all of them.
    pub(super) fn tracker_season<'a>(&self, config: Option<&'a Value>, profile: &'a Value, id: &'a str, season: &str, playlist: Option<String>) -> Option<Seen<'a>> {
        let seasons = tracker::seasons_of(config, profile);
        let season = seasons.iter().find(|s| *s == season)?.clone();
        // Each playlist keeps its own record. Which playlists a season had comes from the rank registry.
        use crate::ranks::Playlist;
        let when = config.map_or((0, 0), |c| (tracker::n(&c["seasons"][&season]["year"]) as u8, tracker::n(&c["seasons"][&season]["season"]) as u8));
        let split = crate::ranks::available_playlists(when.0, when.1, None).contains(&Playlist::RankedFlex);
        let ranks = [
            (if split { Playlist::RankedFlex } else { Playlist::Ranked }.name(), &profile["ranked_season_records"][&season]),
            (Playlist::RankedSoloDuo.name(), &profile["ranked_solo_season_records"][&season]),
            (Playlist::Legend.name(), &profile["legend_season_records"][&season]),
        ];
        let totals = tracker::totals(config, profile, &season, playlist.as_deref());
        let before = seasons.iter().position(|s| *s == season).and_then(|i| seasons.get(i + 1)).map(|s| tracker::totals(config, profile, s, playlist.as_deref())).filter(|b| b.matches > 0.0);
        Some(Seen { config, profile, id, season, playlist, when, ranks, totals, before })
    }

    /// The season and the playlist, to choose.
    fn season_pickers(&mut self, ui: &mut egui::Ui, seen: &Seen, seasons: &[String], playlists: &[String]) {
        roomy(ui);
        let of = |s: &str| format!("{} {}", season_code(seen.config, s), tracker::name(seen.config, "seasons", s));
        // The season stands first and the playlist after it, from whichever side the row is laid.
        let from_right = ui.layout().prefer_right_to_left();
        for playlist in [from_right, !from_right] { if playlist {
        egui::ComboBox::from_id_salt("tracker-playlist").width(150.0).selected_text(seen.playlist.as_deref().map_or_else(|| rt("All playlists"), |p| plain(tracker::name(seen.config, "playlists", p)))).show_ui(ui, |ui| {
            if ui.selectable_label(seen.playlist.is_none(), rt("All playlists")).clicked() {
                self.tracker.playlist = None;
            }
            for p in playlists {
                if ui.selectable_label(seen.playlist.as_ref() == Some(p), plain(tracker::name(seen.config, "playlists", p))).clicked() {
                    self.tracker.playlist = Some(p.clone());
                }
            }
        });
        } else {
        egui::ComboBox::from_id_salt("tracker-season").width(180.0).selected_text(plain(of(&seen.season))).show_ui(ui, |ui| {
            for s in seasons {
                if ui.selectable_label(*s == seen.season, plain(of(s))).clicked() {
                    self.tracker.season = Some(s.clone());
                }
            }
        });
        } }
    }

    #[allow(clippy::too_many_arguments)]
    /// The home: how it has been going lately, and with what.
    fn tracker_home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, profile: &Value, who: &Player, still: bool) {
        let id = profile["id"].as_str().unwrap_or("");
        let Some((seen, seasons, playlists)) = self.tracker_seen(config, profile, id) else {
            return note(ui, "stats.cc has no matches for this player yet.", muted());
        };
        self.tracker_hero(ui, ctx, &seen, who, (&seasons, &playlists), still);
        ui.add_space(GAP);
        let matches = tracker::get(ctx, &format!("/profile/{id}/matches?limit=20"));
        let list = matches.ready().and_then(Value::as_array);
        let mut open = None;
        match list {
            None => {
                waiting(ui, &matches);
                ui.add_space(GAP);
            }
            Some(list) if list.is_empty() => {
                note(ui, "stats.cc has no matches for this player yet.", muted());
                ui.add_space(GAP);
            }
            Some(list) => open = form(ui, config, list),
        }
        columns(ui, &[1.25, 1.0], 760.0, |ui, n| if n == 0 { self.block_operators(ui, ctx, &seen) } else { self.block_maps(ui, ctx, &seen) });
        if let Some(list) = list.filter(|l| !l.is_empty()) {
            ui.horizontal(|ui| {
                ui.label(din(rt("Latest matches")).size(super::theme::SECTION).color(ink()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if quiet(ui, "View all matches").clicked() {
                        self.tracker.mine(Part::Matches);
                        self.tracker.here.open_match = None;
                    }
                });
            });
            ui.add_space(4.0);
            for m in list.iter().take(5) {
                if match_row(ui, config, m, false).clicked() {
                    open = m["id"].as_str().map(str::to_string);
                }
                ui.add_space(6.0);
            }
            ui.add_space(GAP - 6.0);
            let days = by_day(list);
            columns(ui, &[1.0, 1.0], 760.0, |ui, n| {
                let (title, colour) = if n == 0 { ("Matches played", accent()) } else { ("K/D trend", gold()) };
                boxed(ui, title, Some(ts("by day, over the latest 20 matches")), |ui| {
                    if n == 0 {
                        area_chart(ui, 160.0, &days.iter().map(|d| (d.0.clone(), d.1)).collect::<Vec<_>>(), colour, |v| if v.fract() == 0.0 { num(v) } else { format!("{v:.1}") });
                    } else {
                        area_chart(ui, 160.0, &days.iter().map(|d| (d.0.clone(), tracker::ratio(d.2, d.3))).collect::<Vec<_>>(), colour, |v| format!("{v:.2}"));
                    }
                });
            });
        }
        self.block_card(ui, cfg);
        if open.is_some() {
            self.tracker.mine(Part::Matches);
            self.tracker.here.open_match = open;
        }

        if self.tracker.preview && !matches!(matches, Answer::Loading) {
            self.tracker.preview = false;
            let listed = if let Answer::Ready(list) = &matches { Some(list.clone()) } else { None };
            if let Some(me) = cfg.tracker.me() {
                tracker::show_last(me, tracker::kept("/config"), listed);
            }
        }
    }

    pub(super) fn block_season(&self, ui: &mut egui::Ui, seen: &Seen) {
        let (config, t) = (seen.config, seen.totals);
        let title = seen.playlist.as_deref().map_or_else(|| tracker::name(config, "seasons", &seen.season), |p| format!("{}, {}", tracker::name(config, "seasons", &seen.season), tracker::name(config, "playlists", p)));
        boxed(ui, "Season overview", Some(title), |ui| {
            ui.horizontal(|ui| {
                ring(ui, 124.0, t.win_rate() / 100.0, if t.win_rate() >= 50.0 { win() } else { loss() }, pct(t.win_rate()), "Win rate");
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    stats(ui, 4, &[
                        ("Matches", num(t.matches), String::new(), ink()),
                        ("Wins", num(t.wins), String::new(), ink()),
                        ("Losses", num(t.losses), String::new(), ink()),
                        ("Left early", num(t.abandons), String::new(), ink()),
                        ("K/D", format!("{:.2}", t.kd()), String::new(), kd_colour(t.kd())),
                        ("KDA", format!("{:.2}", tracker::ratio(t.kills + t.assists, t.deaths)), String::new(), ink()),
                        ("Kills per match", format!("{:.1}", tracker::ratio(t.kills, t.matches)), String::new(), ink()),
                        ("Headshots", pct(t.headshot_rate()), String::new(), ink()),
                        ("Kills", num(t.kills), String::new(), ink()),
                        ("Deaths", num(t.deaths), String::new(), ink()),
                        ("Assists", num(t.assists), String::new(), ink()),
                        ("Headshot kills", num(t.headshots), String::new(), ink()),
                    ]);
                });
            });
            ui.add_space(8.0);
            split_bar(ui, ui.available_width(), 8.0, &[(t.wins, win()), (t.losses, loss()), (t.abandons, faint())]);
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                for (text, colour) in [(tf!("{} won", num(t.wins)), win()), (tf!("{} lost", num(t.losses)), loss()), (tf!("{} left", num(t.abandons)), faint())] {
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter().rect_filled(r, Rounding::same(3.0), colour);
                    ui.label(plain(text).size(12.5).color(muted()));
                    ui.add_space(6.0);
                }
            });
        });
    }

    pub(super) fn block_ladder(&self, ui: &mut egui::Ui, seen: &Seen) {
        // The season's whole ladder, from the registry, with this player's ranks lit.
        let ladder = crate::ranks::available_ranks(seen.when.0, seen.when.1, None);
        if !ladder.is_empty() {
            let mine: Vec<&'static str> = seen.ranks.iter().filter_map(|(_, rec)| crate::ranks::icon_for_slug(rec["rank"].as_str()?)).collect();
            let system = crate::ranks::ranking_system(seen.when.0, seen.when.1).map(|era| era.name.to_string());
            boxed(ui, "Season ladder", system, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
                    for rank in ladder {
                        let Some(meta) = crate::ranks::historical_rank_metadata(rank, seen.when.0, seen.when.1) else { continue };
                        let Some(icon) = meta.icon else { continue };
                        let lit = mine.contains(&icon);
                        let size = if lit { 42.0 } else { 26.0 };
                        let (rect, response) = ui.allocate_exact_size(vec2(size, 42.0), Sense::hover());
                        if let Some(texture) = rank_texture(ui.ctx(), icon, size) {
                            let at = Rect::from_center_size(rect.center(), vec2(size, size));
                            ui.painter().image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if lit { Color32::WHITE } else { Color32::WHITE.gamma_multiply(0.4) });
                        }
                        let spans = meta.ranges.iter().map(|(from, to)| format!("{} \u{2013} {}", crate::ranks::season_name(*from), to.map(crate::ranks::season_name).unwrap_or_default())).collect::<Vec<_>>().join(", ");
                        response.on_hover_text(format!("{}\n{}   {}", meta.name, meta.system, spans.trim_end()));
                    }
                });
            });
        }
    }

    fn block_card(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        // The card after a match is for your own matches, so it is set only on your own page.
        if self.tracker.viewing.is_none() {
            boxed(ui, "Card after each match", None, |ui| {
                ui.horizontal(|ui| {
                    let room = (ui.available_width() - 230.0).max(160.0);
                    ui.allocate_ui_with_layout(vec2(room, 10.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(room);
                        note(ui, "As soon as a match ends, Padloom puts your result, K/D and the rest of your report in the corner of the screen. It works them out itself from the replay Siege saves after each round, so Match Replay has to be on in Siege's settings. Your rank points follow once stats.cc has them. Without a replay the whole card comes from stats.cc, a few minutes after the match. It never takes the mouse or the keyboard.", muted());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        toggle(ui, &mut cfg.tracker.card);
                        ui.add_space(6.0);
                        if ui.add(ghost_button("Show the last one now")).clicked() {
                            self.tracker.preview = true;
                        }
                    });
                });
            });
        }
    }

    pub(super) fn block_daily(&self, ui: &mut egui::Ui, seen: &Seen) {
        let (config, id) = (seen.config, seen.id);
        // Today's standing goes in a file on this PC, so the line reaches back further than the
        // matches stats.cc still lists. Only the season being played is noted.
        if tracker::current_season(config).as_deref() == Some(seen.season.as_str()) {
            let rp = seen.ranks.iter().map(|(_, r)| tracker::n(&r["rank_points"])).fold(0.0, f64::max);
            let t = &seen.totals;
            let days = tracker::remember(id, tracker::Day { rp, kd: t.kd(), win: t.win_rate(), matches: t.matches });
            boxed(ui, "Day by day", Some(ts("kept on this PC")), |ui| day_chart(ui, &days));
        }
    }

    /// The operators played most, each with their own icon large.
    fn block_operators(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let config = seen.config;
        let operators = tracker::get(ctx, &part_path(seen.id, "operators", Some(&seen.season), seen.playlist.as_deref(), None));
        head(ui, "Most played operators", None);
        let Some(list) = operators.ready().and_then(Value::as_array) else {
            waiting(ui, &operators);
            return;
        };
        let mut rows: Vec<&Value> = list.iter().filter(|o| tracker::n(&o["rounds_played"]) > 0.0).collect();
        rows.sort_by(|a, b| tracker::n(&b["rounds_played"]).total_cmp(&tracker::n(&a["rounds_played"])));
        const TILE: f32 = 98.0;
        const BETWEEN: f32 = 10.0;
        let across = ((ui.available_width() + BETWEEN) / (166.0 + BETWEEN)).floor().clamp(1.0, 3.0) as usize;
        let w = (ui.available_width() - BETWEEN * (across as f32 - 1.0)) / across as f32;
        for line_of in rows.chunks(across).take(6usize.div_ceil(across)) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = BETWEEN;
                for o in line_of {
                    let slug = o["operator"].as_str().unwrap_or("");
                    let g = |k: &str| tracker::n(&o[k]);
                    let (won, kd) = (tracker::share(g("wins"), g("wins") + g("losses")), tracker::ratio(g("kills"), g("deaths")));
                    let tint = tracker::colour(config, "operators", slug).map_or_else(muted, rgb);
                    let (rect, response) = ui.allocate_exact_size(vec2(w, TILE), Sense::click());
                    let card = pal().card;
                    let lit = if response.hovered() { 0.30 } else { 0.20 };
                    gradient(ui.painter(), rect, 10.0, |x, y| lerp_color(card, tint, lit * (1.0 - (x + y) / 1.5).max(0.0)));
                    ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, line()));
                    let icon = Rect::from_min_size(rect.min + vec2(10.0, 9.0), vec2(52.0, 52.0));
                    paint_operator(ui, icon, slug, tint);
                    let words = Rect::from_min_max(pos2(icon.right() + 9.0, rect.top() + 8.0), pos2(rect.right() - 8.0, rect.bottom()));
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::top_down(Align::Min)));
                    c.spacing_mut().item_spacing.y = 1.0;
                    c.add(egui::Label::new(din(plain(tracker::name(config, "operators", slug))).size(18.0).color(ink())).truncate());
                    c.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(din(plain(format!("{kd:.2}"))).size(15.0).color(kd_colour(kd)));
                        ui.label(plain("K/D").size(12.0).color(muted()));
                    });
                    let foot = Rect::from_min_max(pos2(rect.left() + 12.0, rect.bottom() - 28.0), pos2(rect.right() - 12.0, rect.bottom() - 8.0));
                    ui.painter().text(foot.left_center(), Align2::LEFT_CENTER, format!("{won:.0}%"), FontId::new(14.5, figures()), ink());
                    let said = ui.painter().text(foot.right_center(), Align2::RIGHT_CENTER, tf!("{} rounds", num(g("rounds_played"))), FontId::proportional(12.0), muted());
                    let track = Rect::from_min_max(pos2(foot.left() + 38.0, foot.center().y - 2.0), pos2(said.left() - 8.0, foot.center().y + 2.0));
                    if track.width() > 16.0 {
                        paint_bar(ui.painter(), track, won / 100.0, if won >= 50.0 { win() } else { loss() });
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tf!("{} rounds, {} won", num(g("rounds_played")), format!("{won:.0}%"))).clicked() {
                        self.tracker.mine(Part::Operators);
                    }
                }
            });
            ui.add_space(BETWEEN - ui.spacing().item_spacing.y);
        }
        ui.add_space(GAP);
    }

    fn block_maps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let config = seen.config;
        let maps = tracker::get(ctx, &part_path(seen.id, "maps", Some(&seen.season), seen.playlist.as_deref(), None));
        head(ui, "Most played maps", None);
        let Some(list) = maps.ready().and_then(Value::as_array) else {
            waiting(ui, &maps);
            return;
        };
        let mut rows: Vec<&Value> = list.iter().filter(|m| tracker::n(&m["matches_played"]) > 0.0).collect();
        rows.sort_by(|a, b| tracker::n(&b["matches_played"]).total_cmp(&tracker::n(&a["matches_played"])));
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 4.0, bottom: 4.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let w = cols(ui.available_width(), &[("Map", 1.7, Side::Left), ("Matches", 0.8, Side::Right), ("Matches won", 1.8, Side::Left), ("K/D", 0.65, Side::Right)]);
            header(ui, &w, None, |_| false);
            for m in rows.into_iter().take(6) {
                let g = |k: &str| tracker::n(&m[k]);
                let kd = tracker::ratio(g("kills"), g("deaths"));
                if row(ui, &w, 28.0, None, |r| {
                    r.name(tracker::name(config, "maps", m["map"].as_str().unwrap_or("")));
                    r.text(num(g("matches_played")), muted());
                    r.cell(|ui| against_half(ui, tracker::share(g("wins"), g("wins") + g("losses"))));
                    r.strong(format!("{kd:.2}"), kd_colour(kd));
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                {
                    self.tracker.mine(Part::Maps);
                }
            }
        });
        ui.add_space(GAP);
    }

    pub(super) fn block_names(&self, ui: &mut egui::Ui, seen: &Seen) {
        let profile = seen.profile;
        let names: Vec<&Value> = profile["username_history"].as_array().into_iter().flatten().collect();
        if names.len() > 1 {
            boxed(ui, "Names", None, |ui| {
                for h in names.iter().take(8) {
                    ui.horizontal(|ui| {
                        ui.label(plain(h["username"].as_str().unwrap_or("?")).size(13.0).color(ink()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(plain(tracker::ago(h["created_at"].as_str().unwrap_or(""))).size(12.0).color(faint()));
                        });
                    });
                }
            });
        }
    }

    /// One finished match: both teams, and the player's own report.
    pub(super) fn tracker_match(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, match_id: &str, me: &str) {
        let answer = tracker::get(ctx, &format!("/match/{match_id}"));
        if !waiting(ui, &answer) {
            return;
        }
        let Some(m) = answer.ready() else { return };
        let empty = Vec::new();
        let players = m["player_summaries"].as_array().unwrap_or(&empty);
        let profiles = m["profiles"].as_array().unwrap_or(&empty);
        let my_team = players.iter().find(|p| p["profile_id"].as_str() == Some(me)).and_then(|p| p["team"].as_u64()).unwrap_or(0).min(1);
        // The most kills in the match, whichever team.
        let best = players.iter().max_by(|a, b| tracker::n(&a["kills"]).total_cmp(&tracker::n(&b["kills"]))).and_then(|p| p["profile_id"].as_str());
        let most = players.iter().map(|p| tracker::n(&p["kills"])).fold(1.0, f64::max);
        let mut look_up = None;
        let more = if ui.available_width() >= 860.0 { 1.0 } else { 0.0 };
        let w = cols(ui.available_width(), &[(meant("Player", "Player name"), 3.0, Side::Left), ("Rank", 1.45, Side::Left), ("Rank points", 1.3, Side::Left), ("Kills", 1.05, Side::Left), ("D", 0.5, Side::Right), ("A", 0.5, Side::Right), ("K/D", 0.7, Side::Right), ("Headshots", 1.0, Side::Right), ("First kills / deaths", 1.4 * more, Side::Right), ("Trades", 0.75 * more, Side::Right)]);
        for (n, team) in [my_team, 1 - my_team].into_iter().enumerate() {
            let ours = team == my_team;
            let tint = if ours { win() } else { loss() };
            if n > 0 {
                ui.add_space(16.0);
            }
            let (banner, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
            let card = pal().card;
            gradient(ui.painter(), banner, 8.0, |x, _| lerp_color(card, tint, 0.26 * (1.0 - x)));
            let score = ui.painter().text(banner.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, format!("{}", tracker::n(&m["scores"][team as usize])), FontId::new(25.0, super::theme::display()), ink());
            ui.painter().text(pos2(score.right() + 12.0, banner.center().y), Align2::LEFT_CENTER, ts(if ours { "Your team" } else { "Their team" }), FontId::new(16.0, super::theme::display()), tint);
            header(ui, &w, None, |_| false);
            let mut team_players: Vec<&Value> = players.iter().filter(|p| p["team"].as_u64() == Some(team)).collect();
            team_players.sort_by(|a, b| tracker::n(&b["kills"]).total_cmp(&tracker::n(&a["kills"])));
            for p in team_players {
                let pid = p["profile_id"].as_str().unwrap_or("");
                let prof = profiles.iter().find(|q| q["id"].as_str() == Some(pid));
                let name = p["username"].as_str().or_else(|| prof.and_then(|q| q["username"].as_str())).unwrap_or("?");
                let mine = pid == me;
                let session = prof.and_then(session_of);
                let (k, d) = (tracker::n(&p["kills"]), tracker::n(&p["deaths"]));
                row(ui, &w, 38.0, mine.then(|| accent().gamma_multiply(0.14)), |r| {
                    r.cell(|ui| {
                        let (picture, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                        portrait(ui, picture, &Player { username: name.to_string(), user_id: prof.and_then(|q| q["user_id"].as_str()).unwrap_or("").to_string(), ..Default::default() }, None);
                        let label = ui.add(egui::Label::new(bold(plain(name)).size(13.5).color(ink())).truncate().sense(Sense::click()));
                        if let Some(p) = prof.filter(|_| !mine).and_then(tracker::player_of) {
                            if label.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Look this player up")).clicked() {
                                look_up = Some(p);
                            }
                        }
                        if let Some(level) = prof.map(|q| tracker::n(&q["level"])).filter(|l| *l > 0.0) {
                            ui.label(fig(plain(num(level))).size(13.0).color(faint())).on_hover_text(tx(meant("Level", "Player level")));
                        }
                        // Where the name leaves no room for it, the gold bar says so.
                        if best == Some(pid) && ui.available_width() >= 90.0 {
                            chip(ui, ts("Most kills"), gold());
                        }
                    });
                    r.cell(|ui| rank_cell(ui, config, session.and_then(|s| s["rank"].as_str()).unwrap_or(""), 28.0));
                    r.cell(|ui| {
                        if let Some(s) = session {
                            ui.label(fig(plain(num(tracker::n(&s["rank_points"])))).size(15.0).color(ink()));
                            if let Some(delta) = gained(s).filter(|d| *d != 0.0) {
                                ui.label(fig(plain(signed(delta))).size(14.0).color(way_colour(delta)));
                            }
                        }
                    });
                    r.cell(|ui| metered(ui, num(k), k / most, if best == Some(pid) { gold() } else { tint }));
                    r.text(num(d), ink());
                    r.text(num(tracker::n(&p["assists"])), ink());
                    r.strong(format!("{:.2}", tracker::ratio(k, d)), kd_colour(tracker::ratio(k, d)));
                    r.text(format!("{:.0}%", tracker::share(tracker::n(&p["headshots"]), k)), ink());
                    r.text(format!("{} / {}", num(tracker::n(&p["opening_kills"])), num(tracker::n(&p["opening_deaths"]))), ink());
                    r.text(num(tracker::n(&p["trades"])), ink());
                });
            }
        }
        if let Some(p) = look_up {
            self.tracker.show(cfg, p);
        }

        // The player's own report, from the match's totals and its rounds.
        let Some(mine) = players.iter().find(|p| p["profile_id"].as_str() == Some(me)) else { return };
        ui.add_space(14.0);
        head(ui, "Your report", None);
        let g = |k: &str| tracker::n(&mine[k]);
        let clutches: f64 = (1..=5).map(|i| g(&format!("clutch_1v{i}_wins"))).sum();
        let multi = [("kills_5k", "ace"), ("kills_4k", "4 kills"), ("kills_3k", "3 kills"), ("kills_2k", "2 kills")].iter().filter(|(k, _)| g(k) > 0.0).map(|(k, what)| format!("{} \u{00D7} {}", num(g(k)), ts(*what))).collect::<Vec<_>>().join(", ");
        egui::Frame::none().fill(pal().inset).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(16.0, 12.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            stats(ui, 8, &[
                ("Kills", num(g("kills")), tf!("{} deaths, {} assists", num(g("deaths")), num(g("assists"))), ink()),
                ("K/D", format!("{:.2}", tracker::ratio(g("kills"), g("deaths"))), String::new(), kd_colour(tracker::ratio(g("kills"), g("deaths")))),
                ("Headshots", format!("{:.0}%", tracker::share(g("headshots"), g("kills"))), String::new(), ink()),
                ("First kills", num(g("opening_kills")), tf!("first to die in {}", num(g("opening_deaths"))), ink()),
                ("Rounds survived", format!("{} / {}", num(g("round_survivals")), num(g("rounds"))), String::new(), ink()),
                ("Rounds won", format!("{} / {}", num(g("round_wins")), num(g("rounds"))), String::new(), ink()),
                ("Trades", num(g("trades")), String::new(), ink()),
                ("Clutches won", num(clutches), String::new(), if clutches > 0.0 { gold() } else { ink() }),
            ]);
            if !multi.is_empty() {
                ui.add_space(8.0);
                ui.label(bold(plain(tf!("Rounds with several kills: {multi}"))).size(12.5).color(gold()));
            }
        });
        ui.add_space(10.0);
        // Round by round: a chip each, in the round's colour, with who killed whom behind it.
        let who = |id: &str| players.iter().find(|p| p["profile_id"].as_str() == Some(id)).and_then(|p| p["username"].as_str()).or_else(|| profiles.iter().find(|q| q["id"].as_str() == Some(id)).and_then(|q| q["username"].as_str())).unwrap_or("?");
        let across = ((ui.available_width() + 6.0) / 144.0).floor().max(1.0);
        let tile = (ui.available_width() + 6.0) / across - 6.0;
        let rounds = m["rounds"].as_array().unwrap_or(&empty);
        for some in rounds.chunks(across as usize) { ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for round in some {
                let Some(r) = round["player_summaries"].as_array().and_then(|l| l.iter().find(|p| p["profile_id"].as_str() == Some(me))) else { continue };
                let outcome = r["outcome"].as_str().unwrap_or("");
                let tint = outcome_colour(outcome);
                let shown = egui::Frame::none().fill(lerp_color(pal().card, tint, 0.13)).stroke(Stroke::new(1.0_f32, lerp_color(line(), tint, 0.35))).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(10.0, 7.0)).show(ui, |ui| {
                    ui.set_width(tile - 20.0);
                    ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let operator = r["operator"].as_str();
                        operator_icon(ui, operator.unwrap_or(""), 38.0, operator.and_then(|o| tracker::colour(config, "operators", o)).map_or_else(muted, rgb));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add(egui::Label::new(din(plain(operator.map_or_else(|| "\u{2013}".to_string(), |o| tracker::name(config, "operators", o)))).size(15.0).color(ink())).truncate());
                            ui.label(fig(plain(format!("{} K  {} D", num(tracker::n(&r["kills"])), num(tracker::n(&r["deaths"]))))).size(13.5).color(muted()));
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(bold(plain(tracker::name(config, "profile_match_outcomes", outcome))).size(12.0).color(tint));
                        ui.label(plain(tf!("Round {}", num(tracker::n(&round["index"]) + 1.0))).size(12.0).color(faint()));
                    });
                    });
                });
                let mut story = tracker::name(config, "round_end_reasons", round["end_reason"].as_str().unwrap_or(""));
                for kill in round["kill_feed"].as_array().into_iter().flatten() {
                    story.push('\n');
                    story.push_str(&tf!("{} killed {}", who(kill["killer_profile_id"].as_str().unwrap_or("")), who(kill["victim_profile_id"].as_str().unwrap_or(""))));
                }
                shown.response.on_hover_text(story);
            }
        }); }
    }
}
