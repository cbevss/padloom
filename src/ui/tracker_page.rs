//! The Tracker tab: Rainbow Six Siege stats from stats.cc, for you or any player you look up.
//! This file is the page, its header, the home, the profile and the matches; the tables of
//! operators, maps, the leaderboard and the search are in `tracker_tables`, the charts in
//! `tracker_charts`, the look in `tracker_look`.

use super::theme::{figures, ghost_button, lerp_color, page_frame, page_scroll, pal, primary_button, rt, segmented, toggle, ts, tx};
use super::tracker_charts::*;
use super::tracker_look::*;
use super::App;
use crate::lang::meant;
use crate::model::Config;
use crate::tracker::{self, Answer};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    Overview,
    Profile,
    Matches,
    Operators,
    Maps,
    Leaderboard,
}

/// What the page remembers while the app is open.
#[derive(Default)]
pub(super) struct Ui {
    pub(super) tab: Tab,
    /// Someone looked up, shown in place of you: platform and name.
    pub(super) viewing: Option<(String, String)>,
    /// The season and playlist the overview is for; none is the current season and every playlist.
    season: Option<String>,
    playlist: Option<String>,
    /// The match that is open in the Matches tab.
    pub(super) open_match: Option<String>,
    /// What is typed into the search box, and what was last searched for.
    pub(super) query: String,
    pub(super) searched: Option<(String, String)>,
    pub(super) search_platform: usize,
    /// The leaderboard's game mode, what it is by, whose players, which region and which page.
    pub(super) board_mode: Option<String>,
    pub(super) board_stat: Option<String>,
    pub(super) board_platform: usize,
    pub(super) board_region: Option<String>,
    pub(super) board_page: usize,
    /// Which side's operators are listed, and what the operators and maps are sorted by.
    pub(super) operator_side: usize,
    pub(super) operator_sort: usize,
    pub(super) map_sort: usize,
    /// The name and platform being typed in before they are saved as yours.
    my_name: String,
    /// The after-match card was asked for, to see it.
    preview: bool,
    my_platform: usize,
    /// Dev aid: the player a snapshot poses as the claimed one.
    posed_me: Option<(String, String)>,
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

/// A coloured upright mark at the start of a row.
fn pip(ui: &mut egui::Ui, colour: Color32, height: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(3.0, height), Sense::hover());
    ui.painter().rect_filled(r, Rounding::same(1.5), colour);
}

/// A mode's name as a player knows it: its playlist, and the mode when the lists have it.
fn mode_label(config: Option<&Value>, mode: &str) -> (String, String) {
    match config.and_then(|c| c["modes"][mode]["playlist"].as_str()) {
        Some(playlist) => (tracker::name(config, "playlists", playlist), tracker::name(config, "modes", mode)),
        None => (tracker::name(config, "modes", mode.rsplit('_').next().unwrap_or(mode)), String::new()),
    }
}

