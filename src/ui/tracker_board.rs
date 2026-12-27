//! The leaderboard on the Tracker tab: everyone ranked by division, and the best of them by
//! game mode, by what they lead in and by what they play on.

use super::marks;
use super::theme::{figures, ghost_button, pal, primary_button, rt, segmented, ts, tx};
use super::tracker_charts::{skyline, top_text, Crowd};
use super::tracker_filters::season_name;
use super::tracker_look::*;
use super::tracker_match::rank_at;
use super::tracker_nav::Place;
use super::tracker_page::{crowd_path, waiting};
use super::tracker_people::portrait;
use super::App;
use super::veil;
use crate::lang::meant;
use crate::model::Player;
use crate::tracker::{self, n};
use eframe::egui::{self, vec2, Align, Align2, FontId, Key, Layout, Rounding, Sense, Stroke};
use serde_json::Value;

const PER_PAGE: usize = 100;
/// Whose boards there are: how the relay writes them, and their names.
const FAMILIES: [(usize, &str); 3] = [(2, "all"), (0, "pc"), (1, "console")];
/// The fewest matches to ask for on a board by a rate, where one good evening leads otherwise.
const LEAST: [usize; 5] = [0, 10, 25, 50, 100];

/// What a leaderboard can be by, in words.
fn stat_name(stat: &str) -> &'static str {
    match stat {
        "rp" => "Rank points",
        "position" => "Position",
        "wins" => "Wins",
        "losses" => "Losses",
        "abandons" => "Left early",
        "kills" => "Kills",
        "deaths" => "Deaths",
        "wr" => "Win rate",
        "kd" => "K/D",
        "hs" => "Headshots",
        _ => "Figure",
    }
}

fn stat_shown(stat: &str, value: f64) -> String {
    match stat {
        "wr" | "hs" => pct(value),
        "kd" => format!("{value:.2}"),
        _ => num(value),
    }
}

/// One game mode with a leaderboard: its slug, its name, what the board can be by, and
/// whether each region has one of its own.
struct Mode {
    slug: String,
    name: String,
    stats: Vec<String>,
    by_region: bool,
}

