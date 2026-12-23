//! The Tracker tab: Rainbow Six Siege stats from stats.cc, for you or any player you look up.
//! This file is the page, its header, the overview and the matches; the tables of operators,
//! maps, the leaderboard and the search are in `tracker_tables`, the look in `tracker_look`.

use super::theme::{lerp_color, rt, toggle, ts, tx};
use super::tracker_look::*;
use super::App;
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
    pub(super) board_platform: usize,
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
                ui.label(rt("Asking stats.cc").size(12.0).color(MUTED));
            });
            false
        }
        Answer::Problem(why) => {
            note(ui, why.clone(), GOLD);
            false
        }
    }
}

/// A coloured upright mark at the start of a row.
fn pip(ui: &mut egui::Ui, colour: Color32, height: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(3.0, height), Sense::hover());
    ui.painter().rect_filled(r, Rounding::same(1.5), colour);
}

/// Two lines in a table's cell, set in the middle of its height.
fn two_lines(ui: &mut egui::Ui, top: egui::RichText, bottom: egui::RichText) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(((ui.available_height() - 35.0) / 2.0).max(0.0));
        ui.add(egui::Label::new(top).truncate());
        ui.add(egui::Label::new(bottom).truncate());
    });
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
    if minutes >= 60.0 { tf!("{} h {} min", num((minutes / 60.0).floor()), num(minutes % 60.0)) } else { tf!("{} min", num(minutes)) }
}

/// A player's part in a match, as tags: an ace, four or three kills in a round, a clutch won.
fn feats(ui: &mut egui::Ui, me: &Value) {
    let g = |k: &str| tracker::n(&me[k]);
    if g("kills_5k") > 0.0 {
        chip(ui, ts("Ace"), GOLD);
    }
    if g("kills_4k") > 0.0 {
        chip(ui, "4K", GOLD);
    }
    if g("kills_3k") > 0.0 {
        chip(ui, "3K", ACCENT);
    }
    if (1..=5).any(|i| g(&format!("clutch_1v{i}_wins")) > 0.0) {
        chip(ui, ts("Clutch"), WIN);
    }
}

