//! The Tracker tab's tables: operators, maps, the leaderboard and the search.

use super::theme::{rt, ts, tx};
use super::tracker_look::*;
use super::tracker_page::{hours, waiting, Tab, PLATFORMS};
use super::App;
use crate::tracker;
use eframe::egui::{self, vec2, Align, Color32, Layout, Sense};
use serde_json::Value;

/// A player's clutches in a row of figures: won, and how many there were.
fn clutches(v: &Value) -> (f64, f64) {
    let sum = |end: &str| ["1v1", "1v2", "1v3", "1v4", "1v5", "1vx"].iter().map(|k| tracker::n(&v[format!("clutch_{k}_{end}")])).sum::<f64>();
    (sum("wins"), sum("wins") + sum("losses"))
}

/// One of the boxes above a table that name its leaders.
fn leader(ui: &mut egui::Ui, width: f32, edge: Color32, title: &str, operator: Option<&str>, name: String, figure: String, under: String) {
    feature(ui, width, edge, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(rt(title).size(11.0).color(MUTED));
        ui.horizontal(|ui| {
            if let Some(slug) = operator {
                operator_icon(ui, slug, 34.0, edge);
            }
            ui.add(egui::Label::new(bold(plain(name)).size(19.0).color(TEXT)).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(bold(plain(figure)).size(19.0).color(edge));
            });
        });
        ui.add(egui::Label::new(plain(under).size(11.0).color(FAINT)).truncate());
    });
}