/// The game modes with a leaderboard, in the order the game's lists give them.
fn modes(config: Option<&Value>) -> Vec<Mode> {
    let mut found: Vec<(f64, Mode)> = Vec::new();
    for (slug, p) in config.and_then(|c| c["playlists"].as_object()).into_iter().flatten() {
        let own = &p["leaderboard"];
        let stats: Vec<String> = [&own["stats"], &p["leaderboard_stats"]].into_iter().filter_map(Value::as_array).flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
        if stats.is_empty() || p["is_filterable"].as_bool() == Some(false) {
            continue;
        }
        // Since ranked was split in two, its first half goes by a name of its own.
        let name = if slug == "ranked" && config.is_some_and(|c| c["playlists"]["ranked-solo"].is_object()) { crate::ranks::Playlist::RankedFlex.name().to_string() } else { tracker::name(config, "playlists", slug) };
        found.push((tracker::n(&p["priority"]), Mode { slug: slug.clone(), name, stats, by_region: own["by_region"].as_bool() == Some(true) }));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    if found.is_empty() {
        return vec![Mode { slug: "ranked".into(), name: "Ranked".into(), stats: vec!["rp".into()], by_region: false }];
    }
    found.into_iter().map(|f| f.1).collect()
}

/// Where the relay has a page of a leaderboard. No season is the one being played.
fn board_path(mode: &Mode, stat: &str, platform: &str, region: Option<&str>, season: Option<&str>, page: usize) -> String {
    let at = if mode.slug == "ranked" { "ranked".to_string() } else { format!("playlists/{}", mode.slug) };
    let region = region.filter(|_| mode.by_region).map(|r| format!("&region={r}")).unwrap_or_default();
    let season = season.map(|s| format!("&season={s}")).unwrap_or_default();
    format!("/leaderboard/{at}?stat={stat}&platform={platform}{region}{season}&page={page}&per_page={PER_PAGE}")
}

/// How many players a page of a board says there are in all, up to as far as the board goes.
fn listed(board: &Value) -> usize {
    [n(&board["pagination"]["total_items"]), n(&board["max_entries"])].into_iter().filter(|v| *v > 0.0).fold(f64::MAX, f64::min).min(1e6) as usize * usize::from(board["pagination"]["total_items"].is_number() || board["max_entries"].is_number())
}

fn pages_of(players: usize) -> usize {
    players.div_ceil(PER_PAGE).max(1)
}

/// The page meant by what was typed: past the end is the last one. None for what is no number.
fn jump_to(typed: &str, pages: usize) -> Option<usize> {
    typed.trim().parse::<usize>().ok().map(|p| p.clamp(1, pages.max(1)))
}

/// The pages to offer from the one that is open: the first, the last and those near it, with
/// a nought where some are left out.
fn page_list(page: usize, pages: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for n in 1..=pages {
        let near = n == 1 || n == pages || n.abs_diff(page) <= 2 || (page <= 4 && n <= 6) || (page + 3 >= pages && n + 5 >= pages);
        if near {
            out.push(n);
        } else if out.last() != Some(&0) {
            out.push(0);
        }
    }
    out
}

/// A row of page numbers in the middle, with a field to go to any other. Says where to.
fn pager(ui: &mut egui::Ui, page: usize, pages: usize, jump: &mut String) -> Option<usize> {
    const SIDE: f32 = 34.0;
    let list = page_list(page, pages);
    let mut go = None;
    ui.horizontal(|ui| {
        roomy(ui);
        ui.spacing_mut().item_spacing.x = 5.0;
        let wide = (list.len() + 2) as f32 * (SIDE + 5.0) + 190.0;
        ui.add_space(((ui.available_width() - wide) / 2.0).max(0.0));
        let mut key = |ui: &mut egui::Ui, text: &str, says: String, on: bool, to: Option<usize>| {
            let (r, response) = ui.allocate_exact_size(vec2(SIDE, SIDE), if to.is_some() { Sense::click() } else { Sense::hover() });
            let hot = to.is_some() && response.hovered();
            if on || hot {
                ui.painter().rect_filled(r, Rounding::same(8.0), if on { pal().accent_dim } else { pal().card_hi });
            }
            if on {
                ui.painter().rect_stroke(r, Rounding::same(8.0), Stroke::new(1.0_f32, accent()));
            }
            ring_focus(ui, &response, r, 8.0);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, FontId::new(15.0, figures()), if on || hot { ink() } else if to.is_some() { muted() } else { faint() });
            if to.is_some() && response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(says).clicked() {
                go = to;
            }
        };
        key(ui, "\u{2039}", ts("The page before"), false, (page > 1).then(|| page - 1));
        for n in list {
            if n == 0 {
                key(ui, "\u{2026}", String::new(), false, None);
            } else {
                key(ui, &n.to_string(), tf!("Places {} to {}", num(((n - 1) * PER_PAGE + 1) as f64), num((n * PER_PAGE) as f64)), n == page, (n != page).then_some(n));
            }
        }
        key(ui, "\u{203A}", ts("The next page"), false, (page < pages).then(|| page + 1));
        ui.add_space(16.0);
        ui.label(rt("Go to page").size(13.0).color(muted()));
        let field = ui.add(egui::TextEdit::singleline(jump).desired_width(46.0).char_limit(5).margin(egui::Margin::symmetric(8.0, 6.0)).horizontal_align(Align::Center));
        jump.retain(|c| c.is_ascii_digit());
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let to = jump_to(jump, pages);
        let go_there = ui.add_enabled(to.is_some(), ghost_button("Go")).on_disabled_hover_text(tf!("Type a page from 1 to {}", num(pages as f64)));
        if enter || go_there.clicked() {
            go = to.or(go);
            jump.clear();
        }
    });
    go
}

/// One board: everything that says which list of players it is.
#[derive(Clone, PartialEq, Debug)]
struct Which {
    mode: String,
    stat: String,
    family: usize,
    region: Option<String>,
    season: String,
}

/// Looking for a player's place on a board, a page at a time. The board goes from the highest
/// figure down, so each page says whether to look before it or after it.
#[derive(Clone, Debug)]
pub(super) struct Seek {
    on: Which,
    id: String,
    /// The player's own figure.
    value: f64,
    /// The pages it can be on, and the one being looked at.
    lo: usize,
    hi: usize,
    page: usize,
    /// How many pages were looked at.
    asked: usize,
    end: Option<Ended>,
    /// The row is yet to be scrolled to.
    show: bool,
}

/// What became of looking.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ended {
    /// They are at this place.
    At(usize),
    /// They aren't where their figure is, which is about here: many share it, or it has changed
    /// since the board was worked out.
    Near(usize),
    /// Their figure isn't enough for the board.
    Below,
}

/// The most pages one search for a place looks at. Halving 100 pages takes seven.
const TRIES: usize = 8;

impl Seek {
    fn new(on: Which, id: &str, value: f64, lo: usize, hi: usize) -> Seek {
        let (lo, hi) = (lo.max(1), hi.max(lo.max(1)));
        Seek { on, id: id.to_string(), value, lo, hi, page: lo + (hi - lo) / 2, asked: 0, end: None, show: false }
    }

