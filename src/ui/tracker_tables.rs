//! The Tracker tab's tables: operators, maps, the leaderboard and the search.

use super::theme::{figures, lerp_color, pal, rt, segmented, ts, tx};
use super::tracker_charts::{operator_chart, skyline, top_text, Crowd, Dot};
use super::tracker_look::*;
use super::tracker_page::{crowd_path, hours, part_path, waiting};
use super::tracker_people::portrait;
use super::App;
use crate::lang::meant;
use crate::model::{Config, Player};
use crate::tracker;
use eframe::egui::{self, vec2, Align, Align2, FontId, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

/// A player's clutches in a row of figures: won, and how many there were.
fn clutches(v: &Value) -> (f64, f64) {
    let sum = |end: &str| ["1v1", "1v2", "1v3", "1v4", "1v5", "1vx"].iter().map(|k| tracker::n(&v[format!("clutch_{k}_{end}")])).sum::<f64>();
    (sum("wins"), sum("wins") + sum("losses"))
}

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

/// Where the relay has a page of a leaderboard.
fn board_path(mode: &Mode, stat: &str, platform: &str, region: Option<&str>, page: usize) -> String {
    let at = if mode.slug == "ranked" { "ranked".to_string() } else { format!("playlists/{}", mode.slug) };
    let region = region.filter(|_| mode.by_region).map(|r| format!("&region={r}")).unwrap_or_default();
    format!("/leaderboard/{at}?stat={stat}&platform={platform}{region}&page={page}&per_page={PER_PAGE}")
}

const PER_PAGE: usize = 100;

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

/// A row of page numbers, in the middle. Says which one was clicked.
fn pager(ui: &mut egui::Ui, page: usize, pages: usize) -> Option<usize> {
    const SIDE: f32 = 34.0;
    let list = page_list(page, pages);
    let mut go = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let wide = (list.len() + 2) as f32 * (SIDE + 5.0) - 5.0;
        ui.add_space(((ui.available_width() - wide) / 2.0).max(0.0));
        let mut key = |ui: &mut egui::Ui, text: &str, on: bool, to: Option<usize>| {
            let (r, response) = ui.allocate_exact_size(vec2(SIDE, SIDE), if to.is_some() { Sense::click() } else { Sense::hover() });
            let hot = to.is_some() && response.hovered();
            if on || hot {
                ui.painter().rect_filled(r, Rounding::same(8.0), if on { pal().accent_dim } else { pal().card_hi });
            }
            if on {
                ui.painter().rect_stroke(r, Rounding::same(8.0), Stroke::new(1.0_f32, accent()));
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, FontId::new(15.0, figures()), if on || hot { ink() } else if to.is_some() { muted() } else { faint() });
            if to.is_some() && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                go = to;
            }
        };
        key(ui, "\u{2039}", false, (page > 1).then(|| page - 1));
        for n in list {
            if n == 0 {
                key(ui, "\u{2026}", false, None);
            } else {
                key(ui, &n.to_string(), n == page, (n != page).then_some(n));
            }
        }
        key(ui, "\u{203A}", false, (page < pages).then(|| page + 1));
    });
    go
}

impl App {
    /// The choices over the operators and the maps: which season, and which playlist of it.
    /// Gives back the season the relay is asked for; none is every season together.
    fn table_choices(&mut self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value) -> Option<String> {
        let played = tracker::seasons_of(config, profile);
        let current = tracker::current_season(config).filter(|s| played.contains(s)).or_else(|| played.first().cloned());
        let season = match &self.tracker.here.table_season {
            Some(s) if s.is_empty() => None,
            Some(s) if played.contains(s) => Some(s.clone()),
            _ => current.clone(),
        };
        let of = |s: &str| format!("{} {}", season_code(config, s), tracker::name(config, "seasons", s));
        labelled(ui, "Season", |ui| {
            egui::ComboBox::from_id_salt("table-season").width(186.0).selected_text(season.as_deref().map_or_else(|| rt("Every season"), |s| plain(of(s)))).show_ui(ui, |ui| {
                if ui.selectable_label(season.is_none(), rt("Every season")).clicked() {
                    self.tracker.here.table_season = Some(String::new());
                }
                for s in &played {
                    if ui.selectable_label(season.as_ref() == Some(s), plain(of(s))).clicked() {
                        self.tracker.here.table_season = Some(s.clone());
                    }
                }
            });
        });
        labelled(ui, "Playlist", |ui| {
            Self::playlist_list(ui, "table-playlist", 150.0, config, profile, &mut self.tracker.here.table_playlist);
        });
        season
    }