impl App {
    pub(super) fn tracker_operators(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, id: &str) {
        let answer = tracker::get(ctx, &format!("/profile/{id}/operators"));
        if !waiting(ui, &answer) {
            return;
        }
        let Some(list) = answer.ready().and_then(Value::as_array) else { return };
        let played: Vec<&Value> = list.iter().filter(|o| tracker::n(&o["rounds_played"]) > 0.0).collect();
        if played.is_empty() {
            return note(ui, "stats.cc has no operator rounds for this player yet.", MUTED);
        }
        let slug = |o: &Value| o["operator"].as_str().unwrap_or("").to_string();
        let side_of = |o: &Value| config.and_then(|c| c["operators"][slug(o).as_str()]["side"].as_str()).unwrap_or("").to_string();
        let rounds = |o: &Value| tracker::n(&o["rounds_played"]);
        let won = |o: &Value| tracker::share(tracker::n(&o["wins"]), tracker::n(&o["wins"]) + tracker::n(&o["losses"]));
        let kd = |o: &Value| tracker::ratio(tracker::n(&o["kills"]), tracker::n(&o["deaths"]));
        let hs = |o: &Value| tracker::share(tracker::n(&o["headshots"]), tracker::n(&o["kills"]));
        let tint = |o: &Value| tracker::colour(config, "operators", &slug(o)).map_or(ACCENT, rgb);

        // The leaders, among operators played enough for the figure to mean something.
        let enough: Vec<&Value> = {
            let often: Vec<&Value> = played.iter().copied().filter(|o| rounds(o) >= 20.0).collect();
            if often.is_empty() { played.clone() } else { often }
        };
        let gap = 10.0;
        let third = (ui.available_width() - 2.0 * gap) / 3.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if let Some(o) = played.iter().copied().max_by(|a, b| rounds(a).total_cmp(&rounds(b))) {
                leader(ui, third, tint(o), "Most played", Some(slug(o).as_str()), tracker::name(config, "operators", &slug(o)), num(rounds(o)), tf!("{} rounds, {} won", num(rounds(o)), format!("{:.0}%", won(o))));
            }
            if let Some(o) = enough.iter().copied().max_by(|a, b| kd(a).total_cmp(&kd(b))) {
                leader(ui, third, tint(o), "Best K/D", Some(slug(o).as_str()), tracker::name(config, "operators", &slug(o)), format!("{:.2}", kd(o)), tf!("{} kills, {} deaths", num(tracker::n(&o["kills"])), num(tracker::n(&o["deaths"]))));
            }
            if let Some(o) = enough.iter().copied().max_by(|a, b| won(a).total_cmp(&won(b))) {
                leader(ui, third, tint(o), "Most rounds won", Some(slug(o).as_str()), tracker::name(config, "operators", &slug(o)), format!("{:.0}%", won(o)), tf!("{} rounds, {} won", num(rounds(o)), format!("{:.0}%", won(o))));
            }
        });
        ui.add_space(10.0);

        // Attack and defence, side by side.
        let half = (ui.available_width() - gap) / 2.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (side, title, edge) in [("attacker", "Attack", GOLD), ("defender", "Defence", ACCENT)] {
                let of: Vec<&Value> = played.iter().copied().filter(|o| side_of(o) == side).collect();
                let sum = |k: &str| of.iter().map(|o| tracker::n(&o[k])).sum::<f64>();
                ui.allocate_ui_with_layout(vec2(half, 10.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(half);
                    panel().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        head(ui, title, Some(tf!("{} operators", of.len())));
                        let share = tracker::share(sum("wins"), sum("wins") + sum("losses"));
                        stats(ui, 5, &[
                            ("Rounds", num(sum("rounds_played")), String::new(), TEXT),
                            ("Rounds won", format!("{share:.1}%"), String::new(), rate_colour(share)),
                            ("K/D", format!("{:.2}", tracker::ratio(sum("kills"), sum("deaths"))), String::new(), kd_colour(tracker::ratio(sum("kills"), sum("deaths")))),
                            ("Headshots", format!("{:.0}%", tracker::share(sum("headshots"), sum("kills"))), String::new(), TEXT),
                            ("First kills", num(sum("opening_kills")), tf!("first to die in {}", num(sum("opening_deaths"))), TEXT),
                        ]);
                        split_bar(ui, ui.available_width(), 6.0, &[(sum("wins"), WIN), (sum("losses"), LOSS)]);
                        let _ = edge;
                    });
                });
            }
        });
        ui.add_space(10.0);

        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                pick(ui, &mut self.tracker.operator_side, &[(0, "All"), (1, "Attackers"), (2, "Defenders")]);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(rt("Every season and playlist together. Click a heading to sort by it.").size(11.5).color(FAINT));
                });
            });
            ui.add_space(6.0);
            let mut rows: Vec<&Value> = played.iter().copied().filter(|o| match self.tracker.operator_side { 1 => side_of(o) == "attacker", 2 => side_of(o) == "defender", _ => true }).collect();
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
            let w = widths(ui.available_width(), &[2.2, 1.3, 1.3, 0.7, 0.9, 0.7, 0.7, 1.3, 0.9, 1.4, 0.6]);
            // Which heading sorts by what; a heading that sorts by nothing is left alone.
            let sorts = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), None, None, None, None];
            if let Some(Some(sort)) = header(ui, &w, &["Operator", "Rounds", "Rounds won", "K/D", "Headshots", "Kills", "Deaths", "First kills / deaths", "Clutches", "2 / 3 / 4 / 5 kills", "Trades"], sorts.iter().position(|s| *s == Some(self.tracker.operator_sort))).and_then(|i| sorts.get(i)) {
                self.tracker.operator_sort = *sort;
            }
            for (n, o) in rows.into_iter().enumerate() {
                let g = |k: &str| tracker::n(&o[k]);
                let (clutch_won, clutch_all) = clutches(o);
                row(ui, &w, 30.0, stripe(n), |r| {
                    r.cell(|ui| {
                        operator_icon(ui, &slug(o), 26.0, tint(o));
                        ui.label(bold(plain(tracker::name(config, "operators", &slug(o)))).size(12.5).color(TEXT));
                        let position = config.and_then(|c| c["operators"][slug(o).as_str()]["position"].as_str()).unwrap_or("");
                        ui.add(egui::Label::new(plain(tracker::name(config, "operator_positions", position)).size(11.0).color(FAINT)).truncate());
                    });
                    r.cell(|ui| metered(ui, num(rounds(o)), rounds(o) / most, tint(o), TEXT));
                    r.cell(|ui| metered(ui, format!("{:.0}%", won(o)), won(o) / 100.0, rate_colour(won(o)), TEXT));
                    r.strong(format!("{:.2}", kd(o)), kd_colour(kd(o)));
                    r.text(format!("{:.0}%", hs(o)), TEXT);
                    r.text(num(g("kills")), TEXT);
                    r.text(num(g("deaths")), MUTED);
                    r.text(format!("{} / {}", num(g("opening_kills")), num(g("opening_deaths"))), TEXT);
                    r.text(format!("{} / {}", num(clutch_won), num(clutch_all)), if clutch_won > 0.0 { TEXT } else { MUTED });
                    r.text(format!("{} / {} / {} / {}", num(g("kills_2k")), num(g("kills_3k")), num(g("kills_4k")), num(g("kills_5k"))), if g("kills_5k") > 0.0 { GOLD } else { TEXT });
                    r.text(num(g("trades")), MUTED);
                });
            }
        });
        ui.add_space(10.0);
    }

    pub(super) fn tracker_maps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, id: &str) {
        let answer = tracker::get(ctx, &format!("/profile/{id}/maps"));
        if !waiting(ui, &answer) {
            return;
        }
        let Some(list) = answer.ready().and_then(Value::as_array) else { return };
        let played: Vec<&Value> = list.iter().filter(|m| tracker::n(&m["matches_played"]) > 0.0).collect();
        if played.is_empty() {
            return note(ui, "stats.cc has no maps for this player yet.", MUTED);
        }
        let name = |m: &Value| tracker::name(config, "maps", m["map"].as_str().unwrap_or(""));
        let matches = |m: &Value| tracker::n(&m["matches_played"]);
        let won = |m: &Value| tracker::share(tracker::n(&m["wins"]), tracker::n(&m["wins"]) + tracker::n(&m["losses"]));
        let rounds_won = |m: &Value| tracker::share(tracker::n(&m["round_wins"]), tracker::n(&m["round_wins"]) + tracker::n(&m["round_losses"]));
        let kd = |m: &Value| tracker::ratio(tracker::n(&m["kills"]), tracker::n(&m["deaths"]));
        let hs = |m: &Value| tracker::share(tracker::n(&m["headshots"]), tracker::n(&m["kills"]));
        let time = |m: &Value| tracker::n(&m["playtime"]);

        let enough: Vec<&Value> = {
            let often: Vec<&Value> = played.iter().copied().filter(|m| matches(m) >= 5.0).collect();
            if often.is_empty() { played.clone() } else { often }
        };
        let gap = 10.0;
        let quarter = (ui.available_width() - 3.0 * gap) / 4.0;
        let record = |m: &Value| tf!("{} matches, {} won", num(matches(m)), format!("{:.0}%", won(m)));
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if let Some(m) = played.iter().copied().max_by(|a, b| matches(a).total_cmp(&matches(b))) {
                leader(ui, quarter, ACCENT, "Most played", None, name(m), num(matches(m)), hours(time(m)));
            }
            if let Some(m) = enough.iter().copied().max_by(|a, b| won(a).total_cmp(&won(b))) {
                leader(ui, quarter, WIN, "Best map", None, name(m), format!("{:.0}%", won(m)), record(m));
            }
            if let Some(m) = enough.iter().copied().min_by(|a, b| won(a).total_cmp(&won(b))) {
                leader(ui, quarter, LOSS, "Hardest map", None, name(m), format!("{:.0}%", won(m)), record(m));
            }
            if let Some(m) = enough.iter().copied().max_by(|a, b| kd(a).total_cmp(&kd(b))) {
                leader(ui, quarter, GOLD, "Best K/D", None, name(m), format!("{:.2}", kd(m)), tf!("{} kills, {} deaths", num(tracker::n(&m["kills"])), num(tracker::n(&m["deaths"]))));
            }
        });
        ui.add_space(10.0);

        // Everything together, across every map.
        let sum = |k: &str| played.iter().map(|m| tracker::n(&m[k])).sum::<f64>();
        boxed(ui, "Every map together", Some(ts("Every season and playlist together. Click a heading to sort by it.")), |ui| {
            stats(ui, 8, &[
                ("Matches", num(sum("matches_played")), String::new(), TEXT),
                ("Matches won", pct(tracker::share(sum("wins"), sum("wins") + sum("losses"))), String::new(), rate_colour(tracker::share(sum("wins"), sum("wins") + sum("losses")))),
                ("Rounds won", pct(tracker::share(sum("round_wins"), sum("round_wins") + sum("round_losses"))), String::new(), TEXT),
                ("K/D", format!("{:.2}", tracker::ratio(sum("kills"), sum("deaths"))), String::new(), kd_colour(tracker::ratio(sum("kills"), sum("deaths")))),
                ("Time played", hours(sum("playtime")), String::new(), TEXT),
                ("Clutches won", format!("{} / {}", num(sum("clutch_wins")), num(sum("clutches"))), String::new(), TEXT),
                ("Rounds survived", pct(tracker::share(sum("round_survivals"), sum("rounds"))), String::new(), TEXT),
                ("Aces", num(sum("kills_5k")), String::new(), if sum("kills_5k") > 0.0 { GOLD } else { TEXT }),
            ]);
        });

        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut rows = played.clone();
            let by: &dyn Fn(&Value) -> f64 = match self.tracker.map_sort {
                1 => &won,
                2 => &rounds_won,
                3 => &kd,
                4 => &hs,
                5 => &time,
                _ => &matches,
            };
            rows.sort_by(|a, b| by(b).total_cmp(&by(a)));
            let most = played.iter().map(|m| matches(m)).fold(1.0, f64::max);
            let w = widths(ui.available_width(), &[1.8, 1.3, 0.9, 1.4, 1.4, 0.7, 0.9, 1.1, 0.9, 0.9, 0.5]);
            let sorts = [None, Some(0), None, Some(1), Some(2), Some(3), Some(4), Some(5), None, None, None];
            if let Some(Some(sort)) = header(ui, &w, &["Map", "Matches", "Won \u{2013} lost", "Matches won", "Rounds won", "K/D", "Headshots", "Time played", "Clutches", "Survived", "Aces"], sorts.iter().position(|s| *s == Some(self.tracker.map_sort))).and_then(|i| sorts.get(i)) {
                self.tracker.map_sort = *sort;
            }
            for (n, m) in rows.into_iter().enumerate() {
                let g = |k: &str| tracker::n(&m[k]);
                row(ui, &w, 30.0, stripe(n), |r| {
                    r.strong(name(m), TEXT);
                    r.cell(|ui| metered(ui, num(matches(m)), matches(m) / most, ACCENT, TEXT));
                    r.text(format!("{} \u{2013} {}", num(g("wins")), num(g("losses"))), MUTED);
                    r.cell(|ui| metered(ui, format!("{:.0}%", won(m)), won(m) / 100.0, rate_colour(won(m)), TEXT));
                    r.cell(|ui| metered(ui, format!("{:.0}%", rounds_won(m)), rounds_won(m) / 100.0, rate_colour(rounds_won(m)), TEXT));
                    r.strong(format!("{:.2}", kd(m)), kd_colour(kd(m)));
                    r.text(format!("{:.0}%", hs(m)), TEXT);
                    r.text(hours(time(m)), MUTED);
                    r.text(format!("{} / {}", num(g("clutch_wins")), num(g("clutches"))), if g("clutch_wins") > 0.0 { TEXT } else { MUTED });
                    r.text(format!("{:.0}%", tracker::share(g("round_survivals"), g("rounds"))), TEXT);
                    r.text(num(g("kills_5k")), if g("kills_5k") > 0.0 { GOLD } else { MUTED });
                });
            }
        });
        ui.add_space(10.0);
    }

    pub(super) fn tracker_board(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>) {
        const FAMILIES: [(&str, &str); 2] = [("pc", "PC"), ("console", "Console")];
        ui.horizontal(|ui| {
            let options: Vec<(usize, &str)> = FAMILIES.iter().enumerate().map(|(i, (_, name))| (i, *name)).collect();
            pick(ui, &mut self.tracker.board_platform, &options);
            ui.label(rt("The 50 highest rank points this season").size(12.0).color(MUTED));
        });
        ui.add_space(10.0);
        let family = FAMILIES[self.tracker.board_platform.min(1)].0;
        let board = tracker::get(ctx, &format!("/leaderboard/ranked?stat=rp&platform={family}&per_page=50"));
        if !waiting(ui, &board) {
            return;
        }
        let Some(b) = board.ready() else { return };
        let empty = Vec::new();
        let entries = b["entries"].as_array().unwrap_or(&empty);
        let mut look_up = None;

        // The first three, each in a box of its own.
        let gap = 10.0;
        let third = (ui.available_width() - 2.0 * gap) / 3.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (e, edge) in entries.iter().take(3).zip([GOLD, Color32::from_rgb(0xC9, 0xD3, 0xE0), Color32::from_rgb(0xD9, 0x8E, 0x55)]) {
                let p = &e["profile"];
                let rec = &p["ranked_season_mode_record"];
                let rank = p["ranked_season_record"]["rank"].as_str().unwrap_or("");
                let name = p["username"].as_str().unwrap_or("?");
                let shown = ui.allocate_ui_with_layout(vec2(third, 10.0), Layout::top_down(Align::Min), |ui| {
                    feature(ui, third, edge, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(bold(plain(format!("{}", tracker::n(&e["position"])))).size(30.0).color(edge));
                            rank_badge(ui, config, rank, 56.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.add(egui::Label::new(bold(plain(name)).size(17.0).color(TEXT)).truncate());
                                ui.label(bold(plain(tf!("{} RP", num(tracker::n(&e["value"]))))).size(14.0).color(rank_tint(config, rank)));
                                ui.add(egui::Label::new(plain(tf!("{} won, {} lost", num(tracker::n(&rec["wins"])), num(tracker::n(&rec["losses"])))).size(11.0).color(MUTED)).truncate());
                            });
                        });
                        ui.add_space(4.0);
                        stats(ui, 4, &[
                            ("Win rate", format!("{:.0}%", tracker::n(&rec["wr"])), String::new(), rate_colour(tracker::n(&rec["wr"]))),
                            ("K/D", format!("{:.2}", tracker::n(&rec["kd"])), String::new(), kd_colour(tracker::n(&rec["kd"]))),
                            ("Headshots", format!("{:.0}%", tracker::n(&rec["hs"])), String::new(), TEXT),
                            ("Level", num(tracker::n(&p["level"])), String::new(), TEXT),
                        ]);
                    });
                });
                if shown.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    look_up = p["platform"].as_str().map(|pl| (pl.to_string(), name.to_string()));
                }
            }
        });
        ui.add_space(10.0);

        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let w = widths(ui.available_width(), &[0.8, 2.2, 1.7, 0.9, 0.7, 0.8, 1.0, 1.3, 0.7, 0.9, 1.2]);
            header(ui, &w, &["#", "Player", "Rank", "RP", "Level", "Matches", "Won \u{2013} lost", "Win rate", "K/D", "Headshots", "Kills per match"], Some(3));
            for (n, e) in entries.iter().enumerate() {
                let p = &e["profile"];
                let rec = &p["ranked_season_mode_record"];
                let g = |k: &str| tracker::n(&rec[k]);
                let rank = p["ranked_season_record"]["rank"].as_str().unwrap_or("");
                let name = p["username"].as_str().unwrap_or("?");
                let moved = tracker::n(&e["position_delta"]);
                if row(ui, &w, 32.0, stripe(n), |r| {
                    r.cell(|ui| {
                        ui.label(bold(plain(num(tracker::n(&e["position"])))).size(13.0).color(if n < 3 { GOLD } else { TEXT }));
                        if moved != 0.0 {
                            ui.label(plain(signed(moved)).size(10.5).color(if moved > 0.0 { WIN } else { LOSS })).on_hover_text(tx("Places moved since the board was last worked out"));
                        }
                    });
                    r.strong(name, TEXT);
                    r.cell(|ui| rank_cell(ui, config, rank, 26.0));
                    r.strong(num(tracker::n(&e["value"])), rank_tint(config, rank));
                    r.text(num(tracker::n(&p["level"])), MUTED);
                    r.text(num(g("matches")), TEXT);
                    r.text(format!("{} \u{2013} {}", num(g("wins")), num(g("losses"))), MUTED);
                    r.cell(|ui| metered(ui, format!("{:.0}%", g("wr")), g("wr") / 100.0, rate_colour(g("wr")), TEXT));
                    r.strong(format!("{:.2}", g("kd")), kd_colour(g("kd")));
                    r.text(format!("{:.0}%", g("hs")), TEXT);
                    r.text(format!("{:.1}", g("kpm")), TEXT);
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                {
                    look_up = p["platform"].as_str().map(|pl| (pl.to_string(), name.to_string()));
                }
            }
        });
        if let Some(at) = b["last_updated"].as_str() {
            ui.add_space(4.0);
            note(ui, tf!("Worked out by stats.cc {}.", tracker::ago(at)), FAINT);
        }
        if let Some((platform, name)) = look_up {
            self.tracker.viewing = Some((platform, tracker::clean_name(&name)));
            self.tracker.tab = Tab::Overview;
        }
    }

    /// The search box at the top of the page.
    pub(super) fn tracker_find(&mut self, ui: &mut egui::Ui) {
        {
            ui.horizontal(|ui| {
                let typed = ui.add(egui::TextEdit::singleline(&mut self.tracker.query).hint_text(tx("Search for a player: Ubisoft name, or the start of it")).desired_width(340.0).margin(egui::Margin::symmetric(10.0, 7.0)));
                let options: Vec<(usize, &str)> = PLATFORMS.iter().enumerate().map(|(i, (_, name))| (i, *name)).collect();
                pick(ui, &mut self.tracker.search_platform, &options);
                let name = tracker::clean_name(&self.tracker.query);
                let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                // stats.cc matches the start of a name; a letter or two would match half the game.
                if (btn_main(ui, "Search", name.len() >= 3).clicked() || enter) && name.len() >= 3 {
                    self.tracker.searched = Some((PLATFORMS[self.tracker.search_platform.min(2)].0.to_string(), name));
                }
            });
        }
    }

    /// The players the search found, above whatever else the page shows, until one is opened
    /// or the list is closed.
    pub(super) fn tracker_found(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>) {
        let Some((platform, name)) = self.tracker.searched.clone() else { return };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(bold(plain(tf!("Players whose name starts with \u{201C}{name}\u{201D}"))).size(14.0).color(TEXT));
            ui.label(rt("Open one, then press Claim profile if it is you.").size(11.5).color(FAINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = btn(ui, "Close").clicked());
        });
        ui.add_space(4.0);
        if close {
            self.tracker.searched = None;
            return;
        }
        let found = tracker::get(ctx, &format!("/search?platform={platform}&username={name}"));
        if !waiting(ui, &found) {
            ui.add_space(10.0);
            return;
        }
        let Some(list) = found.ready().and_then(Value::as_array) else { return };
        if list.is_empty() {
            note(ui, tf!("No player whose name starts with \u{201C}{name}\u{201D} on that platform."), MUTED);
            ui.add_space(10.0);
            return;
        }
        let mut look_up = None;
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let w = widths(ui.available_width(), &[2.4, 1.8, 0.9, 0.8, 1.0, 1.5, 0.7, 0.9]);
            header(ui, &w, &["Player", "Rank", "RP", "Matches", "Won \u{2013} lost", "Win rate", "K/D", "Headshots"], None);
            for (n, hit) in list.iter().enumerate() {
                let p = &hit["profile"];
                let Some(username) = p["username"].as_str() else { continue };
                // Whichever ranked queue the player has more points in.
                let solo = tracker::n(&p["ranked_solo_season_record"]["rank_points"]) > tracker::n(&p["ranked_season_record"]["rank_points"]);
                let (season, rec) = if solo { (&p["ranked_solo_season_record"], &p["ranked_solo_season_mode_record"]) } else { (&p["ranked_season_record"], &p["ranked_season_mode_record"]) };
                let g = |k: &str| tracker::n(&rec[k]);
                let rank = season["rank"].as_str().unwrap_or("");
                if row(ui, &w, 44.0, stripe(n), |r| {
                    r.cell(|ui| {
                        ui.label(bold(plain(username)).size(14.5).color(TEXT));
                        chip(ui, tf!("Level {}", num(tracker::n(&p["level"]))), ACCENT);
                        if p["is_cheating_banned"].as_bool() == Some(true) {
                            chip(ui, ts("Banned for cheating"), LOSS);
                        }
                    });
                    r.cell(|ui| rank_cell(ui, config, rank, 34.0));
                    r.strong(if rank.is_empty() { "\u{2013}".to_string() } else { num(tracker::n(&season["rank_points"])) }, rank_tint(config, rank));
                    if rec.is_object() {
                        r.text(num(g("matches")), TEXT);
                        r.text(format!("{} \u{2013} {}", num(g("wins")), num(g("losses"))), MUTED);
                        r.cell(|ui| metered(ui, format!("{:.0}%", g("wr")), g("wr") / 100.0, rate_colour(g("wr")), TEXT));
                        r.strong(format!("{:.2}", g("kd")), kd_colour(g("kd")));
                        r.text(format!("{:.0}%", g("hs")), TEXT);
                    }
                })
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                {
                    look_up = Some((p["platform"].as_str().unwrap_or(&platform).to_string(), tracker::clean_name(username)));
                }
            }
        });
        ui.add_space(10.0);
        if let Some(who) = look_up {
            self.tracker.viewing = Some(who);
            self.tracker.tab = Tab::Profile;
            self.tracker.open_match = None;
            self.tracker.searched = None;
        }
    }
}