    /// Takes in the page that was looked at, and says what is next: another page or the end.
    fn step(&mut self, entries: &[Value], pages: usize) {
        self.asked += 1;
        let place = |e: &Value| n(&e["position"]).max(1.0) as usize;
        if let Some(e) = entries.iter().find(|e| e["profile"]["id"].as_str() == Some(&self.id)) {
            (self.end, self.show) = (Some(Ended::At(place(e))), true);
            return;
        }
        let near = match (entries.first(), entries.last()) {
            (Some(first), _) if self.value > n(&first["value"]) => {
                self.hi = self.page - 1;
                place(first)
            }
            (_, Some(last)) if self.value < n(&last["value"]) => {
                self.lo = self.page + 1;
                if self.page >= pages {
                    self.end = Some(Ended::Below);
                    return;
                }
                place(last) + 1
            }
            (Some(_), Some(last)) => {
                // Their figure is on this page, and they aren't.
                self.hi = 0;
                entries.iter().find(|e| n(&e["value"]) <= self.value).map_or_else(|| place(last), place)
            }
            _ => {
                self.hi = self.page - 1;
                (self.page - 1) * PER_PAGE
            }
        };
        if self.lo > self.hi || self.asked >= TRIES {
            (self.end, self.show) = (Some(Ended::Near(near.max(1))), true);
        } else {
            self.page = self.lo + (self.hi - self.lo) / 2;
        }
    }
}

/// The pages a rank's players are on, told by how many stand in each. None when they are all
/// past the end of the board.
fn pages_of_rank(crowd: &Crowd, at: usize, pages: usize) -> Option<(usize, usize)> {
    let above: f64 = crowd.ranks[at + 1..].iter().map(|r| r.1).sum();
    let first = above as usize / PER_PAGE + 1;
    // The counts are worked out at another hour than the board, so a page either way is let in.
    let last = (above + crowd.ranks[at].1) as usize / PER_PAGE + 2;
    (first <= pages).then(|| (first.saturating_sub(1).max(1), last.min(pages)))
}

/// A player's own figure on a board, out of their profile.
fn own_figure(config: Option<&Value>, profile: &Value, on: &Which) -> Option<f64> {
    let t = tracker::totals(config, profile, &on.season, Some(&on.mode));
    if on.stat == "rp" {
        return records_of(&on.mode).and_then(|k| profile[k][on.season.as_str()]["rank_points"].as_f64()).filter(|v| *v > 0.0);
    }
    let figure = match on.stat.as_str() {
        "wins" => t.wins,
        "losses" => t.losses,
        "abandons" => t.abandons,
        "kills" => t.kills,
        "deaths" => t.deaths,
        "wr" => t.win_rate(),
        "kd" => t.kd(),
        "hs" if t.aimed > 0.0 => t.headshot_rate(),
        _ => return None,
    };
    (t.matches > 0.0).then_some(figure)
}

/// Where a profile keeps the ranks of a queue.
fn records_of(mode: &str) -> Option<&'static str> {
    match mode {
        "ranked" => Some("ranked_season_records"),
        "ranked-solo" => Some("ranked_solo_season_records"),
        "legend-division" => Some("legend_season_records"),
        _ => None,
    }
}

/// The rank somebody on the board had in the board's own season. What their profile says may be
/// of another season, and is then not theirs here.
fn rank_on<'a>(config: Option<&'a Value>, e: &'a Value, on: &Which) -> &'a str {
    let key = match on.mode.as_str() { "ranked-solo" => "ranked_solo_season_record", "legend-division" => "legend_season_record", _ => "ranked_season_record" };
    let record = &e["profile"][key];
    let theirs = record["rank"].as_str().filter(|_| record["season"].as_str().is_none_or(|s| s == on.season));
    // The board says the rank points itself, and they say the rank.
    let by_points = || (on.stat == "rp" && on.mode != "legend-division").then(|| rank_at(config, &on.season, n(&e["value"]))).flatten();
    theirs.or_else(by_points).unwrap_or("")
}