/// How far through a rank a player is: the share, the points still to go, and the next rank.
fn progress<'a>(config: Option<&'a Value>, season: &str, rank: &str, points: f64) -> Option<(f64, f64, &'a str)> {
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

/// A player's part in a match, as tags: an ace, four or three kills in a round, a clutch won.
fn feats(ui: &mut egui::Ui, me: &Value) {
    let g = |k: &str| tracker::n(&me[k]);
    if g("kills_5k") > 0.0 {
        chip(ui, ts("Ace"), gold());
    }
    if g("kills_4k") > 0.0 {
        chip(ui, "4K", gold());
    }
    if g("kills_3k") > 0.0 {
        chip(ui, "3K", accent());
    }
    if (1..=5).any(|i| g(&format!("clutch_1v{i}_wins")) > 0.0) {
        chip(ui, ts("Clutch"), win());
    }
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
struct Seen<'a> {
    config: Option<&'a Value>,
    profile: &'a Value,
    id: &'a str,
    season: String,
    playlist: Option<String>,
    when: (u8, u8),
    /// Each ranked playlist's own record for the season.
    ranks: [(&'static str, &'a Value); 3],
    totals: tracker::Totals,
    /// The same for the season before, when there was one.
    before: Option<tracker::Totals>,
}

/// Whose ranked players to set someone among: the lists keep PC and the consoles apart.
pub(super) fn crowd_path(platform: &str, playlist: &str) -> String {
    format!("/distribution/ranks?platform={}&playlist={playlist}", match platform { "pc" | "all" => platform, _ => "console" })
}

/// Of a season's three queues, the one the player stands highest in: its record and playlist.
fn best_queue<'a>(profile: &'a Value, season: &str) -> Option<(&'a Value, &'static str)> {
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

/// One match in a list, whichever tab it is on: washed in the colour of how it went, with the
/// score, the map, the player's own figures and the rank it left them at.
fn match_row(ui: &mut egui::Ui, config: Option<&Value>, m: &Value, open: bool) -> egui::Response {
    let me = &m["player_summary"];
    let g = |k: &str| tracker::n(&me[k]);
    let outcome = me["outcome"].as_str().unwrap_or("");
    let tint = outcome_colour(outcome);
    let (kills, deaths) = (g("kills"), g("deaths"));
    let kd = tracker::ratio(kills, deaths);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
    let lit = if open || response.hovered() { 0.07 } else { 0.0 };
    let card = pal().card;
    gradient(ui.painter(), rect, 10.0, |x, _| lerp_color(card, tint, lit + 0.20 * (1.0 - x / 0.55).max(0.0)));
    ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, if open { lerp_color(line(), tint, 0.5) } else { line() }));
    let wide = rect.width() >= 800.0;
    let shares: &[f32] = if wide { &[0.9, 2.3, 1.2, 0.8, 1.5, 1.5, 0.2] } else { &[0.95, 2.4, 1.2, 0.0, 0.0, 1.5, 0.0] };
    let sum: f32 = shares.iter().sum();
    let mut x = rect.left() + 18.0;
    let mut at = 0;
    let mut cell = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
        let w = (rect.width() - 30.0) * shares[at] / sum;
        at += 1;
        if w > 1.0 {
            let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w - 12.0, rect.height()));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
            child.set_clip_rect(r.intersect(ui.clip_rect()));
            add(&mut child);
            x += w;
        }
    };
    cell(ui, &mut |ui| two_lines(ui, din(plain(score_of(m))).size(22.0).color(ink()), bold(plain(tracker::name(config, "profile_match_outcomes", outcome))).size(12.5).color(tint)));
    cell(ui, &mut |ui| {
        let (name, _) = mode_label(config, m["mode"].as_str().unwrap_or(""));
        let told = [name, tracker::length(m["started_at"].as_str().unwrap_or(""), m["ended_at"].as_str().unwrap_or("")), tracker::ago(m["ended_at"].as_str().unwrap_or(""))].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("   ");
        two_lines(ui, bold(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or("")))).size(15.0).color(ink()), plain(told).size(12.0).color(muted()));
    });
    cell(ui, &mut |ui| two_lines(ui, din(plain(format!("{} / {} / {}", num(kills), num(deaths), num(g("assists"))))).size(17.0).color(ink()), plain(format!("{kd:.2} K/D")).size(12.0).color(kd_colour(kd))));
    cell(ui, &mut |ui| two_lines(ui, fig(plain(format!("{:.0}%", tracker::share(g("headshots"), kills)))).size(16.0).color(ink()), rt("Headshots").size(12.0).color(muted())));
    cell(ui, &mut |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        feats(ui, me);
    });
    cell(ui, &mut |ui| {
        if let Some(s) = session_of(m) {
            rank_badge(ui, config, s["rank"].as_str().unwrap_or(""), 42.0);
            let points = tf!("{} RP", num(tracker::n(&s["rank_points"])));
            match gained(s) {
                Some(rp) => two_lines(ui, din(plain(signed(rp))).size(17.0).color(way_colour(rp)), plain(points).size(12.0).color(muted())),
                None => two_lines(ui, din(plain(points)).size(17.0).color(ink()), plain(tracker::name(config, "ranks", s["rank"].as_str().unwrap_or(""))).size(12.0).color(muted())),
            }
        }
    });
    cell(ui, &mut |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        let y = if open { -1.0 } else { 1.0 };
        ui.painter().add(egui::Shape::line(vec![r.center() + vec2(-4.5, -2.5 * y), r.center() + vec2(0.0, 2.5 * y), r.center() + vec2(4.5, -2.5 * y)], Stroke::new(1.6_f32, muted())));
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl App {
    pub(super) fn tracker_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        // Dev aid: PADLOOM_SNAPSHOT_TRACKER="pc|Name|matches" poses a snapshot as that player on that tab.
        if let (true, Ok(pose)) = (self.snapshot.is_some() && self.tracker.viewing.is_none() && self.tracker.posed_me.is_none(), std::env::var("PADLOOM_SNAPSHOT_TRACKER")) {
            let mut parts = pose.split('|');
            self.tracker.viewing = Some((parts.next().unwrap_or("pc").to_string(), parts.next().unwrap_or_default().to_string()));
            self.tracker.tab = match parts.next() {
                Some("matches") => Tab::Matches,
                Some("operators") => Tab::Operators,
                Some("maps") => Tab::Maps,
                Some("leaderboard") => Tab::Leaderboard,
                Some("profile") => Tab::Profile,
                _ => Tab::Overview,
            };
            let more = parts.next().map(str::to_string);
            // "mine" as a fifth part poses the player as the claimed one.
            if pose.split('|').nth(4) == Some("mine") {
                self.tracker.posed_me = self.tracker.viewing.take();
                self.tracker.viewing = self.tracker.posed_me.clone().filter(|_| false);
            }
            if pose.split('|').nth(2) == Some("search") {
                self.tracker.query = more.clone().unwrap_or_default();
                self.tracker.searched = more.map(|name| ("pc".to_string(), name));
            } else {
                self.tracker.open_match = more;
            }
        }
        let still = self.snapshot.is_some();
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            dress(ui);
            self.tracker_top(ui);
            ui.add_space(8.0);

            let config = tracker::get(ctx, "/config");
            let config = config.ready().cloned();
            let config = config.as_ref();

            // Whose numbers: someone looked up, or you.
            let mine = (!cfg.tracker.username.is_empty()).then(|| (cfg.tracker.platform.clone(), cfg.tracker.username.clone())).or(self.tracker.posed_me.clone());
            let who = self.tracker.viewing.clone().or(mine.clone());

            let mut names = vec![(Tab::Overview, meant("Home", "Home page"), Glyph::Home), (Tab::Profile, if self.tracker.viewing.is_some() { meant("Profile", "Player's profile") } else { "My Profile" }, Glyph::Person), (Tab::Matches, "Matches", Glyph::Pad), (Tab::Operators, "Operators", Glyph::Shield), (Tab::Maps, "Maps", Glyph::Pin), (Tab::Leaderboard, "Leaderboard", Glyph::Bars)];
            if who.is_none() {
                names.retain(|(t, ..)| matches!(t, Tab::Overview | Tab::Leaderboard));
                if self.tracker.tab != Tab::Leaderboard {
                    self.tracker.tab = Tab::Overview;
                }
            }
            // The tabs stay where they are while the page under them scrolls.
            tabs(ui, &mut self.tracker.tab, &names);

            page_scroll(ui, |ui| {
                ui.add_space(GAP);
                let profile = who.as_ref().map(|(platform, username)| tracker::get(ctx, &format!("/profile/{platform}/{username}")));
                self.tracker_found(ui, ctx, config);
                match self.tracker.tab {
                    Tab::Leaderboard => {
                        let me = profile.as_ref().filter(|_| self.tracker.viewing.is_none()).and_then(Answer::ready);
                        self.tracker_board(ui, ctx, config, me, still);
                    }
                    tab => match (&profile, &who) {
                        (Some(profile), Some((platform, username))) => {
                            self.tracker_hero(ui, ctx, cfg, config, profile.ready(), (platform, username), mine.is_some(), matches!(tab, Tab::Overview | Tab::Profile), still);
                            ui.add_space(GAP);
                            if let (true, Some(profile)) = (waiting(ui, profile), profile.ready()) {
                                if profile["hidden"].as_bool() == Some(true) {
                                    note(ui, "This player has hidden their stats.", muted());
                                } else if let Some(id) = profile["id"].as_str().map(str::to_string) {
                                    match tab {
                                        Tab::Overview => self.tracker_overview(ui, ctx, cfg, config, profile, &id),
                                        Tab::Profile => self.tracker_profile(ui, ctx, config, profile, &id),
                                        Tab::Matches => self.tracker_matches(ui, ctx, config, &id),
                                        Tab::Operators => self.tracker_operators(ui, ctx, config, &id),
                                        _ => self.tracker_maps(ui, ctx, config, &id),
                                    }
                                }
                            }
                        }
                        _ => self.tracker_who(ui, ctx, cfg, config, still),
                    },
                }
                ui.add_space(4.0);
                note(ui, "Rainbow Six Siege stats for you or any player: seasons, finished matches, operators and maps. stats.cc has a match a minute or two after it ends, not while it is played.", faint());
                ui.add_space(6.0);
            });
        });
    }

    /// The season the page is showing: the one picked, or the one being played.
    fn chosen_season(&self, config: Option<&Value>, profile: &Value) -> Option<String> {
        let seasons = tracker::seasons_of(config, profile);
        let current = tracker::current_season(config).filter(|s| seasons.contains(s)).or_else(|| seasons.first().cloned());
        self.tracker.season.clone().filter(|s| seasons.contains(s)).or(current)
    }

    /// Who this is, in the light of their rank: the badge, how far it is to the next one, where
    /// they stand among everyone ranked, and the season's headline figures. `full` is the one of
    /// the home and the profile; the other tabs have a single line of it.
    #[allow(clippy::too_many_arguments)]
    fn tracker_hero(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, known: Option<&Value>, (platform, username): (&str, &str), have_mine: bool, full: bool, still: bool) {
        let seen = known.and_then(|p| self.tracker_seen(config, p, p["id"].as_str().unwrap_or("")));
        let full = full && seen.is_some();
        let best = known.zip(seen.as_ref()).and_then(|(p, (s, ..))| best_queue(p, &s.season));
        let rank = best.and_then(|(r, _)| r["rank"].as_str()).unwrap_or("");
        let points = best.map_or(0.0, |(r, _)| tracker::n(&r["rank_points"]));
        let tier = rank_tint(config, rank);
        let me = self.tracker.viewing.is_none();

        let wide = ui.available_width() >= 820.0;
        const EDGE: f32 = 24.0;
        let top_h = if full { 168.0 } else { 88.0 };
        let foot_h = if !full { 0.0 } else if wide { 84.0 } else { 128.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), top_h + foot_h), Sense::hover());
        let badge = if full { 132.0 } else { 60.0 };
        let badge_at = Rect::from_center_size(pos2(rect.left() + EDGE + badge / 2.0 - 6.0, rect.top() + top_h / 2.0), vec2(badge, badge));
        let card = pal().card;
        gradient(ui.painter(), rect, 14.0, |x, _| lerp_color(card, tier, 0.13 * (1.0 - x / 0.8).max(0.0)));
        glow(&ui.painter().with_clip_rect(rect.shrink(1.0).intersect(ui.clip_rect())), badge_at.center(), badge * 1.35, tier, if pal().light { 0.34 } else { 0.42 });
        ui.painter().rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, lerp_color(line(), tier, 0.35)));
        paint_rank(ui, badge_at, rank, Color32::WHITE);

        // Where they stand among everyone, at the right.
        let mut left_end = rect.right() - EDGE;
        if let (true, true, Some((_, playlist)), Some((s, ..))) = (full, wide, best, &seen) {
            if tracker::current_season(config).as_deref() == Some(s.season.as_str()) && playlist != "legend-division" {
                let crowd = tracker::get(ctx, &crowd_path(platform, playlist));
                if let Some((crowd, at)) = crowd.ready().and_then(Crowd::of).and_then(|c| c.place(rank).map(|at| (c, at))) {
                    let w = (rect.width() * 0.40).clamp(330.0, 460.0);
                    let area = Rect::from_min_max(pos2(rect.right() - EDGE - w, rect.top() + 18.0), pos2(rect.right() - EDGE, rect.top() + top_h));
                    let mut r = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
                    r.spacing_mut().item_spacing.y = 0.0;
                    r.horizontal(|ui| {
                        ui.label(din(plain(top_text(crowd.top(at)))).size(22.0).color(ink()));
                        ui.label(plain(tf!("of {} ranked players", num(crowd.total))).size(12.5).color(muted()));
                    });
                    let name = if me { ts("You're here") } else { username.to_string() };
                    let room = r.available_height();
                    skyline(&mut r, config, &crowd, Some((rank, &name)), vec2(w, room), false, still);
                    left_end = area.left() - 24.0;
                }
            }
        }

        // Who, their rank, and what can be done about it.
        let area = Rect::from_min_max(pos2(badge_at.right() + 16.0, rect.top()), pos2(left_end, rect.top() + top_h));
        let mut l = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
        l.set_clip_rect(area.intersect(ui.clip_rect()));
        l.spacing_mut().item_spacing.y = 5.0;
        let shown = known.and_then(|p| p["username"].as_str()).unwrap_or(username).to_string();
        let mut past: Vec<&str> = known.and_then(|p| p["username_history"].as_array()).into_iter().flatten().filter_map(|h| h["username"].as_str()).filter(|n| *n != shown).collect();
        past.dedup();
        let title = |ui: &mut egui::Ui, text: String, size: f32| {
            let label = ui.add(egui::Label::new(din(plain(text)).size(size).color(ink())).truncate());
            if !past.is_empty() {
                label.on_hover_text(tf!("Also known as {}", past.join(", ")));
            }
        };
        let ranked = |ui: &mut egui::Ui, size: f32| {
            if !rank.is_empty() {
                ui.label(din(plain(tracker::name(config, "ranks", rank))).size(size).color(legible(tier)));
                ui.label(din(plain(tf!("{} RP", num(points)))).size(size).color(ink()));
            }
        };
        let mut facts = vec![tracker::name(config, "platforms", platform)];
        if let Some(p) = known {
            facts.push(tf!("Level {}", num(tracker::n(&p["level"]))));
            if let Some(at) = p["last_played_at"].as_str() {
                facts.push(tf!("last played {}", tracker::ago(at)));
            }
            if tracker::n(&p["views"]) > 0.0 && !me {
                facts.push(tf!("{} views", num(tracker::n(&p["views"]))));
            }
        }
        let facts = facts.join("    ");
        let banned = known.is_some_and(|p| p["is_cheating_banned"].as_bool() == Some(true));
        if full {
            l.add_space(16.0);
            title(&mut l, if me && self.tracker.tab == Tab::Overview { tf!("Welcome back, {}", shown) } else { shown.clone() }, 31.0);
            l.horizontal(|ui| {
                ranked(ui, 18.0);
                if banned {
                    chip(ui, ts("Banned for cheating"), loss());
                }
            });
            if let Some((share, to_go, next)) = seen.as_ref().and_then(|(s, ..)| progress(config, &s.season, rank, points)) {
                l.horizontal(|ui| {
                    let width = (ui.available_width() * 0.5).clamp(90.0, 210.0);
                    bar(ui, width, share, tier);
                    ui.add(egui::Label::new(plain(tf!("{} RP to {}", num(to_go), tracker::name(config, "ranks", next))).size(12.5).color(muted())).truncate());
                });
            }
            l.add(egui::Label::new(plain(facts).size(12.5).color(muted())).truncate());
            l.add_space(1.0);
            l.horizontal(|ui| self.hero_actions(ui, cfg, known, platform, username, have_mine));
        } else {
            l.add_space(if known.is_some() { 19.0 } else { 28.0 });
            title(&mut l, shown.clone(), 24.0);
            l.horizontal(|ui| {
                ranked(ui, 15.0);
                ui.add_space(6.0);
                ui.add(egui::Label::new(plain(facts).size(12.5).color(muted())).truncate());
            });
            let area = Rect::from_min_max(pos2(rect.right() - EDGE - 330.0, rect.top()), pos2(rect.right() - EDGE, rect.bottom()));
            let mut r = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
            self.hero_actions(&mut r, cfg, known, platform, username, have_mine);
        }

        // The season in four figures, and the choice of which season that is.
        let Some((seen, seasons, playlists)) = seen.filter(|_| full) else { return };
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
        self.season_pickers(&mut c, &seen, &seasons, &playlists);
    }

    /// What can be done with the player shown: claim them, go back to yourself, ask again.
    fn hero_actions(&mut self, ui: &mut egui::Ui, cfg: &mut Config, known: Option<&Value>, platform: &str, username: &str, have_mine: bool) {
        ui.spacing_mut().item_spacing.x = 14.0;
        if self.tracker.viewing.is_some() {
            if ui.add(primary_button("Claim profile")).on_hover_text(tx("Remembers this player as you: the tracker opens on it from now on")).clicked() {
                cfg.tracker.platform = platform.to_string();
                cfg.tracker.username = known.and_then(|p| p["username"].as_str()).map(tracker::clean_name).filter(|n| !n.is_empty()).unwrap_or_else(|| username.to_string());
                self.tracker.viewing = None;
                self.tracker.tab = Tab::Overview;
            }
            if ui.add(ghost_button(if have_mine { "Back to me" } else { "Close" })).clicked() {
                self.tracker.viewing = None;
                self.tracker.open_match = None;
            }
        }
        if quiet(ui, "Refresh").on_hover_text(tx("Asks stats.cc again. Its own numbers change a minute or two after a match ends")).clicked() {
            if let Some(id) = known.and_then(|p| p["id"].as_str()) {
                tracker::forget(id, platform, username);
            }
        }
        if self.tracker.viewing.is_none() && quiet(ui, "Change player").on_hover_text(tx("Stops remembering this player as you, so you can claim another")).clicked() {
            self.tracker.my_name = cfg.tracker.username.clone();
            cfg.tracker.username.clear();
        }
    }

    /// Asked once: which player is you. Everyone ranked stands under the question.
    fn tracker_who(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, still: bool) {
        panel().inner_margin(egui::Margin::same(24.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(din(rt("Which player are you?")).size(27.0).color(ink()));
            ui.add_space(4.0);
            note(ui, "Your Ubisoft name, as it shows in Siege. Padloom looks it up on stats.cc; nothing about you is sent anywhere else. You can also search for a player above, open them and press Claim profile.", muted());
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let typed = ui.add(egui::TextEdit::singleline(&mut self.tracker.my_name).hint_text(tx("Ubisoft name")).desired_width(240.0).margin(egui::Margin::symmetric(10.0, 7.0)));
                let options: Vec<(usize, &str)> = PLATFORMS.iter().enumerate().map(|(i, (_, name))| (i, *name)).collect();
                segmented(ui, &mut self.tracker.my_platform, &options);
                let name = tracker::clean_name(&self.tracker.my_name);
                let go = ui.add_enabled(!name.is_empty(), primary_button("Show my stats")).clicked() || (typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.is_empty());
                if go {
                    cfg.tracker.username = name;
                    cfg.tracker.platform = PLATFORMS[self.tracker.my_platform.min(2)].0.to_string();
                }
            });
            if let Some(crowd) = tracker::get(ctx, &crowd_path("pc", "ranked")).ready().and_then(Crowd::of) {
                ui.add_space(24.0);
                head(ui, "Everyone ranked this season", Some(tf!("{} players on PC", num(crowd.total))));
                skyline(ui, config, &crowd, None, vec2(ui.available_width(), 250.0), true, still);
            }
        });
        ui.add_space(GAP);
    }

    /// What the overview and the profile are about: the season and playlist chosen, with the
    /// seasons and the playlists there are to choose from.
    fn tracker_seen<'a>(&self, config: Option<&'a Value>, profile: &'a Value, id: &'a str) -> Option<(Seen<'a>, Vec<String>, Vec<String>)> {
        let seasons = tracker::seasons_of(config, profile);
        let season = self.chosen_season(config, profile)?;
        // The playlists this player has anything in that season.
        let mut playlists: Vec<String> = profile["season_mode_records"][&season].as_object().into_iter().flatten().filter_map(|(mode, _)| config?["modes"][mode.as_str()]["playlist"].as_str().map(str::to_string)).collect();
        playlists.sort();
        playlists.dedup();
        let playlist = self.tracker.playlist.clone().filter(|p| playlists.contains(p));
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
        Some((Seen { config, profile, id, season, playlist, when, ranks, totals, before }, seasons, playlists))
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

    /// The home: how it has been going lately, and with what.
    fn tracker_overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, profile: &Value, id: &str) {
        let Some((seen, ..)) = self.tracker_seen(config, profile, id) else {
            return note(ui, "stats.cc has no matches for this player yet.", muted());
        };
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
                        self.tracker.tab = Tab::Matches;
                        self.tracker.open_match = None;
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
            self.tracker.open_match = open;
            self.tracker.tab = Tab::Matches;
        }

        if self.tracker.preview {
            match &matches {
                Answer::Ready(list) => {
                    self.tracker.preview = false;
                    if list[0].is_object() {
                        tracker::show_card(config, &list[0]);
                    }
                }
                Answer::Problem(_) => self.tracker.preview = false,
                Answer::Loading => {}
            }
        }
    }

    /// The profile: the ranks at the left, and the season match by match at the right.
    fn tracker_profile(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, id: &str) {
        let Some((seen, seasons, _)) = self.tracker_seen(config, profile, id) else {
            return note(ui, "stats.cc has no matches for this player yet.", muted());
        };
        // In a narrow window the season itself comes before the ranks of old.
        let narrow = ui.available_width() < 860.0;
        columns(ui, &[0.52, 1.0], 860.0, |ui, n| {
            if (n == 0) != narrow {
                self.block_rank(ui, &seen);
                self.block_day(ui, ctx, &seen);
                self.block_seasons(ui, &seen, &seasons);
                self.block_daily(ui, &seen);
                self.block_names(ui, &seen);
            } else {
                self.block_rp(ui, ctx, &seen);
                self.block_season(ui, &seen);
                self.block_days(ui, ctx, &seen);
                self.block_playlists(ui, &seen);
                self.block_ladder(ui, &seen);
            }
        });
    }

    /// The latest matches under the day they were played, each day with its own tally.
    fn block_days(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let (config, id) = (seen.config, seen.id);
        let matches = tracker::get(ctx, &format!("/profile/{id}/matches?limit=20"));
        let Some(list) = matches.ready().and_then(Value::as_array) else {
            boxed(ui, "Latest matches", None, |ui| {
                waiting(ui, &matches);
            });
            return;
        };
        if list.is_empty() {
            return;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let (today, yesterday) = (crate::health::day_of(now), crate::health::day_of(now.saturating_sub(86_400)));

        // The last seven days in one line.
        let week: Vec<&Value> = list.iter().filter(|m| tracker::seconds_of(m["ended_at"].as_str().unwrap_or("")).is_some_and(|at| now as i64 - at < 7 * 86_400)).collect();
        if !week.is_empty() {
            let sum = |k: &str| week.iter().map(|m| tracker::n(&m["player_summary"][k])).sum::<f64>();
            let won = week.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some("win")).count() as f64;
            let lost = week.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some("loss")).count() as f64;
            let rp: f64 = week.iter().filter_map(|m| session_of(m)).filter_map(gained).sum();
            let (rate, kd) = (tracker::share(won, won + lost), tracker::ratio(sum("kills"), sum("deaths")));
            boxed(ui, "Past 7 days", Some(ts("from the latest 20 matches")), |ui| {
                stats(ui, 5, &[
                    ("Matches", num(week.len() as f64), String::new(), ink()),
                    ("Rank points", signed(rp), String::new(), way_colour(rp)),
                    ("Win rate", pct(rate), String::new(), rate_colour(rate)),
                    ("K/D", format!("{kd:.2}"), String::new(), kd_colour(kd)),
                    ("Kills per match", format!("{:.1}", tracker::ratio(sum("kills"), week.len() as f64)), String::new(), ink()),
                ]);
            });
        }

        let mut open = None;
        let mut at = 0;
        while at < list.len() {
            let day = list[at]["ended_at"].as_str().and_then(|t| t.get(..10)).unwrap_or("").to_string();
            let end = list[at..].iter().position(|m| m["ended_at"].as_str().and_then(|t| t.get(..10)).unwrap_or("") != day).map_or(list.len(), |n| at + n);
            let group = &list[at..end];
            at = end;
            let won = group.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some("win")).count();
            let lost = group.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some("loss")).count();
            let rp: f64 = group.iter().filter_map(session_of).filter_map(gained).sum();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if day == today || day == yesterday {
                    ui.label(din(rt(if day == today { "Today" } else { "Yesterday" })).size(super::theme::SECTION).color(ink()));
                    ui.label(fig(plain(day.as_str())).size(13.5).color(faint()));
                } else {
                    ui.label(din(plain(day.as_str())).size(super::theme::SECTION).color(ink()));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if rp != 0.0 {
                        ui.label(din(plain(tf!("{} RP", signed(rp)))).size(15.0).color(way_colour(rp)));
                    }
                    ui.label(plain(tf!("{} lost", lost)).size(12.5).color(muted()));
                    ui.label(plain(tf!("{} won", won)).size(12.5).color(muted()));
                });
            });
            ui.add_space(4.0);
            for m in group {
                if match_row(ui, config, m, false).clicked() {
                    open = m["id"].as_str().map(str::to_string);
                }
                ui.add_space(6.0);
            }
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            if ui.add(ghost_button("View all matches")).clicked() {
                self.tracker.tab = Tab::Matches;
                self.tracker.open_match = None;
            }
        });
        ui.add_space(GAP);
        if open.is_some() {
            self.tracker.open_match = open;
            self.tracker.tab = Tab::Matches;
        }
    }

    fn block_season(&self, ui: &mut egui::Ui, seen: &Seen) {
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

    fn block_rp(&self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let sessions = tracker::get(ctx, &format!("/profile/{}/sessions", seen.id));
        let list = sessions.ready().and_then(Value::as_array);
        let side = list.and_then(|l| l.first()).map(|s| tf!("{} matches, now {} RP", list.map_or(0, Vec::len), num(tracker::n(&s["rank_points"]))));
        boxed(ui, "Rank points this season", side, |ui| match list {
            Some(list) => rp_chart(ui, seen.config, list),
            None => {
                waiting(ui, &sessions);
            }
        });
    }

    fn block_playlists(&self, ui: &mut egui::Ui, seen: &Seen) {
        let config = seen.config;
        boxed(ui, "Playlists this season", None, |ui| {
            let mut modes: Vec<(&String, &Value)> = seen.profile["season_mode_records"][&seen.season].as_object().into_iter().flatten().collect();
            modes.sort_by(|a, b| tracker::n(&b.1["matches"]).total_cmp(&tracker::n(&a.1["matches"])));
            let w = cols(ui.available_width(), &[("Playlist", 2.0, Side::Left), ("Matches", 0.8, Side::Right), ("Won \u{2013} lost", 1.1, Side::Right), ("Win rate", 1.7, Side::Left), ("K/D", 0.7, Side::Right), ("Headshots", 0.95, Side::Right), ("Kills per match", 1.2, Side::Right)]);
            header(ui, &w, None, |_| false);
            for (mode, rec) in modes {
                let g = |k: &str| tracker::n(&rec[k]);
                let (name, kind) = mode_label(config, mode);
                row(ui, &w, 44.0, None, |r| {
                    r.cell(|ui| two_lines(ui, bold(plain(name)).size(13.5).color(ink()), plain(kind).size(12.0).color(faint())));
                    r.text(num(g("matches")), ink());
                    r.text(format!("{} \u{2013} {}", num(g("wins")), num(g("losses"))), muted());
                    r.cell(|ui| against_half(ui, g("wr")));
                    r.strong(format!("{:.2}", g("kd")), kd_colour(g("kd")));
                    r.text(format!("{:.0}%", g("hs")), ink());
                    r.text(format!("{:.1}", g("kpm")), ink());
                });
            }
        });
    }

    fn block_ladder(&self, ui: &mut egui::Ui, seen: &Seen) {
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
                        note(ui, "While Siege is running, Padloom asks stats.cc every few minutes and puts your result, rank points and report in the corner of the screen when a match is in, a minute or two after it ends. It never takes the mouse or the keyboard.", muted());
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

    fn block_rank(&self, ui: &mut egui::Ui, seen: &Seen) {
        let config = seen.config;
        boxed(ui, "Rank", None, |ui| {
            let mut any = false;
            for (queue, rec) in seen.ranks {
                let Some(rank) = rec["rank"].as_str() else { continue };
                if any {
                    ui.add_space(14.0);
                }
                any = true;
                let (tint, points) = (rank_tint(config, rank), tracker::n(&rec["rank_points"]));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    rank_badge(ui, config, rank, 76.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(6.0);
                        ui.label(rt(queue).size(12.5).color(muted()));
                        ui.add(egui::Label::new(din(plain(tracker::name(config, "ranks", rank))).size(22.0).color(legible(tint))).truncate());
                        ui.label(din(plain(tf!("{} RP", num(points)))).size(16.0).color(ink()));
                    });
                });
                if let Some((share, to_go, next)) = progress(config, &seen.season, rank, points) {
                    ui.add_space(4.0);
                    bar(ui, ui.available_width(), share, tint);
                    ui.label(plain(tf!("{} RP to {}", num(to_go), tracker::name(config, "ranks", next))).size(12.5).color(muted()));
                }
                if let Some(best) = rec["max_rank"].as_str() {
                    ui.label(plain(tf!("best {} at {} RP", tracker::name(config, "ranks", best), num(tracker::n(&rec["max_rank_points"])))).size(12.5).color(faint()));
                }
            }
            if !any {
                note(ui, "No ranked matches this season.", muted());
            }
        });
    }

    fn block_day(&self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let id = seen.id;
        let day = tracker::get(ctx, &format!("/profile/{id}/summary"));
        boxed(ui, "Last 24 hours", None, |ui| {
            let Some(d) = day.ready() else {
                waiting(ui, &day);
                return;
            };
            let g = |k: &str| tracker::n(&d[k]);
            if g("matches") == 0.0 {
                return note(ui, "No matches in the last day.", muted());
            }
            let (rp, streak) = (g("rank_points_delta"), g("streak"));
            stats(ui, 3, &[
                ("Matches", num(g("matches")), tf!("{} left", num(g("abandons"))), ink()),
                ("Won \u{2013} lost", format!("{} \u{2013} {}", num(g("wins")), num(g("losses"))), String::new(), rate_colour(tracker::share(g("wins"), g("wins") + g("losses")))),
                ("Rank points", signed(rp), String::new(), way_colour(rp)),
                ("K/D", format!("{:.2}", tracker::ratio(g("kills"), g("deaths"))), String::new(), kd_colour(tracker::ratio(g("kills"), g("deaths")))),
                ("Kills", num(g("kills")), tf!("{} deaths", num(g("deaths"))), ink()),
                ("Streak", if streak >= 0.0 { tf!("{} won", num(streak)) } else { tf!("{} lost", num(-streak)) }, String::new(), way_colour(streak)),
            ]);
        });
    }

    fn block_seasons(&mut self, ui: &mut egui::Ui, seen: &Seen, seasons: &[String]) {
        let (config, profile) = (seen.config, seen.profile);
        // Every season the player has a rank in, each with the higher of its queues' peaks.
        let mut pick_season = None;
        boxed(ui, "Seasons", None, |ui| {
            let w = cols(ui.available_width(), &[("Season", 1.6, Side::Left), ("Peak rank", 1.45, Side::Left), ("Peak RP", 0.75, Side::Right)]);
            header(ui, &w, None, |_| false);
            let mut n = 0;
            for s in seasons {
                let peak = ["ranked_season_records", "ranked_solo_season_records", "legend_season_records"].iter().map(|k| &profile[*k][s.as_str()]).filter(|r| r["max_rank"].is_string()).max_by(|a, b| tracker::n(&a["max_rank_points"]).total_cmp(&tracker::n(&b["max_rank_points"])));
                let Some(peak) = peak else { continue };
                let rank = peak["max_rank"].as_str().unwrap_or("");
                let on = *s == seen.season;
                let clicked = row(ui, &w, 44.0, on.then(|| accent().gamma_multiply(0.14)), |r| {
                    r.cell(|ui| {
                        pip(ui, season_tint(config, s), 26.0);
                        two_lines(ui, plain(tracker::name(config, "seasons", s)).size(13.0).color(ink()), plain(season_code(config, s)).size(12.0).color(faint()));
                    });
                    r.cell(|ui| rank_cell(ui, config, rank, 28.0));
                    r.strong(num(tracker::n(&peak["max_rank_points"])), ink());
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
                if clicked {
                    pick_season = Some(s.clone());
                }
                n += 1;
            }
            if n == 0 {
                note(ui, "No ranked seasons yet.", muted());
            }
        });
        if pick_season.is_some() {
            self.tracker.season = pick_season;
        }
    }

    fn block_daily(&self, ui: &mut egui::Ui, seen: &Seen) {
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
        let operators = tracker::get(ctx, &format!("/profile/{}/operators", seen.id));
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
                        self.tracker.tab = Tab::Operators;
                    }
                }
            });
            ui.add_space(BETWEEN - ui.spacing().item_spacing.y);
        }
        ui.add_space(GAP);
    }

    fn block_maps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let config = seen.config;
        let maps = tracker::get(ctx, &format!("/profile/{}/maps", seen.id));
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
                    self.tracker.tab = Tab::Maps;
                }
            }
        });
        ui.add_space(GAP);
    }

    fn block_names(&self, ui: &mut egui::Ui, seen: &Seen) {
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

    fn tracker_matches(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, id: &str) {
        let matches = tracker::get(ctx, &format!("/profile/{id}/matches?limit=20"));
        if !waiting(ui, &matches) {
            return;
        }
        let Some(list) = matches.ready().and_then(Value::as_array) else { return };
        if list.is_empty() {
            return note(ui, "stats.cc has no matches for this player yet.", muted());
        }

        // The 20 together, before each on its own.
        let sum = |k: &str| list.iter().map(|m| tracker::n(&m["player_summary"][k])).sum::<f64>();
        let count = |what: &str| list.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some(what)).count() as f64;
        let (won, lost) = (count("win"), count("loss"));
        let (kills, deaths) = (sum("kills"), sum("deaths"));
        if let Some(clicked) = form(ui, config, list) {
            self.tracker.open_match = Some(clicked);
        }
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            stats(ui, 6, &[
                ("Win rate", pct(tracker::share(won, won + lost)), tf!("{} left", num(list.len() as f64 - won - lost)), rate_colour(tracker::share(won, won + lost))),
                ("K/D", format!("{:.2}", tracker::ratio(kills, deaths)), tf!("{} kills, {} deaths", num(kills), num(deaths)), kd_colour(tracker::ratio(kills, deaths))),
                ("Kills per match", format!("{:.1}", kills / list.len() as f64), tf!("{} assists", num(sum("assists"))), ink()),
                ("Headshots", pct(tracker::share(sum("headshots"), kills)), tf!("{} kills", num(sum("headshots"))), ink()),
                ("First kills", num(sum("opening_kills")), tf!("first to die in {}", num(sum("opening_deaths"))), ink()),
                ("Trades", num(sum("trades")), String::new(), ink()),
            ]);
        });
        ui.add_space(GAP);

        for m in list {
            let Some(match_id) = m["id"].as_str() else { continue };
            let open = self.tracker.open_match.as_deref() == Some(match_id);
            if match_row(ui, config, m, open).clicked() {
                self.tracker.open_match = (!open).then(|| match_id.to_string());
            }
            if open {
                let tint = outcome_colour(m["player_summary"]["outcome"].as_str().unwrap_or(""));
                ui.add_space(4.0);
                panel().stroke(Stroke::new(1.0_f32, lerp_color(line(), tint, 0.5))).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.tracker_match(ui, ctx, config, match_id, id);
                });
                ui.add_space(6.0);
            }
            ui.add_space(6.0);
        }
        ui.add_space(GAP - 6.0);
    }

    /// One finished match: both teams, and the player's own report.
    fn tracker_match(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, match_id: &str, me: &str) {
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
        let w = cols(ui.available_width(), &[(meant("Player", "Player name"), 2.5, Side::Left), ("Rank", 1.55, Side::Left), ("Rank points", 1.3, Side::Left), ("Kills", 1.15, Side::Left), ("D", 0.5, Side::Right), ("A", 0.5, Side::Right), ("K/D", 0.7, Side::Right), ("Headshots", 1.0, Side::Right), ("First kills / deaths", 1.4 * more, Side::Right), ("Trades", 0.75 * more, Side::Right)]);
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
                        let label = ui.add(egui::Label::new(bold(plain(name)).size(13.5).color(ink())).truncate().sense(Sense::click()));
                        if !mine {
                            if let Some(platform) = prof.and_then(|q| q["platform"].as_str()) {
                                if label.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Look this player up")).clicked() {
                                    look_up = Some((platform.to_string(), name.to_string()));
                                }
                            }
                        }
                        if let Some(level) = prof.map(|q| tracker::n(&q["level"])).filter(|l| *l > 0.0) {
                            ui.label(fig(plain(num(level))).size(13.0).color(faint())).on_hover_text(tx(meant("Level", "Player level")));
                        }
                        if best == Some(pid) {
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
                    r.cell(|ui| metered(ui, num(k), k / most, tint));
                    r.text(num(d), ink());
                    r.text(num(tracker::n(&p["assists"])), ink());
                    r.strong(format!("{:.2}", tracker::ratio(k, d)), kd_colour(tracker::ratio(k, d)));
                    r.text(format!("{:.0}%", tracker::share(tracker::n(&p["headshots"]), k)), ink());
                    r.text(format!("{} / {}", num(tracker::n(&p["opening_kills"])), num(tracker::n(&p["opening_deaths"]))), ink());
                    r.text(num(tracker::n(&p["trades"])), ink());
                });
            }
        }
        if let Some((platform, name)) = look_up {
            self.tracker.viewing = Some((platform, tracker::clean_name(&name)));
            self.tracker.tab = Tab::Overview;
            self.tracker.open_match = None;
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