    pub(super) fn tracker_operators(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, id: &str) {
        let mut season = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            season = self.table_choices(ui, config, profile);
            labelled(ui, "Map", |ui| {
                let mut maps: Vec<(String, String)> = config.and_then(|c| c["maps"].as_object()).into_iter().flatten().filter(|(_, m)| m["is_filterable"].as_bool() == Some(true)).map(|(slug, _)| (tracker::name(config, "maps", slug), slug.clone())).collect();
                maps.sort();
                let chosen = &mut self.tracker.here.table_map;
                egui::ComboBox::from_id_salt("table-map").width(140.0).selected_text(chosen.as_deref().map_or_else(|| rt("Every map"), |m| plain(tracker::name(config, "maps", m)))).show_ui(ui, |ui| {
                    if ui.selectable_label(chosen.is_none(), rt("Every map")).clicked() {
                        *chosen = None;
                    }
                    for (name, slug) in maps {
                        if ui.selectable_label(chosen.as_ref() == Some(&slug), plain(name)).clicked() {
                            *chosen = Some(slug);
                        }
                    }
                });
            });
            labelled(ui, "Side", |ui| {
                segmented(ui, &mut self.tracker.operator_side, &[(0, "Both"), (1, "Attackers"), (2, "Defenders")]);
            });
        });
        ui.add_space(GAP);
        let here = &self.tracker.here;
        let answer = tracker::get(ctx, &part_path(id, "operators", season.as_deref(), here.table_playlist.as_deref(), here.table_map.as_deref()));
        if !waiting(ui, &answer) {
            return;
        }
        let Some(list) = answer.ready().and_then(Value::as_array) else { return };
        let slug = |o: &Value| o["operator"].as_str().unwrap_or("").to_string();
        let side_of = |o: &Value| config.and_then(|c| c["operators"][slug(o).as_str()]["side"].as_str()).unwrap_or("").to_string();
        let wanted = self.tracker.operator_side;
        let played: Vec<&Value> = list.iter().filter(|o| tracker::n(&o["rounds_played"]) > 0.0).collect();
        if played.is_empty() {
            note(ui, "No rounds that fit these choices.", muted());
            ui.add_space(GAP);
            return;
        }
        let rounds = |o: &Value| tracker::n(&o["rounds_played"]);
        let won = |o: &Value| tracker::share(tracker::n(&o["wins"]), tracker::n(&o["wins"]) + tracker::n(&o["losses"]));
        let kd = |o: &Value| tracker::ratio(tracker::n(&o["kills"]), tracker::n(&o["deaths"]));
        let hs = |o: &Value| tracker::share(tracker::n(&o["headshots"]), tracker::n(&o["kills"]));
        let tint = |o: &Value| tracker::colour(config, "operators", &slug(o)).map_or_else(accent, rgb);
        let total = |of: &[&Value], k: &str| of.iter().map(|o| tracker::n(&o[k])).sum::<f64>();

        // All of them at a glance, one side at a time: both together would hide one another.
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut side = if wanted == 0 { self.tracker.chart_side } else { wanted - 1 };
            let of: Vec<&Value> = played.iter().copied().filter(|o| side_of(o) == ["attacker", "defender"][side]).collect();
            // A round or two says nothing about an operator; those wait in the table.
            let most = of.iter().map(|o| rounds(o)).fold(0.0, f64::max);
            let least = if most >= 12.0 { (most * 0.04).ceil().max(3.0) } else { 1.0 };
            let dots: Vec<Dot> = of.iter().filter(|o| rounds(o) >= least).map(|o| Dot { slug: o["operator"].as_str().unwrap_or(""), name: tracker::name(config, "operators", &slug(o)), tint: tint(o), kd: kd(o), won: won(o), rounds: rounds(o) }).collect();
            ui.horizontal(|ui| {
                if wanted == 0 && segmented(ui, &mut side, &[(0, "Attackers"), (1, "Defenders")]) {
                    self.tracker.chart_side = side;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(rt("Your average").size(12.5).color(muted()));
                    let (r, _) = ui.allocate_exact_size(vec2(22.0, 12.0), Sense::hover());
                    ui.painter().extend(egui::Shape::dashed_line(&[r.left_center(), r.right_center()], Stroke::new(1.0_f32, accent()), 4.0, 4.0));
                    if least > 1.0 {
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(plain(tf!("Played {} rounds or more", num(least))).size(12.5).color(faint())).truncate());
                    }
                });
            });
            ui.add_space(8.0);
            if dots.is_empty() {
                note(ui, "No rounds on this side.", muted());
            } else {
                operator_chart(ui, &dots, (tracker::ratio(total(&of, "kills"), total(&of, "deaths")), tracker::share(total(&of, "wins"), total(&of, "wins") + total(&of, "losses"))));
            }
        });
        ui.add_space(GAP);

        // Attack and defence, side by side.
        columns(ui, &[1.0, 1.0], 620.0, |ui, n| {
            let (side, title) = [("attacker", "Attack"), ("defender", "Defence")][n];
            let of: Vec<&Value> = played.iter().copied().filter(|o| side_of(o) == side).collect();
            let sum = |k: &str| total(&of, k);
            let (share, kd) = (tracker::share(sum("wins"), sum("wins") + sum("losses")), tracker::ratio(sum("kills"), sum("deaths")));
            boxed(ui, title, Some(tf!("{} rounds", num(sum("rounds_played")))), |ui| {
                stats(ui, 4, &[
                    ("Rounds won", format!("{share:.0}%"), String::new(), rate_colour(share)),
                    ("K/D", format!("{kd:.2}"), String::new(), kd_colour(kd)),
                    ("Headshots", format!("{:.0}%", tracker::share(sum("headshots"), sum("kills"))), String::new(), ink()),
                    ("First kills", num(sum("opening_kills")), String::new(), ink()),
                ]);
                ui.add_space(8.0);
                split_bar(ui, ui.available_width(), 6.0, &[(sum("wins"), win()), (sum("losses"), loss())]);
            });
        });

        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut rows: Vec<&Value> = played.iter().copied().filter(|o| match wanted { 1 => side_of(o) == "attacker", 2 => side_of(o) == "defender", _ => true }).collect();
            let by: &dyn Fn(&Value) -> f64 = match self.tracker.operator_sort {
                1 => &won,
                2 => &kd,
                3 => &hs,
                4 => &|o: &Value| tracker::n(&o["kills"]),
                5 => &|o: &Value| tracker::n(&o["deaths"]),
                _ => &rounds,
            };
            rows.sort_by(|a, b| by(b).total_cmp(&by(a)));
            let most = played.iter().map(|o| rounds(o)).fold(1.0, f64::max);
            use Side::{Left, Right};
            // What there is no room for is left out, the least asked for first.
            let room = ui.available_width();
            let (some, all) = (f32::from(u8::from(room >= 750.0)), f32::from(u8::from(room >= 940.0)));
            let w = cols(room, &[("Operator", 2.0, Left), ("Rounds", 1.3, Left), ("Rounds won", 1.4, Left), ("K/D", 0.65, Right), ("Headshots", 0.95, Right), ("Kills", 0.65, Right), ("Deaths", 0.75, Right), ("First kills / deaths", 1.5 * some, Right), ("Clutches", 0.9 * some, Right), ("2 / 3 / 4 / 5 kills", 1.35 * all, Right)]);
            // Which heading sorts by what; a heading that sorts by nothing is left alone.
            let sorts = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), None, None, None];
            if let Some(Some(sort)) = header(ui, &w, sorts.iter().position(|s| *s == Some(self.tracker.operator_sort)), |i| sorts[i].is_some()).and_then(|i| sorts.get(i)) {
                self.tracker.operator_sort = *sort;
            }
            for o in rows {
                let g = |k: &str| tracker::n(&o[k]);
                let (clutch_won, clutch_all) = clutches(o);
                row(ui, &w, 44.0, None, |r| {
                    r.cell(|ui| {
                        operator_icon(ui, &slug(o), 36.0, tint(o));
                        let position = config.and_then(|c| c["operators"][slug(o).as_str()]["position"].as_str()).unwrap_or("");
                        two_lines(ui, bold(plain(tracker::name(config, "operators", &slug(o)))).size(14.0).color(ink()), plain(tracker::name(config, "operator_positions", position)).size(12.0).color(faint()));
                    });
                    r.cell(|ui| metered(ui, num(rounds(o)), rounds(o) / most, tint(o)));
                    r.cell(|ui| against_half(ui, won(o)));
                    r.strong(format!("{:.2}", kd(o)), kd_colour(kd(o)));
                    r.text(format!("{:.0}%", hs(o)), ink());
                    r.text(num(g("kills")), ink());
                    r.text(num(g("deaths")), muted());
                    r.text(format!("{} / {}", num(g("opening_kills")), num(g("opening_deaths"))), ink());
                    r.text(format!("{} / {}", num(clutch_won), num(clutch_all)), if clutch_won > 0.0 { ink() } else { muted() });
                    r.text(format!("{} / {} / {} / {}", num(g("kills_2k")), num(g("kills_3k")), num(g("kills_4k")), num(g("kills_5k"))), if g("kills_5k") > 0.0 { gold() } else { ink() });
                });
            }
        });
        ui.add_space(GAP);
    }

    pub(super) fn tracker_maps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, id: &str) {
        let mut season = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            season = self.table_choices(ui, config, profile);
            labelled(ui, "Search", |ui| {
                let wide = (ui.available_width() - 4.0).clamp(120.0, 260.0);
                ui.add(egui::TextEdit::singleline(&mut self.tracker.here.map_query).hint_text(rt("Find a map").color(faint())).desired_width(wide).margin(egui::Margin::symmetric(10.0, 7.0)).char_limit(24));
            });
        });
        ui.add_space(GAP);
        let answer = tracker::get(ctx, &part_path(id, "maps", season.as_deref(), self.tracker.here.table_playlist.as_deref(), None));
        if !waiting(ui, &answer) {
            return;
        }
        let Some(list) = answer.ready().and_then(Value::as_array) else { return };
        let name = |m: &Value| tracker::name(config, "maps", m["map"].as_str().unwrap_or(""));
        let looked = self.tracker.here.map_query.trim().to_lowercase();
        let played: Vec<&Value> = list.iter().filter(|m| tracker::n(&m["matches_played"]) > 0.0 && name(m).to_lowercase().contains(&looked)).collect();
        if played.is_empty() {
            note(ui, "No map that fits these choices.", muted());
            ui.add_space(GAP);
            return;
        }
        let matches = |m: &Value| tracker::n(&m["matches_played"]);
        let won = |m: &Value| tracker::share(tracker::n(&m["wins"]), tracker::n(&m["wins"]) + tracker::n(&m["losses"]));
        let rounds_won = |m: &Value| tracker::share(tracker::n(&m["round_wins"]), tracker::n(&m["round_wins"]) + tracker::n(&m["round_losses"]));
        let kd = |m: &Value| tracker::ratio(tracker::n(&m["kills"]), tracker::n(&m["deaths"]));
        let hs = |m: &Value| tracker::share(tracker::n(&m["headshots"]), tracker::n(&m["kills"]));
        let lived = |m: &Value| tracker::share(tracker::n(&m["round_survivals"]), tracker::n(&m["rounds"]));

        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut rows = played.clone();
            let by: &dyn Fn(&Value) -> f64 = match self.tracker.map_sort {
                1 => &|m: &Value| tracker::n(&m["wins"]),
                2 => &won,
                3 => &rounds_won,
                4 => &kd,
                5 => &hs,
                6 => &lived,
                _ => &matches,
            };
            rows.sort_by(|a, b| by(b).total_cmp(&by(a)));
            use Side::{Left, Right};
            let room = ui.available_width();
            let (some, all) = (f32::from(u8::from(room >= 750.0)), f32::from(u8::from(room >= 940.0)));
            let w = cols(room, &[("Map", 2.0, Left), ("Matches", 0.9, Right), ("Wins", 0.7, Right), ("Win rate", 0.95, Right), ("Rounds won", 1.25 * some, Right), ("K/D", 0.65, Right), ("First kills / deaths", 1.65, Right), ("Headshots", 1.0, Right), ("Survived", 0.9 * some, Right), ("Clutches", 0.95 * some, Right), ("Time played", 1.1 * all, Right), ("Aces", 0.6 * all, Right)]);
            let sorts = [None, Some(0), Some(1), Some(2), Some(3), Some(4), None, Some(5), Some(6), None, None, None];
            if let Some(Some(sort)) = header(ui, &w, sorts.iter().position(|s| *s == Some(self.tracker.map_sort)), |i| sorts[i].is_some()).and_then(|i| sorts.get(i)) {
                self.tracker.map_sort = *sort;
            }
            for m in rows {
                let g = |k: &str| tracker::n(&m[k]);
                // Lit by how the player does there: green where more is won than lost.
                let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 50.0));
                let (card, tint) = (pal().card, rate_colour(won(m)));
                if matches(m) >= 3.0 && tint != ink() {
                    gradient(ui.painter(), area, 0.0, |x, _| lerp_color(card, tint, 0.15 * (1.0 - x / 0.42).max(0.0)));
                }
                row(ui, &w, 50.0, None, |r| {
                    r.cell(|ui| {
                        ui.add(egui::Label::new(din(plain(name(m))).size(17.0).color(ink())).truncate());
                    });
                    r.text(num(matches(m)), ink());
                    r.text(num(g("wins")), ink());
                    r.strong(format!("{:.0}%", won(m)), rate_colour(won(m)));
                    r.text(format!("{:.0}%", rounds_won(m)), ink());
                    r.strong(format!("{:.2}", kd(m)), kd_colour(kd(m)));
                    let ahead = g("opening_kills") - g("opening_deaths");
                    r.text(format!("{} / {}  ({})", num(g("opening_kills")), num(g("opening_deaths")), signed(ahead)), if ahead == 0.0 { ink() } else { way_colour(ahead) });
                    r.text(format!("{:.0}%", hs(m)), ink());
                    r.text(format!("{:.0}%", lived(m)), ink());
                    r.text(format!("{} / {}", num(g("clutch_wins")), num(g("clutches"))), if g("clutch_wins") > 0.0 { ink() } else { muted() });
                    r.text(hours(g("playtime")), muted());
                    r.text(num(g("kills_5k")), if g("kills_5k") > 0.0 { gold() } else { muted() });
                });
            }
        });
        ui.add_space(GAP);

        // Everything together, across the maps listed.
        let sum = |k: &str| played.iter().map(|m| tracker::n(&m[k])).sum::<f64>();
        boxed(ui, "These maps together", None, |ui| {
            stats(ui, 4, &[
                ("Matches", num(sum("matches_played")), String::new(), ink()),
                ("Matches won", pct(tracker::share(sum("wins"), sum("wins") + sum("losses"))), String::new(), rate_colour(tracker::share(sum("wins"), sum("wins") + sum("losses")))),
                ("Rounds won", pct(tracker::share(sum("round_wins"), sum("round_wins") + sum("round_losses"))), String::new(), ink()),
                ("K/D", format!("{:.2}", tracker::ratio(sum("kills"), sum("deaths"))), String::new(), kd_colour(tracker::ratio(sum("kills"), sum("deaths")))),
                ("Time played", hours(sum("playtime")), String::new(), ink()),
                ("Clutches won", format!("{} / {}", num(sum("clutch_wins")), num(sum("clutches"))), String::new(), ink()),
                ("Rounds survived", pct(tracker::share(sum("round_survivals"), sum("rounds"))), String::new(), ink()),
                ("Aces", num(sum("kills_5k")), String::new(), if sum("kills_5k") > 0.0 { gold() } else { ink() }),
            ]);
        });
    }

    /// Everyone ranked, division by division, and the best of them: by game mode, by what they
    /// lead in, and by what they play on.
    pub(super) fn tracker_board(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, me: Option<&Value>, still: bool) {
        let families: [(usize, &str, &str); 3] = [(2, "all", "Global"), (0, "pc", "PC"), (1, "console", meant("Console", "Game consoles"))];
        let modes = modes(config);
        let at = modes.iter().position(|m| Some(&m.slug) == self.tracker.board_mode.as_ref()).unwrap_or(0);
        let mode = &modes[at];
        let stat = self.tracker.board_stat.clone().filter(|s| mode.stats.contains(s)).unwrap_or_else(|| mode.stats[0].clone());
        let family = families.iter().find(|f| f.0 == self.tracker.board_platform).map_or("pc", |f| f.1);
        let regions: Vec<String> = config.and_then(|c| c["regions"].as_object()).into_iter().flatten().map(|(slug, _)| slug.clone()).collect();
        let region = self.tracker.board_region.clone().filter(|r| regions.contains(r)).or_else(|| regions.first().cloned());
        let page = self.tracker.board_page.max(1);
        let path = board_path(mode, &stat, family, region.as_deref(), page);
        let board = tracker::get(ctx, &path);

        // The choices, each under what it is.
        let before = (at, stat.clone(), self.tracker.board_platform, region.clone());
        let choice = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                roomy(ui);
                ui.label(rt(label).size(12.5).color(muted()));
                add(ui);
            });
        };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            choice(ui, "Game mode", &mut |ui| {
                egui::ComboBox::from_id_salt("board-mode").width(170.0).selected_text(plain(mode.name.as_str())).show_ui(ui, |ui| {
                    for (n, m) in modes.iter().enumerate() {
                        if ui.selectable_label(n == at, plain(m.name.as_str())).clicked() {
                            self.tracker.board_mode = Some(m.slug.clone());
                        }
                    }
                });
            });
            choice(ui, "Leaderboard by", &mut |ui| {
                egui::ComboBox::from_id_salt("board-stat").width(150.0).selected_text(rt(stat_name(&stat))).show_ui(ui, |ui| {
                    for s in &mode.stats {
                        if ui.selectable_label(*s == stat, rt(stat_name(s))).clicked() {
                            self.tracker.board_stat = Some(s.clone());
                        }
                    }
                });
            });
            if mode.by_region {
                choice(ui, "Region", &mut |ui| {
                    egui::ComboBox::from_id_salt("board-region").width(190.0).selected_text(plain(region.as_deref().map(|r| tracker::name(config, "regions", r)).unwrap_or_default())).show_ui(ui, |ui| {
                        for r in &regions {
                            if ui.selectable_label(Some(r) == region.as_ref(), plain(tracker::name(config, "regions", r))).clicked() {
                                self.tracker.board_region = Some(r.clone());
                            }
                        }
                    });
                });
            }
            choice(ui, "Platform", &mut |ui| {
                segmented(ui, &mut self.tracker.board_platform, &families.map(|(n, _, name)| (n, name)));
            });
            if let Some(at) = board.ready().and_then(|b| b["last_updated"].as_str()) {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ui.add(egui::Label::new(plain(tf!("updated {}", tracker::ago(at))).size(12.5).color(faint())).truncate());
                });
            }
        });
        let after = (self.tracker.board_mode.as_ref().and_then(|s| modes.iter().position(|m| m.slug == *s)).unwrap_or(0), self.tracker.board_stat.clone().filter(|s| mode.stats.contains(s)).unwrap_or_else(|| mode.stats[0].clone()), self.tracker.board_platform, self.tracker.board_region.clone().filter(|r| regions.contains(r)).or_else(|| regions.first().cloned()));
        if before != after {
            // Another board starts from its first page.
            self.tracker.board_page = 1;
        }
        ui.add_space(GAP);

        // Everyone ranked, with your own division lit.
        let kept = match mode.slug.as_str() {
            "ranked" => Some("ranked_season_records"),
            "ranked-solo" => Some("ranked_solo_season_records"),
            _ => None,
        };
        if let Some(kept) = kept {
            let crowd = tracker::get(ctx, &crowd_path(family, &mode.slug));
            if let Some(crowd) = crowd.ready().and_then(Crowd::of) {
                let mine = me.filter(|p| family == "all" || (p["platform"].as_str() == Some("pc")) == (family == "pc")).zip(tracker::current_season(config)).and_then(|(p, season)| p[kept][season.as_str()]["rank"].as_str()).filter(|r| crowd.place(r).is_some());
                panel().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(din(plain(num(crowd.total))).size(27.0).color(ink()));
                        ui.label(rt("ranked players this season").size(13.0).color(muted()));
                        if let Some(at) = mine.and_then(|r| crowd.place(r)) {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(din(plain(top_text(crowd.top(at)))).size(20.0).color(ink()));
                                ui.label(rt("Your place").size(13.0).color(muted()));
                            });
                        }
                    });
                    let you = ts("You're here");
                    skyline(ui, config, &crowd, mine.map(|r| (r, you.as_str())), vec2(ui.available_width(), 240.0), true, still);
                });
                ui.add_space(GAP);
            }
        }

        if !waiting(ui, &board) {
            return;
        }
        let Some(b) = board.ready() else { return };
        let empty = Vec::new();
        let entries = b["entries"].as_array().unwrap_or(&empty);
        if entries.is_empty() {
            return note(ui, "stats.cc has nobody on this leaderboard yet.", muted());
        }
        let mut look_up = None;
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            use Side::{Left, Right};
            // What the board is by has a lit column of its own, so it isn't among the others too.
            let more = if ui.available_width() >= 860.0 { 1.0 } else { 0.0 };
            let others: Vec<(&'static str, f32, &str)> = [("Matches", 0.9 * more, "matches"), ("Win rate", 1.5, "wr"), ("K/D", 0.7, "kd"), ("Headshots", 1.0 * more, "hs")].into_iter().filter(|o| o.2 != stat).collect();
            let mut of = vec![("", 0.55, Left), ("#", 0.6, Right), (meant("Player", "Player name"), 2.3, Left), (meant("Level", "Player level"), 0.85, Right)];
            of.extend(others.iter().map(|o| (o.0, o.1, if o.2 == "wr" { Left } else { Right })));
            let lit = of.len();
            of.extend([(stat_name(&stat), 1.2, Right), ("Rank", if more > 0.0 { 1.8 } else { 2.1 }, Left)]);
            let w = cols(ui.available_width(), &of);
            header(ui, &w, Some(lit), |_| false);
            for e in entries {
                let p = &e["profile"];
                let record = &e["record"];
                // The board's own record leaves some figures out, which the player's for that queue has.
                let queue = if mode.slug == "ranked-solo" { "ranked_solo_season_mode_record" } else { "ranked_season_mode_record" };
                let g = |k: &str| [&record[k], &p[queue][k]].into_iter().find(|v| v.is_number()).map(tracker::n);
                let rank = [&p["ranked_season_record"], &p["ranked_solo_season_record"], &p["legend_season_record"]][match mode.slug.as_str() { "ranked-solo" => 1, "legend-division" => 2, _ => 0 }]["rank"].as_str().unwrap_or("");
                let name = p["username"].as_str().unwrap_or("?");
                let moved = tracker::n(&e["position_delta"]);
                let place = tracker::n(&e["position"]);
                // The first three stand taller than the rest.
                let first = place <= 3.0;
                let mine = me.is_some_and(|m| m["id"].is_string() && m["id"] == p["id"]);
                if row(ui, &w, if first { 60.0 } else { 40.0 }, mine.then(|| accent().gamma_multiply(0.14)), |r| {
                    r.cell(|ui| {
                        if moved != 0.0 {
                            let (a, shown) = ui.allocate_exact_size(vec2(30.0, 18.0), Sense::hover());
                            let colour = if moved > 0.0 { win() } else { loss() };
                            arrow(ui.painter(), a.left_center() + vec2(5.0, 0.0), moved > 0.0, colour);
                            ui.painter().text(a.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, num(moved.abs()), FontId::new(14.0, figures()), muted());
                            shown.on_hover_text(tx("Places moved since the board was last worked out"));
                        }
                    });
                    r.cell(|ui| {
                        ui.label(din(plain(num(place))).size(if first { 24.0 } else { 15.5 }).color(if first { ink() } else { muted() }));
                    });
                    r.cell(|ui| {
                        if let Some(who) = tracker::player_of(p) {
                            let side = if first { 40.0 } else { 26.0 };
                            let (picture, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                            // The level has a column of its own here.
                            portrait(ui, picture, &Player { level: 0, ..who }, first.then(|| rank_tint(config, rank)));
                            ui.add_space(4.0);
                        }
                        ui.add(egui::Label::new(bold(plain(name)).size(if first { 16.0 } else { 14.0 }).color(ink())).truncate());
                        if family == "all" {
                            ui.add(egui::Label::new(plain(tracker::name(config, "platforms", p["platform"].as_str().unwrap_or(""))).size(12.0).color(faint())).truncate());
                        }
                    });
                    r.text(num(tracker::n(&p["level"])), muted());
                    for (_, _, key) in &others {
                        match (*key, g(key)) {
                            (_, None) => r.text("\u{2013}", faint()),
                            // The best win far past the end of a scale around half, so here it runs from nought.
                            ("wr", Some(v)) => r.cell(|ui| metered(ui, format!("{v:.0}%"), v / 100.0, win())),
                            ("kd", Some(v)) => r.strong(format!("{v:.2}"), kd_colour(v)),
                            ("hs", Some(v)) => r.text(format!("{v:.0}%"), ink()),
                            (_, Some(v)) => r.text(num(v), ink()),
                        }
                    }
                    r.lit(stat_shown(&stat, tracker::n(&e["value"])), if first { 20.0 } else { 16.0 });
                    r.cell(|ui| rank_cell(ui, config, rank, if first { 42.0 } else { 30.0 }));
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                {
                    look_up = tracker::player_of(p);
                }
            }
        });
        // As many pages as the board has, up to as far as its entries go.
        let paging = &b["pagination"];
        let whole = [tracker::n(&paging["total_items"]), tracker::n(&b["max_entries"])].into_iter().filter(|n| *n > 0.0).fold(f64::MAX, f64::min);
        let pages = if whole == f64::MAX { 1 } else { (whole / PER_PAGE as f64).ceil().max(1.0) as usize };
        if pages > 1 {
            ui.add_space(12.0);
            if let Some(to) = pager(ui, page, pages) {
                self.tracker.board_page = to;
            }
        }
        ui.add_space(GAP);
        if let Some(p) = look_up {
            self.tracker.show(cfg, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_near_the_open_one_are_offered() {
        assert_eq!(page_list(1, 100), [1, 2, 3, 4, 5, 6, 0, 100]);
        assert_eq!(page_list(50, 100), [1, 0, 48, 49, 50, 51, 52, 0, 100]);
        assert_eq!(page_list(100, 100), [1, 0, 95, 96, 97, 98, 99, 100]);
        assert_eq!(page_list(2, 3), [1, 2, 3]);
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
        assert_eq!(board_path(&found[0], "rp", "pc", Some("na"), 1), "/leaderboard/ranked?stat=rp&platform=pc&page=1&per_page=100");
        assert_eq!(board_path(&found[1], "rp", "all", Some("na"), 2), "/leaderboard/playlists/legend-division?stat=rp&platform=all&region=na&page=2&per_page=100");
        // Before the lists are in, the ranked board is still there.
        assert_eq!(modes(None).len(), 1);
    }
}