impl App {
    /// Everyone ranked, division by division, and the best of them.
    pub(super) fn tracker_board(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, me: Option<&Player>) {
        let modes = modes(config);
        let current = tracker::current_season(config).unwrap_or_default();
        let seasons = seasons(config);
        let regions: Vec<String> = config.and_then(|c| c["regions"].as_object()).into_iter().flatten().map(|(slug, _)| slug.clone()).collect();
        let picked = |b: &super::tracker_page::Board| {
            let mode = modes.iter().find(|m| Some(&m.slug) == b.mode.as_ref()).unwrap_or(&modes[0]);
            let stat = b.stat.clone().filter(|s| mode.stats.contains(s)).unwrap_or_else(|| mode.stats[0].clone());
            let region = b.region.clone().filter(|r| regions.contains(r)).or_else(|| regions.first().cloned()).filter(|_| mode.by_region);
            Which { mode: mode.slug.clone(), stat, family: b.platform, region, season: b.season.clone().filter(|s| seasons.contains(s)).unwrap_or_else(|| current.clone()) }
        };
        let app = &crate::siege::now().app;
        self.tracker.board.settle(app.boards, app.boards_platform);
        let on = picked(&self.tracker.board);
        self.board_choices(ui, config, &modes, &regions, &seasons, &on);
        let next = picked(&self.tracker.board);
        if next != on {
            // Another board starts from its first page.
            (self.tracker.board.page, self.tracker.board.found, self.tracker.seek) = (1, None, None);
            ctx.request_repaint();
        }
        let mode = modes.iter().find(|m| m.slug == on.mode).unwrap_or(&modes[0]);
        let family = FAMILIES.iter().find(|f| f.0 == on.family).map_or("pc", |f| f.1);
        let past = Some(on.season.as_str()).filter(|s| *s != current);
        let path = |page: usize| board_path(mode, &on.stat, family, on.region.as_deref(), past, page);
        let own = me.map(|p| tracker::get(ctx, &tracker::path_of(p)));
        let profile = own.as_ref().and_then(|a| a.ready());

        // Everyone ranked, with your own division lit.
        let crowd = matches!(on.mode.as_str(), "ranked" | "ranked-solo").then(|| tracker::get(ctx, &format!("{}{}", crowd_path(family, &on.mode), past.map(|s| format!("&season={s}")).unwrap_or_default())));
        let on_it = profile.filter(|p| family == "all" || (p["platform"].as_str() == Some("pc")) == (family == "pc"));
        let mine = on_it.zip(records_of(&on.mode)).and_then(|(p, k)| p[k][on.season.as_str()]["rank"].as_str());
        if let Some(crowd) = &crowd {
            self.board_crowd(ui, config, crowd, mine);
        }

        let board = tracker::get(ctx, &path(self.tracker.board.page.max(1)));
        let pages = board.ready().map_or(1, |b| pages_of(listed(b)));
        self.seek_on(ctx, &on, pages, &path);
        if let Some(b) = board.ready() {
            self.board_foot(ui, b, &on, mode, OnBoard { config, me, profile, on_it: on_it.is_some(), crowd: crowd.as_ref().and_then(|c| c.ready()).and_then(Crowd::of), mine, pages });
        }
        if !waiting(ui, &board) {
            return ui.add_space(GAP);
        }
        let Some(b) = board.ready() else { return };
        let entries = b["entries"].as_array().map_or(&[] as &[Value], Vec::as_slice);
        if entries.is_empty() {
            note(ui, "stats.cc has nobody on this leaderboard.", muted());
            return ui.add_space(GAP);
        }
        self.board_table(ui, config, entries, &on, me);
        if pages > 1 {
            ui.add_space(12.0);
            let board = &mut self.tracker.board;
            if let Some(to) = pager(ui, board.page.max(1), pages, &mut board.jump) {
                (board.page, board.found) = (to, None);
            }
        }
        ui.add_space(GAP);
    }