/// Rank points at the end of each day Padloom has seen, oldest first, with the day under the pointer.
fn day_chart(ui: &mut egui::Ui, days: &[(String, tracker::Day)]) {
    if days.len() < 2 {
        return note(ui, "Padloom notes your rank points each day you open the tracker. Come back another day and a line starts here.", MUTED);
    }
    let points: Vec<f64> = days.iter().map(|d| d.1.rp).collect();
    let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let (lo, hi) = (lo - (hi - lo).max(20.0) * 0.15, hi + (hi - lo).max(20.0) * 0.15);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
    let plot = rect.shrink2(vec2(6.0, 8.0));
    let at = |i: usize| pos2(plot.left() + plot.width() * i as f32 / (points.len() - 1) as f32, plot.bottom() - plot.height() * ((points[i] - lo) / (hi - lo)) as f32);
    let up = points[points.len() - 1] >= points[0];
    let colour = if up { WIN } else { LOSS };
    let line: Vec<egui::Pos2> = (0..points.len()).map(at).collect();
    ui.painter().add(egui::Shape::line(line, Stroke::new(2.0_f32, colour)));
    ui.painter().circle_filled(at(points.len() - 1), 3.5, colour);
    if let Some(p) = response.hover_pos() {
        let nearest = (((p.x - plot.left()) / plot.width()).clamp(0.0, 1.0) * (points.len() - 1) as f32).round() as usize;
        ui.painter().circle_filled(at(nearest), 4.0, TEXT);
        let (day, d) = &days[nearest];
        response.on_hover_text_at_pointer(format!("{day}   {} RP   K/D {:.2}   {}", num(d.rp), d.kd, pct(d.win)));
    }
    let change = points[points.len() - 1] - points[0];
    ui.label(plain(tf!("{} RP over {} days", signed(change), days.len())).size(11.0).color(MUTED));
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

/// The season's rank points, match by match: a filled line, a mark for each match in the
/// colour of how it went, and the figures of the one under the pointer.
fn rp_chart(ui: &mut egui::Ui, config: Option<&Value>, list: &[Value]) {
    // Newest first as it comes; drawn oldest first. A match before the season's rank is
    // given has no points yet, and isn't drawn.
    let seen: Vec<&Value> = list.iter().rev().filter(|s| tracker::n(&s["rank_points"]) > 0.0).collect();
    if seen.len() < 2 {
        return note(ui, "Not enough ranked matches this season to draw.", MUTED);
    }
    let points: Vec<f64> = seen.iter().map(|s| tracker::n(&s["rank_points"])).collect();
    let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let (lo, hi) = (lo - (hi - lo).max(20.0) * 0.12, hi + (hi - lo).max(20.0) * 0.12);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 156.0), Sense::hover());
    let plot = Rect::from_min_max(pos2(rect.left() + 42.0, rect.top() + 6.0), pos2(rect.right() - 8.0, rect.bottom() - 6.0));
    let at = |i: usize, p: f64| pos2(plot.left() + plot.width() * i as f32 / (points.len() - 1) as f32, plot.bottom() - plot.height() * ((p - lo) / (hi - lo)) as f32);
    let painter = ui.painter();
    let small = FontId::proportional(10.5);
    for step in 0..=3 {
        let v = lo + (hi - lo) * step as f64 / 3.0;
        let y = plot.bottom() - plot.height() * step as f32 / 3.0;
        painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0_f32, LINE.gamma_multiply(0.7)));
        painter.text(pos2(rect.left(), y), Align2::LEFT_CENTER, num(v), small.clone(), FAINT);
    }
    let line: Vec<egui::Pos2> = points.iter().enumerate().map(|(i, p)| at(i, *p)).collect();
    let mut mesh = egui::Mesh::default();
    for (i, p) in line.iter().enumerate() {
        mesh.colored_vertex(*p, ACCENT.gamma_multiply(0.30));
        mesh.colored_vertex(pos2(p.x, plot.bottom()), ACCENT.gamma_multiply(0.0));
        if i > 0 {
            let b = (i * 2) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(line.clone(), Stroke::new(2.0_f32, ACCENT)));
    for (i, dot) in line.iter().enumerate() {
        let delta = tracker::n(&seen[i]["rank_points_delta"]);
        painter.circle_filled(*dot, 3.5, PANEL);
        painter.circle_filled(*dot, 2.5, if delta > 0.0 { WIN } else if delta < 0.0 { LOSS } else { MUTED });
    }
    if let Some(last) = line.last() {
        painter.circle_stroke(*last, 6.0, Stroke::new(1.5_f32, ACCENT));
    }
    // The match nearest the pointer.
    if let Some(pointer) = response.hover_pos() {
        let nearest = line.iter().enumerate().min_by(|a, b| (a.1.x - pointer.x).abs().total_cmp(&(b.1.x - pointer.x).abs())).map(|(i, _)| i).unwrap_or(0);
        painter.line_segment([pos2(line[nearest].x, plot.top()), pos2(line[nearest].x, plot.bottom())], Stroke::new(1.0_f32, MUTED.gamma_multiply(0.5)));
        let s = seen[nearest];
        response.on_hover_text_at_pointer(format!("{}   {} RP   {}\n{}", tracker::name(config, "ranks", s["rank"].as_str().unwrap_or("")), num(points[nearest]), signed(tracker::n(&s["rank_points_delta"])), tracker::ago(s["created_at"].as_str().unwrap_or(""))));
    }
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
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::symmetric(22.0, 16.0))).show(ctx, |ui| {
            dress(ui);
            ui.horizontal(|ui| {
                ui.label(bold(rt("Siege Tracker")).size(19.0).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // The credit stats.cc asks for, on the same screen as its numbers.
                    ui.hyperlink_to(plain("stats.cc").size(12.5), tracker::SITE);
                    ui.label(rt("Powered by").size(12.5).color(MUTED));
                    if tracker::busy() {
                        ui.spinner();
                    }
                });
            });
            ui.add_space(6.0);
            // Looking a player up is always at hand, whatever tab is open.
            self.tracker_find(ui);
            ui.add_space(8.0);

            let config = tracker::get(ctx, "/config");
            let config = config.ready().cloned();
            let config = config.as_ref();

            // Whose numbers: someone looked up, or you.
            let mine = (!cfg.tracker.username.is_empty()).then(|| (cfg.tracker.platform.clone(), cfg.tracker.username.clone())).or(self.tracker.posed_me.clone());
            let who = self.tracker.viewing.clone().or(mine.clone());

            let mut names = vec![(Tab::Overview, "Home", Glyph::Home), (Tab::Profile, if self.tracker.viewing.is_some() { "Profile" } else { "My Profile" }, Glyph::Person), (Tab::Matches, "Matches", Glyph::Pad), (Tab::Operators, "Operators", Glyph::Shield), (Tab::Maps, "Maps", Glyph::Pin), (Tab::Leaderboard, "Leaderboard", Glyph::Bars)];
            if who.is_none() {
                names.retain(|(t, ..)| matches!(t, Tab::Overview | Tab::Leaderboard));
                if self.tracker.tab != Tab::Leaderboard {
                    self.tracker.tab = Tab::Overview;
                }
            }

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let profile = who.as_ref().map(|(platform, username)| tracker::get(ctx, &format!("/profile/{platform}/{username}")));
                self.tracker_found(ui, ctx, config);
                // Your own overview opens with a greeting in place of the header.
                let greeted = self.tracker.tab == Tab::Overview && self.tracker.viewing.is_none();
                if let (false, Some((platform, username)), Some(profile)) = (greeted, &who, &profile) {
                    self.tracker_hero(ui, cfg, config, profile.ready(), platform, username, mine.is_some());
                    ui.add_space(12.0);
                }
                tabs(ui, &mut self.tracker.tab, &names);
                ui.add_space(12.0);
                match self.tracker.tab {
                    Tab::Leaderboard => self.tracker_board(ui, ctx, config),
                    tab => match &profile {
                        None => self.tracker_who(ui, cfg),
                        Some(profile) => {
                            if let (true, Some(profile)) = (waiting(ui, profile), profile.ready()) {
                                if profile["hidden"].as_bool() == Some(true) {
                                    note(ui, "This player has hidden their stats.", MUTED);
                                } else if let Some(id) = profile["id"].as_str().map(str::to_string) {
                                    match tab {
                                        Tab::Overview => self.tracker_overview(ui, ctx, cfg, config, profile, &id, who.as_ref().map_or("pc", |w| w.0.as_str())),
                                        Tab::Profile => self.tracker_profile(ui, ctx, config, profile, &id),
                                        Tab::Matches => self.tracker_matches(ui, ctx, config, &id),
                                        Tab::Operators => self.tracker_operators(ui, ctx, config, &id),
                                        _ => self.tracker_maps(ui, ctx, config, &id),
                                    }
                                }
                            }
                        }
                    },
                }
                ui.add_space(6.0);
                note(ui, "Rainbow Six Siege stats for you or any player: seasons, finished matches, operators and maps. stats.cc has a match a minute or two after it ends, not while it is played.", FAINT);
            });
        });
    }

    /// The season the page is showing: the one picked, or the one being played.
    fn chosen_season(&self, config: Option<&Value>, profile: &Value) -> Option<String> {
        let seasons = tracker::seasons_of(config, profile);
        let current = tracker::current_season(config).filter(|s| seasons.contains(s)).or_else(|| seasons.first().cloned());
        self.tracker.season.clone().filter(|s| seasons.contains(s)).or(current)
    }

    /// The top of the page: who this is, their rank, and the season's headline figures, over
    /// the season's own colour.
    #[allow(clippy::too_many_arguments)]
    fn tracker_hero(&mut self, ui: &mut egui::Ui, cfg: &mut Config, config: Option<&Value>, known: Option<&Value>, platform: &str, username: &str, have_mine: bool) {
        let season = known.and_then(|p| self.chosen_season(config, p));
        let tint = season.as_deref().map_or(ACCENT, |s| season_tint(config, s));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 124.0), Sense::hover());
        gradient(ui.painter(), rect, 14.0, |x, y| lerp_color(lerp_color(lerp_color(tint, PANEL, 0.42), PANEL, x), BG, 0.4 * y));
        ui.painter().rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, lerp_color(LINE, tint, 0.4)));
        let inner = rect.shrink2(vec2(18.0, 14.0));
        let right_w = (inner.width() * 0.46).clamp(280.0, 470.0);
        let left = Rect::from_min_max(inner.min, pos2(inner.right() - right_w - 10.0, inner.bottom()));
        let right = Rect::from_min_max(pos2(inner.right() - right_w, inner.top()), inner.max);

        // The highest of the season's ranks stands beside the name.
        let best = known.zip(season.as_deref()).and_then(|(p, s)| {
            ["ranked_season_records", "ranked_solo_season_records", "legend_season_records"].iter().map(|k| &p[*k][s]).filter(|r| r["rank"].is_string()).max_by(|a, b| tracker::n(&a["rank_points"]).total_cmp(&tracker::n(&b["rank_points"])))
        });
        let mut l = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(Layout::left_to_right(Align::Min)));
        l.set_clip_rect(left.intersect(ui.clip_rect()));
        if let Some(rank) = best.and_then(|r| r["rank"].as_str()) {
            rank_badge(&mut l, config, rank, 94.0);
            l.add_space(4.0);
        }
        l.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(bold(plain(known.and_then(|p| p["username"].as_str()).unwrap_or(username))).size(25.0).color(TEXT));
                chip(ui, tracker::name(config, "platforms", platform), MUTED);
                if self.tracker.viewing.is_none() {
                    chip(ui, ts("You"), WIN);
                }
                if let Some(p) = known {
                    chip(ui, tf!("Level {}", num(tracker::n(&p["level"]))), ACCENT);
                    if p["is_cheating_banned"].as_bool() == Some(true) {
                        chip(ui, ts("Banned for cheating"), LOSS);
                    }
                }
            });
            let Some(p) = known else { return };
            if let (Some(s), Some(r)) = (season.as_deref(), best) {
                let rank = r["rank"].as_str().unwrap_or("");
                ui.horizontal(|ui| {
                    ui.label(bold(plain(tracker::name(config, "ranks", rank))).size(14.0).color(rank_tint(config, rank)));
                    ui.label(plain(tf!("{} RP", num(tracker::n(&r["rank_points"])))).size(13.0).color(TEXT));
                    ui.label(plain(format!("{} {}", season_code(config, s), tracker::name(config, "seasons", s))).size(12.0).color(lerp_color(tint, TEXT, 0.55)));
                });
            }
            let mut facts = Vec::new();
            if tracker::n(&p["views"]) > 0.0 {
                facts.push(tf!("{} views", num(tracker::n(&p["views"]))));
            }
            if let Some(at) = p["last_played_at"].as_str() {
                facts.push(tf!("last played {}", tracker::ago(at)));
            }
            if let Some(at) = p["updated_at"].as_str() {
                facts.push(tf!("updated {}", tracker::ago(at)));
            }
            ui.add(egui::Label::new(plain(facts.join("    ")).size(11.5).color(MUTED)).truncate());
            let shown = p["username"].as_str().unwrap_or(username);
            let mut past: Vec<&str> = p["username_history"].as_array().into_iter().flatten().filter_map(|h| h["username"].as_str()).filter(|n| *n != shown).collect();
            past.dedup();
            if !past.is_empty() {
                ui.add(egui::Label::new(plain(tf!("Also known as {}", past.join(", "))).size(11.5).color(FAINT)).truncate());
            }
        });

        let mut r = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(Layout::top_down(Align::Max)));
        r.allocate_ui_with_layout(vec2(right_w, 28.0), Layout::right_to_left(Align::Center), |ui| {
            if self.tracker.viewing.is_some() {
                if btn(ui, if have_mine { "Back to me" } else { "Close" }).clicked() {
                    self.tracker.viewing = None;
                    self.tracker.open_match = None;
                }
                if btn_main(ui, "Claim profile", true).on_hover_text(tx("Remembers this player as you: the tracker opens on it from now on")).clicked() {
                    cfg.tracker.platform = platform.to_string();
                    cfg.tracker.username = known.and_then(|p| p["username"].as_str()).map(tracker::clean_name).filter(|n| !n.is_empty()).unwrap_or_else(|| username.to_string());
                    self.tracker.viewing = None;
                    self.tracker.tab = Tab::Overview;
                }
            } else if btn(ui, "Change player").clicked() {
                self.tracker.my_name = cfg.tracker.username.clone();
                cfg.tracker.username.clear();
            }
            if btn(ui, "Refresh").on_hover_text(tx("Asks stats.cc again. Its own numbers change a minute or two after a match ends")).clicked() {
                if let Some(id) = known.and_then(|p| p["id"].as_str()) {
                    tracker::forget(id, platform, username);
                }
            }
        });
        r.add_space(14.0);
        if let (Some(p), Some(s)) = (known, season.as_deref()) {
            let t = tracker::totals(config, p, s, None);
            r.allocate_ui_with_layout(vec2(right_w, 52.0), Layout::right_to_left(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // Given right to left, so the last is the leftmost.
                for (label, value, colour) in [("Matches", num(t.matches), TEXT), ("Headshots", pct(t.headshot_rate()), TEXT), ("Win rate", pct(t.win_rate()), rate_colour(t.win_rate())), ("K/D", format!("{:.2}", t.kd()), kd_colour(t.kd()))] {
                    let wide = ((right_w - 18.0) / 4.0).min(108.0);
                    ui.allocate_ui_with_layout(vec2(wide, 52.0), Layout::top_down(Align::Max), |ui| {
                        ui.set_width(wide);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(rt(label).size(11.0).color(MUTED));
                        ui.label(bold(plain(value)).size(23.0).color(colour));
                    });
                }
            });
        }
    }

    /// Asked once: which player is you.
    fn tracker_who(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        boxed(ui, "Which player are you?", None, |ui| {
            note(ui, "Your Ubisoft name, as it shows in Siege. Padloom looks it up on stats.cc; nothing about you is sent anywhere else. You can also search for a player above, open them and press Claim profile.", MUTED);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let typed = ui.add(egui::TextEdit::singleline(&mut self.tracker.my_name).hint_text(tx("Ubisoft name")).desired_width(260.0).margin(egui::Margin::symmetric(10.0, 7.0)));
                let options: Vec<(usize, &str)> = PLATFORMS.iter().enumerate().map(|(i, (_, name))| (i, *name)).collect();
                pick(ui, &mut self.tracker.my_platform, &options);
                let name = tracker::clean_name(&self.tracker.my_name);
                let go = btn_main(ui, "Show my stats", !name.is_empty()).clicked() || (typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.is_empty());
                if go {
                    cfg.tracker.username = name;
                    cfg.tracker.platform = PLATFORMS[self.tracker.my_platform.min(2)].0.to_string();
                }
            });
        });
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
        Some((Seen { config, profile, id, season, playlist, when, ranks, totals }, seasons, playlists))
    }

    /// The season and the playlist, to choose.
    fn season_pickers(&mut self, ui: &mut egui::Ui, seen: &Seen, seasons: &[String], playlists: &[String]) {
        ui.horizontal(|ui| {
            ui.label(rt("Season").size(12.0).color(MUTED));
            egui::ComboBox::from_id_salt("tracker-season").width(190.0).selected_text(plain(format!("{} {}", season_code(seen.config, &seen.season), tracker::name(seen.config, "seasons", &seen.season)))).show_ui(ui, |ui| {
                for s in seasons {
                    if ui.selectable_label(*s == seen.season, plain(format!("{} {}", season_code(seen.config, s), tracker::name(seen.config, "seasons", s)))).clicked() {
                        self.tracker.season = Some(s.clone());
                    }
                }
            });
            ui.add_space(10.0);
            ui.label(rt("Playlist").size(12.0).color(MUTED));
            egui::ComboBox::from_id_salt("tracker-playlist").width(150.0).selected_text(seen.playlist.as_deref().map_or_else(|| rt("All"), |p| plain(tracker::name(seen.config, "playlists", p)))).show_ui(ui, |ui| {
                if ui.selectable_label(seen.playlist.is_none(), rt("All")).clicked() {
                    self.tracker.playlist = None;
                }
                for p in playlists {
                    if ui.selectable_label(seen.playlist.as_ref() == Some(p), plain(tracker::name(seen.config, "playlists", p))).clicked() {
                        self.tracker.playlist = Some(p.clone());
                    }
                }
            });
        });
        ui.add_space(10.0);
    }

    /// The overview: how the season is going, at a glance.
    #[allow(clippy::too_many_arguments)]
    fn tracker_overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, profile: &Value, id: &str, platform: &str) {
        let Some((seen, seasons, playlists)) = self.tracker_seen(config, profile, id) else {
            return note(ui, "stats.cc has no matches for this player yet.", MUTED);
        };
        // Your own overview greets you; someone else's has their header above it.
        if self.tracker.viewing.is_none() {
            let name = profile["username"].as_str().unwrap_or(&cfg.tracker.username).to_string();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(bold(plain(tf!("Welcome back, {}", name))).size(25.0).color(TEXT));
                    let mut line = tf!("Here is how {} is going for you", tracker::name(config, "seasons", &seen.season));
                    if let Some(at) = profile["last_played_at"].as_str() {
                        line = format!("{line}    {}", tf!("last played {}", tracker::ago(at)));
                    }
                    ui.label(plain(line).size(12.5).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if btn(ui, "Change player").on_hover_text(tx("Stops remembering this player as you, so you can claim another")).clicked() {
                        self.tracker.my_name = cfg.tracker.username.clone();
                        cfg.tracker.username.clear();
                    }
                    if btn(ui, "Refresh").on_hover_text(tx("Asks stats.cc again. Its own numbers change a minute or two after a match ends")).clicked() {
                        tracker::forget(id, platform, &name);
                    }
                });
            });
            ui.add_space(10.0);
        }
        self.season_pickers(ui, &seen, &seasons, &playlists);
        self.block_trends(ui, &seen, &seasons);

        // The latest matches day by day: how many, and how they went.
        let matches = tracker::get(ctx, &format!("/profile/{id}/matches?limit=20"));
        let days = matches.ready().and_then(Value::as_array).map(|l| by_day(l));
        let full = ui.available_width();
        let wide = full >= 760.0;
        let half = if wide { (full - 10.0) / 2.0 } else { full };
        let charts = |ui: &mut egui::Ui, which: usize| {
            let (title, colour) = if which == 0 { ("Matches played", ACCENT) } else { ("K/D trend", GOLD) };
            boxed(ui, title, Some(ts("by day, over the latest 20 matches")), |ui| match &days {
                None => {
                    waiting(ui, &matches);
                }
                Some(days) if which == 0 => area_chart(ui, 150.0, &days.iter().map(|d| (d.0.clone(), d.1)).collect::<Vec<_>>(), colour, |v| num(v)),
                Some(days) => area_chart(ui, 150.0, &days.iter().map(|d| (d.0.clone(), tracker::ratio(d.2, d.3))).collect::<Vec<_>>(), colour, |v| format!("{v:.2}")),
            });
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for which in 0..2 {
                    ui.allocate_ui_with_layout(vec2(half, 10.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(half);
                        charts(ui, which);
                    });
                }
            });
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.allocate_ui_with_layout(vec2(half, 10.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(half);
                    self.block_operators(ui, ctx, &seen);
                });
                ui.allocate_ui_with_layout(vec2(half, 10.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(half);
                    self.block_maps(ui, ctx, &seen);
                });
            });
        } else {
            charts(ui, 0);
            charts(ui, 1);
            self.block_operators(ui, ctx, &seen);
            self.block_maps(ui, ctx, &seen);
        }
        self.block_latest(ui, ctx, &seen);
        self.block_card(ui, cfg);

        if self.tracker.preview {
            match tracker::get(ctx, &format!("/profile/{id}/matches?limit=20")) {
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
        let Some((seen, seasons, playlists)) = self.tracker_seen(config, profile, id) else {
            return note(ui, "stats.cc has no matches for this player yet.", MUTED);
        };
        self.season_pickers(ui, &seen, &seasons, &playlists);
        let full = ui.available_width();
        if full >= 860.0 {
            let side = (full * 0.34).clamp(300.0, 400.0);
            let main = full - side - 10.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.allocate_ui_with_layout(vec2(side, 10.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(side);
                    self.profile_side(ui, ctx, &seen, &seasons);
                });
                ui.allocate_ui_with_layout(vec2(main, 10.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(main);
                    self.profile_main(ui, ctx, &seen);
                });
            });
        } else {
            self.profile_main(ui, ctx, &seen);
            self.profile_side(ui, ctx, &seen, &seasons);
        }
    }

    fn profile_side(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen, seasons: &[String]) {
        self.block_rank(ui, seen);
        self.block_day(ui, ctx, seen);
        self.block_seasons(ui, seen, seasons);
        self.block_daily(ui, seen);
        self.block_names(ui, seen);
    }

    fn profile_main(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        self.block_rp(ui, ctx, seen);
        self.block_days(ui, ctx, seen);
        self.block_season(ui, seen);
        self.block_playlists(ui, seen);
        self.block_ladder(ui, seen);
    }

    /// The season's four headline figures, each beside the season before.
    fn block_trends(&self, ui: &mut egui::Ui, seen: &Seen, seasons: &[String]) {
        let t = seen.totals;
        let before = seasons.iter().position(|s| *s == seen.season).and_then(|i| seasons.get(i + 1)).map(|s| tracker::totals(seen.config, seen.profile, s, seen.playlist.as_deref())).filter(|b| b.matches > 0.0);
        let per_match = |t: &tracker::Totals| tracker::ratio(t.kills, t.matches);
        let cards = [
            ("Matches played", num(t.matches), t.matches, before.map(|b| (b.matches, num(b.matches)))),
            ("Win rate", pct(t.win_rate()), t.win_rate(), before.map(|b| (b.win_rate(), pct(b.win_rate())))),
            ("K/D", format!("{:.2}", t.kd()), t.kd(), before.map(|b| (b.kd(), format!("{:.2}", b.kd())))),
            ("Kills per match", format!("{:.1}", per_match(&t)), per_match(&t), before.map(|b| (per_match(&b), format!("{:.1}", per_match(&b))))),
        ];
        let full = ui.available_width();
        let columns = if full >= 700.0 { 4 } else { 2 };
        let width = (full - 10.0 * (columns as f32 - 1.0)) / columns as f32;
        for line in cards.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (label, value, now, was) in line {
                    trend_card(ui, width, label, value.clone(), *now, was.clone());
                }
            });
            ui.add_space(10.0);
        }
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
        let session = |m: &Value| ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|key| m[*key].clone()).find(|s| s.is_object());
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let (today, yesterday) = (crate::health::day_of(now), crate::health::day_of(now.saturating_sub(86_400)));

        // The last seven days in one line.
        let week: Vec<&Value> = list.iter().filter(|m| tracker::seconds_of(m["ended_at"].as_str().unwrap_or("")).is_some_and(|at| now as i64 - at < 7 * 86_400)).collect();
        if !week.is_empty() {
            let sum = |k: &str| week.iter().map(|m| tracker::n(&m["player_summary"][k])).sum::<f64>();
            let won = week.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some("win")).count() as f64;
            let lost = week.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some("loss")).count() as f64;
            let rp: f64 = week.iter().filter_map(|m| session(m)).map(|s| tracker::n(&s["rank_points_delta"])).sum();
            let (rate, kd) = (tracker::share(won, won + lost), tracker::ratio(sum("kills"), sum("deaths")));
            boxed(ui, "Past 7 days", Some(ts("from the latest 20 matches")), |ui| {
                stats(ui, 5, &[
                    ("Matches", num(week.len() as f64), String::new(), TEXT),
                    ("Rank points", signed(rp), String::new(), if rp > 0.0 { WIN } else if rp < 0.0 { LOSS } else { TEXT }),
                    ("Win rate", pct(rate), String::new(), rate_colour(rate)),
                    ("K/D", format!("{kd:.2}"), String::new(), kd_colour(kd)),
                    ("Kills per match", format!("{:.1}", tracker::ratio(sum("kills"), week.len() as f64)), String::new(), TEXT),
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
            let rp: f64 = group.iter().filter_map(|m| session(m)).map(|s| tracker::n(&s["rank_points_delta"])).sum();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if day == today || day == yesterday {
                    ui.label(bold(rt(if day == today { "Today" } else { "Yesterday" })).size(17.0).color(TEXT));
                    ui.label(plain(day.as_str()).size(12.0).color(FAINT));
                } else {
                    ui.label(bold(plain(day.as_str())).size(17.0).color(TEXT));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if rp != 0.0 {
                        chip(ui, tf!("{} RP", signed(rp)), if rp > 0.0 { WIN } else { LOSS });
                    }
                    ui.label(bold(plain(tf!("{} lost", lost))).size(12.0).color(LOSS));
                    ui.label(bold(plain(tf!("{} won", won))).size(12.0).color(WIN));
                    ui.label(plain(tf!("{} matches", group.len())).size(12.0).color(MUTED));
                    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width().max(0.0), 1.0), Sense::hover());
                    ui.painter().rect_filled(line, Rounding::ZERO, LINE);
                });
            });
            ui.add_space(4.0);
            for m in group {
                let me = &m["player_summary"];
                let team = (me["team"].as_u64().unwrap_or(0) as usize).min(1);
                let outcome = me["outcome"].as_str().unwrap_or("");
                let tint = outcome_colour(outcome);
                let (k, d, a) = (tracker::n(&me["kills"]), tracker::n(&me["deaths"]), tracker::n(&me["assists"]));
                let (name, kind) = mode_label(config, m["mode"].as_str().unwrap_or(""));
                let width = ui.available_width();
                let (rect, response) = ui.allocate_exact_size(vec2(width, 58.0), Sense::click());
                let hot = response.hovered();
                let p = ui.painter();
                p.rect_filled(rect, Rounding::same(10.0), lerp_color(PANEL, tint, if hot { 0.14 } else { 0.07 }));
                p.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, lerp_color(LINE, tint, 0.35)));
                p.rect_filled(Rect::from_min_max(pos2(rect.left() + 1.0, rect.top() + 9.0), pos2(rect.left() + 4.0, rect.bottom() - 9.0)), Rounding::same(1.5), tint);
                let w = widths(width - 28.0, &[2.6, 1.6, 1.7, 1.2]);
                let mut x = rect.left() + 16.0;
                let cell = |n: usize, x: &mut f32| {
                    let r = Rect::from_min_max(pos2(*x, rect.top() + 8.0), pos2(*x + w[n] - 6.0, rect.bottom() - 8.0));
                    *x += w[n];
                    r
                };
                // Which mode and map, and when.
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(cell(0, &mut x)).layout(Layout::top_down(Align::Min)));
                c.spacing_mut().item_spacing.y = 1.0;
                c.add(egui::Label::new(plain(if kind.is_empty() { name.clone() } else { format!("{name}  /  {kind}") }).size(10.5).color(MUTED)).truncate());
                c.horizontal(|ui| {
                    ui.add(egui::Label::new(bold(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or("")))).size(14.5).color(TEXT)).truncate());
                    ui.label(plain(tracker::ago(m["ended_at"].as_str().unwrap_or(""))).size(11.0).color(FAINT));
                    if outcome != "win" && outcome != "loss" {
                        ui.label(plain(tracker::name(config, "profile_match_outcomes", outcome)).size(11.0).color(FAINT));
                    }
                });
                // The score, and the rounds with several kills.
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(cell(1, &mut x)).layout(Layout::top_down(Align::Center)));
                c.spacing_mut().item_spacing.y = 2.0;
                c.label(bold(plain(format!("{} \u{2013} {}", tracker::n(&m["scores"][team]), tracker::n(&m["scores"][1 - team])))).size(16.0).color(tint));
                let feats: Vec<String> = [("kills_5k", "5K"), ("kills_4k", "4K"), ("kills_3k", "3K"), ("kills_2k", "2K")].iter().filter(|(key, _)| tracker::n(&me[*key]) > 0.0).take(2).map(|(key, tag)| if tracker::n(&me[*key]) > 1.0 { format!("{tag} \u{00D7}{}", num(tracker::n(&me[*key]))) } else { tag.to_string() }).collect();
                if !feats.is_empty() {
                    let room = c.available_width();
                    c.allocate_ui_with_layout(vec2(room, 16.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let wide: f32 = feats.iter().map(|f| ui.painter().layout_no_wrap(f.clone(), FontId::proportional(11.0), TEXT).size().x + 12.0).sum::<f32>() + 4.0 * (feats.len() as f32 - 1.0);
                        ui.add_space(((room - wide) / 2.0).max(0.0));
                        for f in &feats {
                            chip(ui, f.as_str(), ACCENT);
                        }
                    });
                }
                // The rank it left you at.
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(cell(2, &mut x)).layout(Layout::left_to_right(Align::Center)));
                if let Some(s) = session(m) {
                    let delta = tracker::n(&s["rank_points_delta"]);
                    rank_badge(&mut c, config, s["rank"].as_str().unwrap_or(""), 34.0);
                    c.label(bold(plain(num(tracker::n(&s["rank_points"])))).size(15.0).color(TEXT));
                    chip(&mut c, signed(delta), if delta >= 0.0 { WIN } else { LOSS });
                }
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(cell(3, &mut x)).layout(Layout::top_down(Align::Max)));
                c.spacing_mut().item_spacing.y = 1.0;
                c.label(rt("K / D / A").size(10.5).color(MUTED));
                c.label(bold(plain(format!("{} / {} / {}", num(k), num(d), num(a)))).size(15.0).color(TEXT));
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    open = m["id"].as_str().map(str::to_string);
                }
                ui.add_space(6.0);
            }
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            if btn(ui, "View all matches").clicked() {
                self.tracker.tab = Tab::Matches;
                self.tracker.open_match = None;
            }
        });
        ui.add_space(10.0);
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
                ring(ui, 112.0, t.win_rate() / 100.0, rate_colour(t.win_rate()), pct(t.win_rate()), "Win rate");
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.add_space(2.0);
                    stats(ui, 4, &[
                        ("Matches", num(t.matches), String::new(), TEXT),
                        ("Wins", num(t.wins), String::new(), WIN),
                        ("Losses", num(t.losses), String::new(), LOSS),
                        ("Left early", num(t.abandons), String::new(), MUTED),
                        ("K/D", format!("{:.2}", t.kd()), String::new(), kd_colour(t.kd())),
                        ("KDA", format!("{:.2}", tracker::ratio(t.kills + t.assists, t.deaths)), String::new(), TEXT),
                        ("Kills per match", format!("{:.1}", tracker::ratio(t.kills, t.matches)), String::new(), TEXT),
                        ("Headshots", pct(t.headshot_rate()), String::new(), TEXT),
                        ("Kills", num(t.kills), String::new(), TEXT),
                        ("Deaths", num(t.deaths), String::new(), TEXT),
                        ("Assists", num(t.assists), String::new(), TEXT),
                        ("Headshot kills", num(t.headshots), String::new(), TEXT),
                    ]);
                });
            });
            ui.add_space(2.0);
            split_bar(ui, ui.available_width(), 8.0, &[(t.wins, WIN), (t.losses, LOSS), (t.abandons, FAINT)]);
            ui.horizontal(|ui| {
                ui.label(plain(tf!("{} won", num(t.wins))).size(11.0).color(WIN));
                ui.label(plain(tf!("{} lost", num(t.losses))).size(11.0).color(LOSS));
                ui.label(plain(tf!("{} left", num(t.abandons))).size(11.0).color(FAINT));
            });
        });
    }

    fn block_rp(&self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let (config, id) = (seen.config, seen.id);
        let sessions = tracker::get(ctx, &format!("/profile/{id}/sessions"));
        let list = sessions.ready().and_then(Value::as_array);
        let side = list.and_then(|l| l.first()).map(|s| tf!("{} matches, now {} RP", l_len(list), num(tracker::n(&s["rank_points"]))));
        boxed(ui, "Rank points this season", side, |ui| {
            let Some(list) = list else {
                waiting(ui, &sessions);
                return;
            };
            rp_chart(ui, config, list);
            // The same matches as marks, oldest first: won, lost, and by how much.
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for s in list.iter().rev() {
                    let delta = tracker::n(&s["rank_points_delta"]);
                    let (r, shown) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                    ui.painter().rect_filled(r, Rounding::same(4.0), if delta > 0.0 { WIN } else if delta < 0.0 { LOSS } else { LINE }.gamma_multiply(0.85));
                    shown.on_hover_text(format!("{} RP   {}", signed(delta), tracker::ago(s["created_at"].as_str().unwrap_or(""))));
                }
            });
        });
    }

    fn block_latest(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let (config, id) = (seen.config, seen.id);
        let matches = tracker::get(ctx, &format!("/profile/{id}/matches?limit=20"));
        let mut open = None;
        boxed(ui, "Latest matches", None, |ui| {
            let Some(list) = matches.ready().and_then(Value::as_array) else {
                waiting(ui, &matches);
                return;
            };
            if list.is_empty() {
                return note(ui, "stats.cc has no matches for this player yet.", MUTED);
            }
            let w = widths(ui.available_width(), &[1.0, 2.2, 0.7, 1.0, 0.6, 1.2]);
            header(ui, &w, &["Result", "Map", "Score", "K / D / A", "K/D", "Rank points"], None);
            for (n, m) in list.iter().take(8).enumerate() {
                let me = &m["player_summary"];
                let team = (me["team"].as_u64().unwrap_or(0) as usize).min(1);
                let outcome = me["outcome"].as_str().unwrap_or("");
                let tint = outcome_colour(outcome);
                let (k, d, a) = (tracker::n(&me["kills"]), tracker::n(&me["deaths"]), tracker::n(&me["assists"]));
                let clicked = row(ui, &w, 34.0, stripe(n), |r| {
                    r.cell(|ui| {
                        pip(ui, tint, 18.0);
                        ui.label(bold(plain(tracker::name(config, "profile_match_outcomes", outcome))).size(12.5).color(tint));
                    });
                    r.cell(|ui| {
                        ui.label(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or(""))).size(12.5).color(TEXT));
                        ui.add(egui::Label::new(plain(tracker::ago(m["ended_at"].as_str().unwrap_or(""))).size(11.0).color(FAINT)).truncate());
                    });
                    r.strong(format!("{} \u{2013} {}", tracker::n(&m["scores"][team]), tracker::n(&m["scores"][1 - team])), TEXT);
                    r.text(format!("{} / {} / {}", num(k), num(d), num(a)), TEXT);
                    r.strong(format!("{:.2}", tracker::ratio(k, d)), kd_colour(tracker::ratio(k, d)));
                    r.cell(|ui| {
                        if let Some(s) = ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|key| &m[*key]).find(|s| s.is_object()) {
                            let rp = tracker::n(&s["rank_points_delta"]);
                            rank_badge(ui, config, s["rank"].as_str().unwrap_or(""), 24.0);
                            ui.label(bold(plain(tf!("{} RP", signed(rp)))).size(12.5).color(if rp >= 0.0 { WIN } else { LOSS }));
                        }
                    });
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
                if clicked {
                    open = m["id"].as_str().map(str::to_string);
                }
            }
        });
        if open.is_some() {
            self.tracker.open_match = open;
            self.tracker.tab = Tab::Matches;
        }
    }

    fn block_playlists(&self, ui: &mut egui::Ui, seen: &Seen) {
        let config = seen.config;
        boxed(ui, "Playlists this season", None, |ui| {
            let mut modes: Vec<(&String, &Value)> = seen.profile["season_mode_records"][&seen.season].as_object().into_iter().flatten().collect();
            modes.sort_by(|a, b| tracker::n(&b.1["matches"]).total_cmp(&tracker::n(&a.1["matches"])));
            let w = widths(ui.available_width(), &[2.0, 0.8, 1.0, 1.5, 0.6, 0.6, 0.9, 1.2]);
            header(ui, &w, &["Playlist", "Matches", "Won \u{2013} lost", "Win rate", "K/D", "KDA", "Headshots", "Kills per match"], None);
            for (n, (mode, rec)) in modes.into_iter().enumerate() {
                let g = |k: &str| tracker::n(&rec[k]);
                let (name, kind) = mode_label(config, mode);
                row(ui, &w, 30.0, stripe(n), |r| {
                    r.cell(|ui| {
                        ui.label(bold(plain(name)).size(12.5).color(TEXT));
                        ui.add(egui::Label::new(plain(kind).size(11.0).color(FAINT)).truncate());
                    });
                    r.text(num(g("matches")), TEXT);
                    r.text(format!("{} \u{2013} {}", num(g("wins")), num(g("losses"))), MUTED);
                    r.cell(|ui| metered(ui, format!("{:.0}%", g("wr")), g("wr") / 100.0, rate_colour(g("wr")), TEXT));
                    r.strong(format!("{:.2}", g("kd")), kd_colour(g("kd")));
                    r.text(format!("{:.2}", g("kda")), TEXT);
                    r.text(format!("{:.0}%", g("hs")), TEXT);
                    r.text(format!("{:.1}", g("kpm")), TEXT);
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
                    let room = (ui.available_width() - 190.0).max(160.0);
                    ui.allocate_ui_with_layout(vec2(room, 10.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(room);
                        note(ui, "While Siege is running, Padloom asks stats.cc every few minutes and puts your result, rank points and report in the corner of the screen when a match is in, a minute or two after it ends. It never takes the mouse or the keyboard.", MUTED);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        toggle(ui, &mut cfg.tracker.card);
                        if btn(ui, "Show the last one now").clicked() {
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
                    ui.add_space(8.0);
                }
                any = true;
                let (tint, points) = (rank_tint(config, rank), tracker::n(&rec["rank_points"]));
                ui.horizontal(|ui| {
                    rank_badge(ui, config, rank, 64.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(4.0);
                        ui.label(rt(queue).size(11.0).color(MUTED));
                        ui.label(bold(plain(tracker::name(config, "ranks", rank))).size(18.0).color(tint));
                        ui.label(bold(plain(tf!("{} RP", num(points)))).size(13.0).color(TEXT));
                    });
                });
                if let Some((share, to_go, next)) = progress(config, &seen.season, rank, points) {
                    bar(ui, ui.available_width(), share, tint);
                    ui.label(plain(tf!("{} RP to {}", num(to_go), tracker::name(config, "ranks", next))).size(11.0).color(MUTED));
                }
                if let Some(best) = rec["max_rank"].as_str() {
                    ui.label(plain(tf!("best {} at {} RP", tracker::name(config, "ranks", best), num(tracker::n(&rec["max_rank_points"])))).size(11.0).color(FAINT));
                }
            }
            if !any {
                note(ui, "No ranked matches this season.", MUTED);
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
                return note(ui, "No matches in the last day.", MUTED);
            }
            let (rp, streak) = (g("rank_points_delta"), g("streak"));
            stats(ui, 3, &[
                ("Matches", num(g("matches")), tf!("{} left", num(g("abandons"))), TEXT),
                ("Won \u{2013} lost", format!("{} \u{2013} {}", num(g("wins")), num(g("losses"))), String::new(), rate_colour(tracker::share(g("wins"), g("wins") + g("losses")))),
                ("Rank points", signed(rp), String::new(), if rp > 0.0 { WIN } else if rp < 0.0 { LOSS } else { TEXT }),
                ("K/D", format!("{:.2}", tracker::ratio(g("kills"), g("deaths"))), String::new(), kd_colour(tracker::ratio(g("kills"), g("deaths")))),
                ("Kills", num(g("kills")), tf!("{} deaths", num(g("deaths"))), TEXT),
                ("Streak", if streak >= 0.0 { tf!("{} won", num(streak)) } else { tf!("{} lost", num(-streak)) }, String::new(), if streak > 0.0 { WIN } else if streak < 0.0 { LOSS } else { TEXT }),
            ]);
        });
    }

    fn block_seasons(&mut self, ui: &mut egui::Ui, seen: &Seen, seasons: &[String]) {
        let (config, profile) = (seen.config, seen.profile);
        // Every season the player has a rank in, each with the higher of its queues' peaks.
        let mut pick_season = None;
        boxed(ui, "Seasons", None, |ui| {
            let w = widths(ui.available_width(), &[1.9, 1.6, 0.8]);
            header(ui, &w, &["Season", "Peak rank", "Peak RP"], None);
            let mut n = 0;
            for s in seasons {
                let peak = ["ranked_season_records", "ranked_solo_season_records", "legend_season_records"].iter().map(|k| &profile[*k][s.as_str()]).filter(|r| r["max_rank"].is_string()).max_by(|a, b| tracker::n(&a["max_rank_points"]).total_cmp(&tracker::n(&b["max_rank_points"])));
                let Some(peak) = peak else { continue };
                let rank = peak["max_rank"].as_str().unwrap_or("");
                let on = *s == seen.season;
                let clicked = row(ui, &w, 32.0, if on { Some(ACCENT.gamma_multiply(0.12)) } else { stripe(n) }, |r| {
                    r.cell(|ui| {
                        pip(ui, season_tint(config, s), 18.0);
                        ui.label(plain(season_code(config, s)).size(11.0).color(FAINT));
                        ui.add(egui::Label::new(plain(tracker::name(config, "seasons", s)).size(12.5).color(TEXT)).truncate());
                    });
                    r.cell(|ui| rank_cell(ui, config, rank, 24.0));
                    r.strong(num(tracker::n(&peak["max_rank_points"])), TEXT);
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
                if clicked {
                    pick_season = Some(s.clone());
                }
                n += 1;
            }
            if n == 0 {
                note(ui, "No ranked seasons yet.", MUTED);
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

    fn block_operators(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let (config, id) = (seen.config, seen.id);
        let operators = tracker::get(ctx, &format!("/profile/{id}/operators"));
        let mut go = None;
        boxed(ui, "Most played operators", None, |ui| {
            let Some(list) = operators.ready().and_then(Value::as_array) else {
                waiting(ui, &operators);
                return;
            };
            let mut rows: Vec<&Value> = list.iter().filter(|o| tracker::n(&o["rounds_played"]) > 0.0).collect();
            rows.sort_by(|a, b| tracker::n(&b["rounds_played"]).total_cmp(&tracker::n(&a["rounds_played"])));
            let w = widths(ui.available_width(), &[1.5, 0.8, 1.5, 0.7]);
            header(ui, &w, &["Operator", "Rounds", "Rounds won", "K/D"], None);
            for (n, o) in rows.into_iter().take(6).enumerate() {
                let slug = o["operator"].as_str().unwrap_or("");
                let g = |k: &str| tracker::n(&o[k]);
                let (won, kd) = (tracker::share(g("wins"), g("wins") + g("losses")), tracker::ratio(g("kills"), g("deaths")));
                if row(ui, &w, 28.0, stripe(n), |r| {
                    r.cell(|ui| {
                        operator_icon(ui, slug, 24.0, tracker::colour(config, "operators", slug).map_or(MUTED, rgb));
                        ui.add(egui::Label::new(bold(plain(tracker::name(config, "operators", slug))).size(12.5).color(TEXT)).truncate());
                    });
                    r.text(num(g("rounds_played")), MUTED);
                    r.cell(|ui| metered(ui, format!("{won:.0}%"), won / 100.0, rate_colour(won), TEXT));
                    r.strong(format!("{kd:.2}"), kd_colour(kd));
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                {
                    go = Some(Tab::Operators);
                }
            }
        });
        if let Some(tab) = go {
            self.tracker.tab = tab;
        }
    }

    fn block_maps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, seen: &Seen) {
        let (config, id) = (seen.config, seen.id);
        let mut go = None;
        let maps = tracker::get(ctx, &format!("/profile/{id}/maps"));
        boxed(ui, "Most played maps", None, |ui| {
            let Some(list) = maps.ready().and_then(Value::as_array) else {
                waiting(ui, &maps);
                return;
            };
            let mut rows: Vec<&Value> = list.iter().filter(|m| tracker::n(&m["matches_played"]) > 0.0).collect();
            rows.sort_by(|a, b| tracker::n(&b["matches_played"]).total_cmp(&tracker::n(&a["matches_played"])));
            let w = widths(ui.available_width(), &[1.5, 0.8, 1.5, 0.7]);
            header(ui, &w, &["Map", "Matches", "Matches won", "K/D"], None);
            for (n, m) in rows.into_iter().take(6).enumerate() {
                let g = |k: &str| tracker::n(&m[k]);
                let (won, kd) = (tracker::share(g("wins"), g("wins") + g("losses")), tracker::ratio(g("kills"), g("deaths")));
                if row(ui, &w, 28.0, stripe(n), |r| {
                    r.strong(tracker::name(config, "maps", m["map"].as_str().unwrap_or("")), TEXT);
                    r.text(num(g("matches_played")), MUTED);
                    r.cell(|ui| metered(ui, format!("{won:.0}%"), won / 100.0, rate_colour(won), TEXT));
                    r.strong(format!("{kd:.2}"), kd_colour(kd));
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                {
                    go = Some(Tab::Maps);
                }
            }
        });
        if let Some(tab) = go {
            self.tracker.tab = tab;
        }
    }

    fn block_names(&self, ui: &mut egui::Ui, seen: &Seen) {
        let profile = seen.profile;
        let names: Vec<&Value> = profile["username_history"].as_array().into_iter().flatten().collect();
        if names.len() > 1 {
            boxed(ui, "Names", None, |ui| {
                for h in names.iter().take(8) {
                    ui.horizontal(|ui| {
                        ui.label(plain(h["username"].as_str().unwrap_or("?")).size(12.5).color(TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(plain(tracker::ago(h["created_at"].as_str().unwrap_or(""))).size(11.0).color(FAINT));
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
            return note(ui, "stats.cc has no matches for this player yet.", MUTED);
        }

        // The 20 together, before each on its own.
        let sum = |k: &str| list.iter().map(|m| tracker::n(&m["player_summary"][k])).sum::<f64>();
        let count = |what: &str| list.iter().filter(|m| m["player_summary"]["outcome"].as_str() == Some(what)).count() as f64;
        let (won, lost) = (count("win"), count("loss"));
        let rp: f64 = list.iter().filter_map(|m| ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|k| &m[*k]).find(|s| s.is_object())).filter_map(gained).sum();
        let (kills, deaths) = (sum("kills"), sum("deaths"));
        boxed(ui, "The 20 most recent matches", None, |ui| {
            ui.horizontal(|ui| {
                ring(ui, 96.0, tracker::share(won, won + lost) / 100.0, rate_colour(tracker::share(won, won + lost)), format!("{:.0}%", tracker::share(won, won + lost)), "Win rate");
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    stats(ui, 6, &[
                        ("Won \u{2013} lost", format!("{} \u{2013} {}", num(won), num(lost)), tf!("{} left", num(list.len() as f64 - won - lost)), TEXT),
                        ("K/D", format!("{:.2}", tracker::ratio(kills, deaths)), tf!("{} kills, {} deaths", num(kills), num(deaths)), kd_colour(tracker::ratio(kills, deaths))),
                        ("Kills per match", format!("{:.1}", kills / list.len() as f64), tf!("{} assists", num(sum("assists"))), TEXT),
                        ("Headshots", pct(tracker::share(sum("headshots"), kills)), String::new(), TEXT),
                        ("First kills", num(sum("opening_kills")), tf!("first to die in {}", num(sum("opening_deaths"))), TEXT),
                        ("Rank points", signed(rp), String::new(), if rp > 0.0 { WIN } else if rp < 0.0 { LOSS } else { TEXT }),
                    ]);
                    // Each match as a mark, oldest first.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for m in list.iter().rev() {
                            let me = &m["player_summary"];
                            let team = (me["team"].as_u64().unwrap_or(0) as usize).min(1);
                            let (r, shown) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            ui.painter().rect_filled(r, Rounding::same(5.0), outcome_colour(me["outcome"].as_str().unwrap_or("")).gamma_multiply(0.9));
                            shown.on_hover_text(format!("{}   {} \u{2013} {}\n{}", tracker::name(config, "maps", m["map"].as_str().unwrap_or("")), tracker::n(&m["scores"][team]), tracker::n(&m["scores"][1 - team]), tracker::ago(m["ended_at"].as_str().unwrap_or(""))));
                        }
                    });
                });
            });
        });

        let w = widths(ui.available_width(), &[1.3, 1.7, 0.8, 1.2, 0.7, 0.9, 1.3, 1.7, 0.25]);
        header(ui, &w, &["Result", "Map", "Score", "K / D / A", "K/D", "Headshots", "Highlights", "Rank points", ""], None);
        ui.add_space(2.0);
        for m in list {
            let Some(match_id) = m["id"].as_str() else { continue };
            let me = &m["player_summary"];
            let team = (me["team"].as_u64().unwrap_or(0) as usize).min(1);
            let outcome = me["outcome"].as_str().unwrap_or("");
            let tint = outcome_colour(outcome);
            let open = self.tracker.open_match.as_deref() == Some(match_id);
            let (k, d, a) = (tracker::n(&me["kills"]), tracker::n(&me["deaths"]), tracker::n(&me["assists"]));
            // Each match wears its result: a wash of its colour, brighter when open.
            let clicked = row(ui, &w, 54.0, Some(lerp_color(PANEL, tint, if open { 0.20 } else { 0.09 })), |r| {
                r.cell(|ui| {
                    pip(ui, tint, 34.0);
                    two_lines(ui, bold(plain(tracker::name(config, "profile_match_outcomes", outcome).to_uppercase())).size(13.5).color(tint), plain(tracker::ago(m["ended_at"].as_str().unwrap_or(""))).size(11.0).color(FAINT));
                });
                r.cell(|ui| {
                    two_lines(ui, bold(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or("")))).size(14.5).color(TEXT), plain(format!("{}   {}", tracker::name(config, "playlists", m["playlist"].as_str().unwrap_or("")), tracker::length(m["started_at"].as_str().unwrap_or(""), m["ended_at"].as_str().unwrap_or("")))).size(11.0).color(MUTED));
                });
                r.cell(|ui| {
                    ui.label(bold(plain(format!("{} \u{2013} {}", tracker::n(&m["scores"][team]), tracker::n(&m["scores"][1 - team])))).size(20.0).color(TEXT));
                });
                r.cell(|ui| {
                    ui.label(bold(plain(format!("{} / {} / {}", num(k), num(d), num(a)))).size(15.0).color(TEXT));
                });
                r.strong(format!("{:.2}", tracker::ratio(k, d)), kd_colour(tracker::ratio(k, d)));
                r.text(format!("{:.0}%", tracker::share(tracker::n(&me["headshots"]), k)), TEXT);
                r.cell(|ui| feats(ui, me));
                r.cell(|ui| {
                    if let Some(s) = ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|key| &m[*key]).find(|s| s.is_object()) {
                        let rp = tracker::n(&s["rank_points_delta"]);
                        rank_badge(ui, config, s["rank"].as_str().unwrap_or(""), 40.0);
                        two_lines(ui, bold(plain(tf!("{} RP", signed(rp)))).size(14.0).color(if rp >= 0.0 { WIN } else { LOSS }), plain(num(tracker::n(&s["rank_points"]))).size(11.0).color(MUTED));
                    }
                });
                r.cell(|ui| {
                    ui.label(plain(if open { "\u{2013}" } else { "+" }).size(16.0).color(MUTED));
                });
            })
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
            if clicked {
                self.tracker.open_match = (!open).then(|| match_id.to_string());
            }
            if open {
                ui.add_space(2.0);
                panel().stroke(Stroke::new(1.0_f32, lerp_color(LINE, tint, 0.5))).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.tracker_match(ui, ctx, config, match_id, id);
                });
            }
            ui.add_space(5.0);
        }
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
        let w = widths(ui.available_width(), &[2.5, 1.6, 1.2, 1.1, 0.5, 0.5, 0.7, 0.9, 1.3, 0.6]);
        for (n, team) in [my_team, 1 - my_team].into_iter().enumerate() {
            let ours = team == my_team;
            let tint = if ours { WIN } else { LOSS };
            if n > 0 {
                ui.add_space(10.0);
            }
            let (banner, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            gradient(ui.painter(), banner, 8.0, |x, _| lerp_color(lerp_color(PANEL, tint, 0.34), lerp_color(PANEL, tint, 0.05), x));
            ui.painter().text(banner.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, ts(if ours { "Your team" } else { "Their team" }), FontId::new(13.5, super::theme::semibold()), tint);
            ui.painter().text(banner.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, format!("{}", tracker::n(&m["scores"][team as usize])), FontId::new(20.0, super::theme::semibold()), tint);
            header(ui, &w, &["Player", "Rank", "Rank points", "Kills", "D", "A", "K/D", "Headshots", "First kills / deaths", "Trades"], None);
            let mut team_players: Vec<&Value> = players.iter().filter(|p| p["team"].as_u64() == Some(team)).collect();
            team_players.sort_by(|a, b| tracker::n(&b["kills"]).total_cmp(&tracker::n(&a["kills"])));
            for (line, p) in team_players.into_iter().enumerate() {
                let pid = p["profile_id"].as_str().unwrap_or("");
                let prof = profiles.iter().find(|q| q["id"].as_str() == Some(pid));
                let name = p["username"].as_str().or_else(|| prof.and_then(|q| q["username"].as_str())).unwrap_or("?");
                let mine = pid == me;
                let session = prof.and_then(|q| ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|k| &q[*k]).find(|s| s.is_object()));
                let (k, d) = (tracker::n(&p["kills"]), tracker::n(&p["deaths"]));
                row(ui, &w, 32.0, if mine { Some(ACCENT.gamma_multiply(0.12)) } else { stripe(line) }, |r| {
                    r.cell(|ui| {
                        let label = ui.add(egui::Label::new(bold(plain(name)).size(13.0).color(if mine { ACCENT } else { TEXT })).truncate().sense(Sense::click()));
                        if !mine {
                            if let Some(platform) = prof.and_then(|q| q["platform"].as_str()) {
                                if label.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Look this player up")).clicked() {
                                    look_up = Some((platform.to_string(), name.to_string()));
                                }
                            }
                        }
                        if let Some(level) = prof.map(|q| tracker::n(&q["level"])).filter(|l| *l > 0.0) {
                            ui.label(plain(num(level)).size(10.5).color(FAINT)).on_hover_text(tx("Level"));
                        }
                        if best == Some(pid) {
                            chip(ui, ts("Most kills"), GOLD);
                        }
                    });
                    r.cell(|ui| rank_cell(ui, config, session.and_then(|s| s["rank"].as_str()).unwrap_or(""), 26.0));
                    r.cell(|ui| {
                        if let Some(s) = session {
                            ui.label(plain(num(tracker::n(&s["rank_points"]))).size(12.5).color(TEXT));
                            if let Some(delta) = gained(s) {
                                ui.label(plain(signed(delta)).size(11.0).color(if delta >= 0.0 { WIN } else { LOSS }));
                            }
                        }
                    });
                    r.cell(|ui| metered(ui, num(k), k / most, tint, TEXT));
                    r.text(num(d), TEXT);
                    r.text(num(tracker::n(&p["assists"])), TEXT);
                    r.strong(format!("{:.2}", tracker::ratio(k, d)), kd_colour(tracker::ratio(k, d)));
                    r.text(format!("{:.0}%", tracker::share(tracker::n(&p["headshots"]), k)), TEXT);
                    r.text(format!("{} / {}", num(tracker::n(&p["opening_kills"])), num(tracker::n(&p["opening_deaths"]))), TEXT);
                    r.text(num(tracker::n(&p["trades"])), TEXT);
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
        egui::Frame::none().fill(RAISED).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(14.0, 10.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            stats(ui, 8, &[
                ("Kills", num(g("kills")), tf!("{} deaths, {} assists", num(g("deaths")), num(g("assists"))), TEXT),
                ("K/D", format!("{:.2}", tracker::ratio(g("kills"), g("deaths"))), String::new(), kd_colour(tracker::ratio(g("kills"), g("deaths")))),
                ("Headshots", format!("{:.0}%", tracker::share(g("headshots"), g("kills"))), String::new(), TEXT),
                ("First kills", num(g("opening_kills")), tf!("first to die in {}", num(g("opening_deaths"))), TEXT),
                ("Rounds survived", format!("{} / {}", num(g("round_survivals")), num(g("rounds"))), String::new(), TEXT),
                ("Rounds won", format!("{} / {}", num(g("round_wins")), num(g("rounds"))), String::new(), TEXT),
                ("Trades", num(g("trades")), String::new(), TEXT),
                ("Clutches won", num(clutches), String::new(), if clutches > 0.0 { GOLD } else { TEXT }),
            ]);
            if !multi.is_empty() {
                ui.label(bold(plain(tf!("Rounds with several kills: {multi}"))).size(12.0).color(GOLD));
            }
        });
        ui.add_space(10.0);
        // Round by round: a chip each, in the round's colour, with who killed whom behind it.
        let who = |id: &str| players.iter().find(|p| p["profile_id"].as_str() == Some(id)).and_then(|p| p["username"].as_str()).or_else(|| profiles.iter().find(|q| q["id"].as_str() == Some(id)).and_then(|q| q["username"].as_str())).unwrap_or("?");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for round in m["rounds"].as_array().unwrap_or(&empty) {
                let Some(r) = round["player_summaries"].as_array().and_then(|l| l.iter().find(|p| p["profile_id"].as_str() == Some(me))) else { continue };
                let outcome = r["outcome"].as_str().unwrap_or("");
                let tint = outcome_colour(outcome);
                let shown = egui::Frame::none().fill(lerp_color(RAISED, tint, 0.16)).stroke(Stroke::new(1.0_f32, tint.gamma_multiply(0.55))).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(9.0, 6.0)).show(ui, |ui| {
                    ui.set_width(84.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| {
                            ui.label(plain(num(tracker::n(&round["index"]) + 1.0)).size(11.0).color(FAINT));
                            ui.label(bold(plain(tracker::name(config, "profile_match_outcomes", outcome))).size(11.5).color(tint));
                        });
                        let operator = r["operator"].as_str();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if let Some(o) = operator {
                                operator_icon(ui, o, 22.0, tracker::colour(config, "operators", o).map_or(MUTED, rgb));
                            }
                            ui.add(egui::Label::new(bold(plain(operator.map_or_else(|| "\u{2013}".to_string(), |o| tracker::name(config, "operators", o)))).size(13.0).color(TEXT)).truncate());
                        });
                        ui.label(plain(format!("{} K   {} D", num(tracker::n(&r["kills"])), num(tracker::n(&r["deaths"])))).size(11.5).color(MUTED));
                    });
                });
                let mut story = tracker::name(config, "round_end_reasons", round["end_reason"].as_str().unwrap_or(""));
                for kill in round["kill_feed"].as_array().into_iter().flatten() {
                    story.push('\n');
                    story.push_str(&tf!("{} killed {}", who(kill["killer_profile_id"].as_str().unwrap_or("")), who(kill["victim_profile_id"].as_str().unwrap_or(""))));
                }
                shown.response.on_hover_text(story);
            }
        });
    }
}

/// The rank points a match gave or took. A player's first ranked match of a season "gives"
/// every point they are placed with, which is not a gain, so it counts as nothing.
fn gained(session: &Value) -> Option<f64> {
    let (delta, points) = (tracker::n(&session["rank_points_delta"]), tracker::n(&session["rank_points"]));
    (delta != points || points == 0.0).then_some(delta)
}

/// How many matches a list of sessions holds.
fn l_len(list: Option<&Vec<Value>>) -> usize {
    list.map_or(0, Vec::len)
}