    /// The choices, each under what it is.
    fn board_choices(&mut self, ui: &mut egui::Ui, config: Option<&Value>, modes: &[Mode], regions: &[String], seasons: &[String], on: &Which) {
        let b = &mut self.tracker.board;
        let mode = modes.iter().find(|m| m.slug == on.mode).unwrap_or(&modes[0]);
        let current = tracker::current_season(config);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
            labelled(ui, "Game mode", |ui| {
                egui::ComboBox::from_id_salt("board-mode").width(160.0).selected_text(plain(mode.name.as_str())).show_ui(ui, |ui| {
                    for m in modes {
                        if ui.selectable_label(m.slug == on.mode, plain(m.name.as_str())).clicked() {
                            b.mode = Some(m.slug.clone());
                        }
                    }
                });
            });
            labelled(ui, "Leaderboard by", |ui| {
                egui::ComboBox::from_id_salt("board-stat").width(136.0).selected_text(rt(stat_name(&on.stat))).show_ui(ui, |ui| {
                    for s in &mode.stats {
                        if ui.selectable_label(*s == on.stat, rt(stat_name(s))).clicked() {
                            b.stat = Some(s.clone());
                        }
                    }
                });
            });
            labelled(ui, "Season", |ui| {
                egui::ComboBox::from_id_salt("board-season").width(176.0).selected_text(plain(season_name(config, &on.season))).show_ui(ui, |ui| {
                    for s in seasons {
                        if ui.selectable_label(*s == on.season, plain(season_name(config, s))).clicked() {
                            b.season = Some(s.clone()).filter(|s| Some(s) != current.as_ref());
                        }
                    }
                });
            });
            if mode.by_region {
                labelled(ui, "Region", |ui| {
                    egui::ComboBox::from_id_salt("board-region").width(180.0).selected_text(plain(on.region.as_deref().map(|r| tracker::name(config, "regions", r)).unwrap_or_default())).show_ui(ui, |ui| {
                        for r in regions {
                            if ui.selectable_label(Some(r) == on.region.as_ref(), plain(tracker::name(config, "regions", r))).clicked() {
                                b.region = Some(r.clone());
                            }
                        }
                    });
                });
            }
            if matches!(on.stat.as_str(), "wr" | "kd" | "hs") {
                labelled(ui, "Fewest matches", |ui| {
                    let said = |least: usize| if least == 0 { ts("Any") } else { tf!("{} or more", least) };
                    egui::ComboBox::from_id_salt("board-least").width(116.0).selected_text(plain(said(b.least))).show_ui(ui, |ui| {
                        for least in LEAST {
                            ui.selectable_value(&mut b.least, least, plain(said(least)));
                        }
                    });
                });
            }
            labelled(ui, "Platform", |ui| {
                segmented(ui, &mut b.platform, &FAMILIES.map(|(n, slug)| (n, match slug { "all" => "Global", "pc" => "PC", _ => meant("Console", "Game consoles") })));
            });
        });
        ui.add_space(GAP);
    }

    /// Everyone ranked as one picture: how many stand in each division, and where you do.
    fn board_crowd(&mut self, ui: &mut egui::Ui, config: Option<&Value>, answer: &tracker::Answer, mine: Option<&str>) {
        let Some(crowd) = answer.ready().and_then(Crowd::of) else {
            if answer.ready().is_none() {
                waiting(ui, answer);
                ui.add_space(GAP);
            }
            return;
        };
        let mine = mine.filter(|r| !no_ranks() && crowd.place(r).is_some());
        let still = self.snapshot.is_some();
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(din(plain(num(crowd.total))).size(27.0).color(ink()));
                ui.label(rt("ranked players in stats.cc's count of the season").size(13.0).color(muted()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(at) = mine.and_then(|r| crowd.place(r)) {
                        ui.label(din(plain(top_text(crowd.top(at)))).size(20.0).color(ink()));
                        ui.label(rt("Your place").size(13.0).color(muted()));
                    } else if let Some(at) = answer.ready().and_then(|a| a["last_updated"].as_str()) {
                        ui.label(plain(tf!("updated {}", tracker::ago(at))).size(12.5).color(faint()));
                    }
                });
            });
            let you = ts("You're here");
            skyline(ui, config, &crowd, mine.map(|r| (r, you.as_str())), vec2(ui.available_width(), 220.0), true, still);
        });
        ui.add_space(GAP);
    }

    /// Goes on looking for a place, once the page being looked at is in.
    fn seek_on(&mut self, ctx: &egui::Context, on: &Which, pages: usize, path: &dyn Fn(usize) -> String) {
        let Some(seek) = self.tracker.seek.as_mut().filter(|s| s.on == *on && s.end.is_none()) else { return };
        let answer = tracker::get(ctx, &path(seek.page));
        let Some(entries) = answer.ready().map(|b| b["entries"].as_array().cloned().unwrap_or_default()) else {
            if matches!(answer, tracker::Answer::Problem(_)) {
                // What went wrong is said over the page of the board itself.
                (self.tracker.board.page, self.tracker.seek) = (seek.page, None);
            }
            return;
        };
        seek.step(&entries, pages);
        let (Some(Ended::At(place)) | Some(Ended::Near(place))) = seek.end else { return ctx.request_repaint() };
        let found = matches!(seek.end, Some(Ended::At(_))).then_some(place);
        (self.tracker.board.page, self.tracker.board.found) = ((place - 1) / PER_PAGE + 1, found);
    }

    /// What the table is of, how far it goes, and the way to your own place on it.
    fn board_foot(&mut self, ui: &mut egui::Ui, b: &Value, on: &Which, mode: &Mode, of: OnBoard) {
        let players = listed(b);
        ui.horizontal(|ui| {
            roomy(ui);
            ui.label(din(plain(tf!("{} by {}", mode.name, ts(stat_name(&on.stat)).to_lowercase()))).size(super::theme::SECTION).color(ink()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.find_me(ui, on, &of, players);
                if let Some(at) = b["last_updated"].as_str() {
                    ui.add_space(6.0);
                    ui.label(plain(tf!("updated {}", tracker::ago(at))).size(12.5).color(faint()));
                }
            });
        });
        let console = if on.family == 1 { ts(" PlayStation and Xbox are one list.") } else { String::new() };
        note(ui, format!("{}{console}", tf!("The best {} of the players stats.cc has seen, which isn't everyone who plays Siege.", num(players as f64))), faint());
        ui.add_space(8.0);
    }

    /// The button that looks for your own place, or why it can't, and what it found.
    fn find_me(&mut self, ui: &mut egui::Ui, on: &Which, of: &OnBoard, players: usize) {
        let figure = of.profile.filter(|_| of.on_it).and_then(|p| own_figure(of.config, p, on));
        let why = match (of.me, of.profile) {
            _ if on.stat == "position" => Some("This board is by place, which stats.cc doesn't say on a profile"),
            (None, _) => Some("Say which player you are first, on the home"),
            (_, None) => Some("Your profile isn't in yet"),
            _ if !of.on_it => Some("Your account isn't on this platform"),
            _ if figure.is_none() => Some("You have nothing on this board for that season"),
            _ => None,
        };
        let (Some(value), Some(me), None) = (figure, of.me, why) else {
            return shut(ui, why.unwrap_or_default(), |ui| {
                ui.add(primary_button("Find my position"));
            });
        };
        let seek = self.tracker.seek.as_ref().filter(|s| s.on == *on);
        let looking = seek.is_some_and(|s| s.end.is_none());
        let pressed = ui.add_enabled(!looking, primary_button("Find my position")).on_hover_text(tx("Looks through the board for you, a few pages at the most")).clicked();
        let said = match seek.map(|s| s.end) {
            Some(None) => {
                ui.spinner();
                Some(ts("Looking for you"))
            }
            Some(Some(Ended::At(place))) => Some(tf!("You are number {}", num(place as f64))),
            Some(Some(Ended::Near(place))) => Some(tf!("Around place {}: your figure is there, your name isn't yet", num(place as f64))),
            Some(Some(Ended::Below)) => Some(tf!("Not among the best {}", num(players as f64))),
            None => None,
        };
        if let Some(said) = said {
            ui.add(egui::Label::new(plain(said).size(13.0).color(ink())).truncate());
        }
        if pressed {
            // How many stand in each division says which pages your own is on.
            let by_rank = of.crowd.as_ref().filter(|_| on.stat == "rp").zip(of.mine).and_then(|(c, r)| c.place(r).map(|at| pages_of_rank(c, at, of.pages)));
            let (lo, hi) = by_rank.flatten().unwrap_or((1, of.pages));
            let mut seek = Seek::new(on.clone(), &me.id, value, lo, hi);
            if by_rank == Some(None) {
                seek.end = Some(Ended::Below);
            }
            self.tracker.seek = Some(seek);
        }
    }

    /// The players of one page of a board.
    fn board_table(&mut self, ui: &mut egui::Ui, config: Option<&Value>, entries: &[Value], on: &Which, me: Option<&Player>) {
        let by_rate = matches!(on.stat.as_str(), "wr" | "kd" | "hs");
        let least = if by_rate { self.tracker.board.least } else { 0 };
        let shown: Vec<&Value> = entries.iter().filter(|e| n(&e["record"]["matches"]) >= least as f64).collect();
        if shown.len() < entries.len() {
            note(ui, tf!("{} players on this page have played fewer matches and are left out.", entries.len() - shown.len()), muted());
            ui.add_space(8.0);
        }
        if shown.is_empty() {
            return;
        }
        let found = self.tracker.board.found;
        let show = self.tracker.seek.as_mut().filter(|s| s.on == *on).is_some_and(|s| std::mem::take(&mut s.show));
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            use Side::{Left, Right};
            // What the board is by has a lit column of its own, so it isn't among the others too.
            let more = if ui.available_width() >= 860.0 { 1.0 } else { 0.0 };
            let others: Vec<(&'static str, f32, &str)> = [("Matches", 0.9 * more, "matches"), ("Win rate", 1.5, "wr"), ("K/D", 0.7, "kd"), ("Headshots", 1.0 * more, "hs")].into_iter().filter(|o| o.2 != on.stat).collect();
            let mut of = vec![("", 0.55, Left), ("#", 0.6, Right), (meant("Player", "Player name"), 2.5, Left), (meant("Level", "Player level"), 0.75, Right)];
            of.extend(others.iter().map(|o| (o.0, o.1, if o.2 == "wr" { Left } else { Right })));
            let lit = of.len();
            of.extend([(stat_name(&on.stat), 1.2, Right), ("Rank", if more > 0.0 { 1.8 } else { 2.1 }, Left)]);
            let w = cols(ui.available_width(), &of);
            header(ui, &w, Some((lit, false)), |_| false);
            for e in shown {
                let Some(who) = tracker::player_of(&e["profile"]) else { continue };
                let place = n(&e["position"]);
                // The first three stand taller than the rest.
                let first = place <= 3.0;
                let own = me.is_some_and(|m| m.is(&who)) || found == Some(place as usize);
                let response = row(ui, &w, if first { 60.0 } else { 40.0 }, own.then(|| accent().gamma_multiply(0.14)), |r| board_row(r, config, e, &who, on, &others, first));
                if show && found == Some(place as usize) {
                    response.scroll_to_me(Some(Align::Center));
                }
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tracker.next = Some(Place::page_of(who));
                }
            }
        });
    }
}

/// What finding your own place goes by.
struct OnBoard<'a> {
    config: Option<&'a Value>,
    me: Option<&'a Player>,
    profile: Option<&'a Value>,
    /// Whether you play on what the board is of.
    on_it: bool,
    crowd: Option<Crowd>,
    mine: Option<&'a str>,
    pages: usize,
}

/// The seasons a board can be of, newest first.
fn seasons(config: Option<&Value>) -> Vec<String> {
    let started = |s: &Value| s["started_at"].as_str().unwrap_or("").to_string();
    let now = crate::health::today();
    let mut of: Vec<(String, String)> = config.and_then(|c| c["seasons"].as_object()).into_iter().flatten().filter(|(_, s)| s["is_filterable"].as_bool() == Some(true) && !started(s).is_empty() && started(s).as_str() <= now.as_str()).map(|(slug, s)| (started(s), slug.clone())).collect();
    of.sort_by(|a, b| b.cmp(a));
    of.into_iter().map(|s| s.1).collect()
}

/// One player of a board.
fn board_row(r: &mut Row, config: Option<&Value>, e: &Value, who: &Player, on: &Which, others: &[(&'static str, f32, &str)], first: bool) {
    let (p, record) = (&e["profile"], &e["record"]);
    // The board's own record leaves some figures out, which the player's for that queue has.
    let queue = &p[if on.mode == "ranked-solo" { "ranked_solo_season_mode_record" } else { "ranked_season_mode_record" }];
    let of_season = queue["season"].as_str().is_none_or(|s| s == on.season);
    let g = |k: &str| [&record[k], &queue[k]].into_iter().take(if of_season { 2 } else { 1 }).find(|v| v.is_number()).map(n);
    let rank = rank_on(config, e, on);
    let moved = n(&e["position_delta"]);
    r.cell(|ui| {
        if moved != 0.0 {
            let (a, shown) = ui.allocate_exact_size(vec2(30.0, 18.0), Sense::hover());
            arrow(ui.painter(), a.left_center() + vec2(5.0, 0.0), moved > 0.0, if moved > 0.0 { win() } else { loss() });
            ui.painter().text(a.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, num(moved.abs()), FontId::new(14.0, figures()), muted());
            shown.on_hover_text(tx("Places moved since the board was last worked out"));
        }
    });
    r.cell(|ui| {
        ui.label(din(plain(num(n(&e["position"])))).size(if first { 24.0 } else { 15.5 }).color(if first { ink() } else { muted() }));
    });
    r.cell(|ui| {
        let side = if first { 40.0 } else { 26.0 };
        let (picture, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
        // The level has a column of its own here.
        portrait(ui, picture, &Player { level: 0, ..who.clone() }, first.then(|| rank_tint(config, rank)));
        let (mark, shown) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
        marks::platform(ui.painter(), mark, faint(), &who.platform);
        shown.on_hover_text(tracker::name(config, "platforms", &who.platform));
        ui.add(egui::Label::new(bold(plain(veil::called(who))).size(if first { 16.0 } else { 14.0 }).color(ink())).truncate());
    });
    r.text(if veil::hides(|h| h.stats) { "\u{2013}".into() } else { num(n(&p["level"])) }, muted());
    for (_, _, key) in others {
        match (*key, g(key)) {
            (_, None) => r.text("\u{2013}", faint()),
            // The best win far past the end of a scale around half, so here it runs from nought.
            ("wr", Some(v)) => r.cell(|ui| metered(ui, format!("{v:.0}%"), v / 100.0, win())),
            ("kd", Some(v)) => r.strong(format!("{v:.2}"), kd_colour(v)),
            ("hs", Some(v)) => r.text(format!("{v:.0}%"), ink()),
            (_, Some(v)) => r.text(num(v), ink()),
        }
    }
    r.lit(stat_shown(&on.stat, n(&e["value"])), if first { 20.0 } else { 16.0 });
    r.cell(|ui| rank_cell(ui, config, rank, if first { 42.0 } else { 30.0 }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_pages_near_the_open_one_are_offered() {
        assert_eq!(page_list(1, 100), [1, 2, 3, 4, 5, 6, 0, 100]);
        assert_eq!(page_list(50, 100), [1, 0, 48, 49, 50, 51, 52, 0, 100]);
        assert_eq!(page_list(100, 100), [1, 0, 95, 96, 97, 98, 99, 100]);
        assert_eq!(page_list(2, 3), [1, 2, 3]);
    }

    #[test]
    fn it_opens_on_the_board_of_the_settings() {
        use super::super::tracker_page::Board;
        use crate::siege::cfg::{BoardKind, BoardOf};
        let mut b = Board::default();
        b.settle(BoardKind::Solo, BoardOf::Console);
        assert_eq!((b.mode.as_deref(), b.platform), (Some("ranked-solo"), 1));
        // What is chosen on the page stays until the settings change.
        (b.mode, b.platform, b.page) = (Some("ranked".into()), 0, 4);
        b.settle(BoardKind::Solo, BoardOf::Console);
        assert_eq!((b.mode.as_deref(), b.platform, b.page), (Some("ranked"), 0, 4));
        b.settle(BoardKind::Legend, BoardOf::All);
        assert_eq!((b.mode.as_deref(), b.platform, b.page), (Some("legend-division"), 2, Board::default().page));
    }

    #[test]
    fn the_modes_with_a_board_come_from_the_games_lists() {
        let config = serde_json::json!({ "playlists": {
            "unranked": { "display": "Unranked", "priority": 5, "is_filterable": true, "leaderboard_stats": ["wr", "kd"] },
            "ranked": { "display": "Ranked", "priority": 1, "is_filterable": true, "leaderboard": { "stats": ["rp", "wins"], "by_region": false }, "leaderboard_stats": [] },
            "legend-division": { "display": "Legend Division", "priority": 3, "is_filterable": true, "leaderboard": { "stats": ["position", "rp"], "by_region": true } },
            "custom": { "display": "Custom", "priority": 9, "is_filterable": true },
        } });
        let found = modes(Some(&config));
        assert_eq!(found.iter().map(|m| m.slug.as_str()).collect::<Vec<_>>(), ["ranked", "legend-division", "unranked"]);
        assert_eq!(board_path(&found[0], "rp", "pc", Some("na"), None, 1), "/leaderboard/ranked?stat=rp&platform=pc&page=1&per_page=100");
        assert_eq!(board_path(&found[1], "rp", "all", Some("na"), Some("split-fire"), 2), "/leaderboard/playlists/legend-division?stat=rp&platform=all&region=na&season=split-fire&page=2&per_page=100");
        // Before the lists are in, the ranked board is still there.
        assert_eq!(modes(None).len(), 1);
    }

    #[test]
    fn a_page_typed_stays_within_the_board() {
        assert_eq!((jump_to("7", 100), jump_to(" 100 ", 100), jump_to("4000", 100), jump_to("0", 100)), (Some(7), Some(100), Some(100), Some(1)));
        assert_eq!((jump_to("", 100), jump_to("two", 100), jump_to("99999999999999999999999", 100)), (None, None, None));
        // As many pages as there are players for, and one at least.
        assert_eq!((pages_of(9999), pages_of(100), pages_of(101), pages_of(0)), (100, 1, 2, 1));
        assert_eq!(listed(&json!({ "max_entries": 9999, "pagination": { "total_items": 1_030_795 } })), 9999);
        assert_eq!((listed(&json!({ "pagination": { "total_items": 40 } })), listed(&json!({}))), (40, 0));
    }

    fn which() -> Which {
        Which { mode: "ranked".into(), stat: "rp".into(), family: 0, region: None, season: "now".into() }
    }

    /// A board of so many players, one point apart, the first with the most.
    fn page_of(players: usize, page: usize) -> Vec<Value> {
        ((page - 1) * PER_PAGE..(page * PER_PAGE).min(players)).map(|i| json!({ "position": i + 1, "value": 20_000 - i, "profile": { "id": format!("p{}", i + 1) } })).collect()
    }

    fn look(mut seek: Seek, players: usize) -> (Option<Ended>, usize) {
        while seek.end.is_none() {
            let entries = page_of(players, seek.page);
            seek.step(&entries, pages_of(players));
        }
        (seek.end, seek.asked)
    }

    #[test]
    fn a_place_is_found_in_a_few_pages() {
        for place in [1, 100, 101, 4321, 9998, 9999] {
            let (end, asked) = look(Seek::new(which(), &format!("p{place}"), 20_001.0 - place as f64, 1, 100), 9999);
            assert_eq!(end, Some(Ended::At(place)));
            assert!(asked <= TRIES, "{place} took {asked}");
        }
        // Someone whose figure is there but who isn't, someone above everyone, and someone below.
        assert_eq!(look(Seek::new(which(), "rowan", 15_000.0, 1, 100), 9999).0, Some(Ended::Near(5001)));
        assert_eq!(look(Seek::new(which(), "rowan", 30_000.0, 1, 100), 9999).0, Some(Ended::Near(1)));
        assert_eq!(look(Seek::new(which(), "rowan", 12.0, 1, 100), 9999).0, Some(Ended::Below));
        // A board that is empty says nothing, and is not looked at for ever.
        assert!(look(Seek::new(which(), "rowan", 12.0, 1, 100), 0).1 <= TRIES);
    }

    #[test]
    fn how_many_stand_in_each_rank_says_where_to_look() {
        let crowd = Crowd { ranks: vec![("gold".into(), 50_000.0), ("diamond".into(), 6_000.0), ("champion".into(), 950.0)], total: 56_950.0 };
        assert_eq!(pages_of_rank(&crowd, 2, 100), Some((1, 11)));
        assert_eq!(pages_of_rank(&crowd, 1, 100), Some((9, 71)));
        assert_eq!(pages_of_rank(&crowd, 0, 100), Some((69, 100)));
        // With more than the board holds above them, there is nothing to look through.
        assert_eq!(pages_of_rank(&crowd, 0, 60), None);
    }

    #[test]
    fn a_rank_on_a_board_is_of_its_own_season() {
        let config = json!({ "seasons": { "now": { "ranks": ["v7-gold-ii"] }, "then": { "ranks": ["gold-ii"] } }, "ranks": { "gold-ii": { "min_points": 2800, "max_points": 2899 }, "v7-gold-ii": { "min_points": 2800, "max_points": 2899 } } });
        let e = json!({ "value": 2850, "profile": { "ranked_season_record": { "season": "now", "rank": "v7-gold-ii" } } });
        assert_eq!(rank_on(Some(&config), &e, &which()), "v7-gold-ii");
        // Their rank of today isn't what they had then: the points of then say it.
        assert_eq!(rank_on(Some(&config), &e, &Which { season: "then".into(), ..which() }), "gold-ii");
        assert_eq!(rank_on(Some(&config), &e, &Which { season: "then".into(), stat: "wins".into(), ..which() }), "");
    }
}
