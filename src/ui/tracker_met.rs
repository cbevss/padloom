//! Who a player has met on the Tracker tab: everyone they shared three matches or more with
//! lately, on their team or against them, and a page for one of them.

use super::theme::{pal, primary_button, rt, segmented, ts, tx};
use super::tracker_look::*;
use super::tracker_match::match_row;
use super::tracker_nav::{trail, Place};
use super::tracker_page::{encounters_path, waiting, Part};
use super::tracker_peak::highest;
use super::tracker_people::portrait;
use super::tracker_spans::ended;
use super::tracker_sums::Listed;
use super::tracker_tables::{arrange, by_name, headings, Field};
use super::App;
use super::veil;
use crate::lang::meant;
use crate::model::Player;
use crate::tracker::{self, n, Answer};
use eframe::egui::{self, vec2, Align, FontId, Layout, Rect, Rounding, Sense};
use serde_json::{json, Value};

/// Puts the two lists of who was met, on the player's team and against it, together into one:
/// each person once, with how often on either side. Those met fewer than three times on a side
/// aren't in its list, so that figure is missing rather than nought.
fn together(team: &Value, enemy: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for (list, side) in [(team, "with"), (enemy, "against")] {
        for e in list.as_array().into_iter().flatten() {
            let id = &e["profile"]["id"];
            let at = out.iter().position(|o| o["profile"]["id"] == *id).unwrap_or_else(|| {
                out.push(json!({ "profile": e["profile"], "last": "", "rp": null, "rp_matches": 0.0 }));
                out.len() - 1
            });
            let o = &mut out[at];
            o[side] = e["count"].clone();
            // Stamps are written so that a later one sorts after an earlier one.
            if e["last_played_at"].as_str() > o["last"].as_str() {
                (o["last"], o["last_side"]) = (e["last_played_at"].clone(), json!(side));
            }
            if let Some(rp) = e["rank_points_delta"].as_f64() {
                o["rp"] = json!(n(&o["rp"]) + rp);
                o["rp_matches"] = json!(n(&o["rp_matches"]) + n(&e["rank_points_matches"]));
            }
        }
    }
    out
}

/// The figures of somebody's own season, in whichever ranked queue they have more points.
fn standing(profile: &Value) -> (&Value, &Value) {
    [("ranked_season_record", "ranked_season_mode_record"), ("ranked_solo_season_record", "ranked_solo_season_mode_record")].map(|(a, b)| (&profile[a], &profile[b])).into_iter().max_by(|a, b| n(&a.0["rank_points"]).total_cmp(&n(&b.0["rank_points"]))).unwrap_or((&Value::Null, &Value::Null))
}

/// Which of a player's matches somebody else was in too, and whether on the same team.
fn shared<'a>(list: &'a [Value], me: &str, other: &str, last: [Option<&str>; 2], noted: &[(String, bool)]) -> Vec<(&'a Value, bool)> {
    let opened = |m: &Value| -> Option<bool> {
        let detail = tracker::kept(&format!("/match/{}", m["id"].as_str()?))?;
        let team = |id: &str| detail["player_summaries"].as_array()?.iter().find(|p| p["profile_id"].as_str() == Some(id))?["team"].as_u64();
        Some(team(me)? == team(other)?)
    };
    list.iter().filter_map(|m| {
        let at = m["started_at"].as_str();
        let by_time = || [true, false].into_iter().zip(last).find(|(_, l)| l.is_some() && *l == at).map(|(with, _)| with);
        let by_note = || noted.iter().find(|(id, _)| m["id"].as_str() == Some(id.as_str())).map(|(_, with)| *with);
        opened(m).or_else(by_note).or_else(by_time).map(|with| (m, with))
    }).collect()
}

/// How many were won and lost together, and against one another, by the player's own outcomes.
fn tallies(of: &[(&Value, bool)]) -> [[usize; 2]; 2] {
    let count = |with: bool, outcome: &str| of.iter().filter(|(m, w)| *w == with && m["player_summary"]["outcome"].as_str() == Some(outcome)).count();
    [true, false].map(|with| [count(with, "win"), count(with, "loss")])
}

/// Both lists of who was met, or what became of asking for them.
fn met(ctx: &egui::Context, id: &str) -> Result<Vec<Value>, Answer> {
    let both = ["team", "enemy"].map(|kind| tracker::get(ctx, &encounters_path(id, kind)));
    match (both[0].ready(), both[1].ready()) {
        (Some(team), Some(enemy)) => Ok(together(team, enemy)),
        _ => Err(both.into_iter().max_by_key(|a| match a { Answer::Problem(_) => 2, Answer::Loading => 1, Answer::Ready(_) => 0 }).unwrap_or(Answer::Loading)),
    }
}

impl App {
    /// Everyone met, in a table that can be sorted and searched.
    pub(super) fn part_encounters(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player) {
        let id = who.id.as_str();
        ui.horizontal(|ui| {
            roomy(ui);
            segmented(ui, &mut self.tracker.encounters, &[(0, "All"), (1, "Played with"), (2, "Played against")]);
            let wide = (ui.available_width() - 8.0).clamp(120.0, 240.0);
            ui.add(egui::TextEdit::singleline(&mut self.tracker.here.met_query).hint_text(rt("Find a player").color(faint())).desired_width(wide).margin(egui::Margin::symmetric(10.0, 7.0)).char_limit(32));
        });
        ui.add_space(4.0);
        note(ui, "Up to 40 players on each side, met in three matches or more over the last 90 days.", faint());
        ui.add_space(8.0);
        let everyone = match met(ctx, id) {
            Ok(list) => list,
            Err(answer) => {
                waiting(ui, &answer);
                return ui.add_space(GAP);
            }
        };
        if everyone.is_empty() {
            note(ui, "Nobody has been in three of this player's matches lately.", muted());
            return ui.add_space(GAP);
        }
        let looked = self.tracker.here.met_query.trim().to_lowercase();
        let name = |e: &Value| e["profile"]["username"].as_str().unwrap_or("?").to_string();
        let side = ["", "with", "against"][self.tracker.encounters.min(2)];
        let mut rows: Vec<&Value> = everyone.iter().filter(|e| (side.is_empty() || e[side].is_number()) && name(e).to_lowercase().contains(&looked)).collect();
        if rows.is_empty() {
            note(ui, "Nobody by that name among them.", muted());
            return ui.add_space(GAP);
        }
        // Where the two last met is known when that match is one of the latest.
        let listed = tracker::kept(&super::tracker_sums::matches_path(id, &Default::default(), None));
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            use Side::{Left, Right};
            let room = ui.available_width();
            let some = f32::from(u8::from(room >= 700.0));
            let count = |k: &'static str| move |e: &Value| e[k].as_f64();
            let (with, against, rp) = (count("with"), count("against"), count("rp"));
            let all = |e: &Value| Some(n(&e["with"]) + n(&e["against"]));
            let own = |k: &'static str| move |e: &Value| standing(&e["profile"]).1[k].as_f64();
            let (kd, wr) = (own("kd"), own("wr"));
            let last = |e: &Value| e["last"].as_str().and_then(tracker::seconds_of).map(|at| at as f64);
            let fields = [
                Field { name: meant("Player", "Player name"), share: 2.4, side: Left, by: &|e| Some(by_name(&name(e))) },
                Field { name: "Matches", share: 0.85, side: Right, by: &all },
                Field { name: "With", share: 0.65, side: Right, by: &with },
                Field { name: "Against", share: 0.8, side: Right, by: &against },
                Field { name: "Rank points", share: 1.12 * some, side: Right, by: &rp },
                Field { name: "Their K/D", share: 0.9, side: Right, by: &kd },
                Field { name: "Their win rate", share: 1.3 * some, side: Right, by: &wr },
                Field { name: "Last met", share: 1.35, side: Left, by: &last },
            ];
            arrange(&mut rows, &fields, self.tracker.met);
            let w = cols(room, &fields.each_ref().map(|f| (f.name, f.share, f.side)));
            headings(ui, &w, &mut self.tracker.met);
            for e in rows {
                let Some(p) = tracker::player_of(&e["profile"]) else { continue };
                let (season, _) = standing(&e["profile"]);
                let response = row(ui, &w, 46.0, None, |r| {
                    r.cell(|ui| {
                        let (picture, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                        portrait(ui, picture, &Player { level: 0, ..p.clone() }, None);
                        let rank = season["rank"].as_str().unwrap_or("");
                        if rank.is_empty() {
                            // The names stay under one another.
                            ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                        } else {
                            rank_badge(ui, config, rank, 28.0);
                        }
                        ui.add(egui::Label::new(bold(plain(veil::called(&p))).size(14.0).color(ink())).truncate());
                    });
                    r.strong(num(n(&e["with"]) + n(&e["against"])), ink());
                    for side in ["with", "against"] {
                        r.maybe(e[side].as_f64(), num, |_| ink());
                    }
                    r.maybe(e["rp"].as_f64(), signed, way_colour);
                    r.maybe(kd(e), |v| format!("{v:.2}"), kd_colour);
                    r.maybe(wr(e), |v| format!("{v:.0}%"), |_| ink());
                    r.cell(|ui| {
                        let map = listed.as_deref().and_then(Value::as_array).into_iter().flatten().find(|m| m["started_at"].is_string() && m["started_at"] == e["last"]).map(|m| tracker::name(config, "maps", m["map"].as_str().unwrap_or("")));
                        let ago = tracker::ago(e["last"].as_str().unwrap_or(""));
                        ui.add(egui::Label::new(plain(map.map_or(ago.clone(), |map| format!("{ago}, {map}"))).size(13.0).color(muted())).truncate());
                    });
                });
                let mut told = tf!("{} matches", num(n(&e["with"]) + n(&e["against"])));
                if let Some(rp) = e["rp"].as_f64() {
                    told.push_str(&format!("\n{}", tf!("{} rank points over {} of them", signed(rp), num(n(&e["rp_matches"])))));
                }
                if e["with"].is_null() || e["against"].is_null() {
                    told.push_str(&format!("\n{}", ts("A dash is fewer than three matches on that side.")));
                }
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(told).clicked() {
                    self.tracker.next = Some(Place::Encounter { who: who.clone(), with: p });
                }
            }
        });
        ui.add_space(GAP);
    }

    /// One person a player has met: how often on either side, and the matches both were in that
    /// are known here.
    pub(super) fn tracker_encounter(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player, with: &Player) {
        let part = |part| Place::Profile { who: who.clone(), part };
        let answer = met(ctx, &who.id);
        let e = answer.as_ref().ok().and_then(|l| l.iter().find(|e| tracker::player_of(&e["profile"]).is_some_and(|p| p.is(with)))).cloned();
        let with = &e.as_ref().and_then(|e| tracker::player_of(&e["profile"])).unwrap_or_else(|| with.clone());
        if let Some(to) = trail(ui, &[(veil::called(who), Some(part(Part::Home))), (ts("Encounters"), Some(part(Part::Encounters))), (veil::called(with), None)]) {
            self.tracker.next = Some(to);
        }
        ui.add_space(10.0);
        let Some(e) = e else {
            match &answer {
                Err(answer) => {
                    waiting(ui, answer);
                }
                Ok(_) => {
                    note(ui, "The two haven't shared three matches lately, so stats.cc has nothing on them together.", muted());
                    ui.add_space(6.0);
                    if ui.add(super::theme::ghost_button("Open their profile")).clicked() {
                        self.tracker.next = Some(Place::page_of(with.clone()));
                    }
                }
            }
            return ui.add_space(GAP);
        };

        let (season, record) = standing(&e["profile"]);
        let rank = season["rank"].as_str().unwrap_or("");
        let here = crate::board::known::shared(&who.id, &with.id);
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (picture, _) = ui.allocate_exact_size(vec2(72.0, 76.0), Sense::hover());
                portrait(ui, Rect::from_min_size(picture.min, vec2(72.0, 72.0)), with, Some(if rank.is_empty() { line() } else { rank_tint(config, rank) }));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add_space(8.0);
                    if linked(ui, din(plain(veil::called(with))).size(25.0), ink()).on_hover_text(tx("Open their profile")).clicked() {
                        self.tracker.next = Some(Place::page_of(with.clone()));
                    }
                    ui.horizontal(|ui| {
                        ui.set_min_height(26.0);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(plain(tracker::name(config, "platforms", &with.platform)).size(13.0).color(muted()));
                        if !rank.is_empty() {
                            rank_badge(ui, config, rank, 24.0);
                            ui.label(plain(rank_name(config, rank)).size(13.0).color(ink()));
                            ui.label(plain(points_text(n(&season["rank_points"]))).size(13.0).color(muted()));
                        }
                        // Their best of all seasons, where their own page has been open already.
                        if let Some(high) = tracker::kept(&tracker::path_of(with)).and_then(|p| highest(config, &p)) {
                            ui.add_space(6.0);
                            ui.label(rt("Highest").size(12.5).color(muted()));
                            high.badge(ui, 24.0);
                        }
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    roomy(ui);
                    if ui.add(primary_button("Compare")).on_hover_text(tx("Both of them side by side")).clicked() {
                        self.tracker.next = Some(Place::Versus(who.clone(), with.clone()));
                    }
                    if ui.add(super::theme::ghost_button("Open their profile")).clicked() {
                        self.tracker.next = Some(Place::page_of(with.clone()));
                    }
                });
            });
            ui.add_space(14.0);
            let dash = || "\u{2013}".to_string();
            let few = |v: &Value| if v.is_number() { String::new() } else { ts("fewer than three") };
            stats(ui, 6, &[
                ("On the same team", e["with"].as_f64().map_or_else(dash, num), few(&e["with"]), ink()),
                ("Against each other", e["against"].as_f64().map_or_else(dash, num), few(&e["against"]), ink()),
                ("Rank points", e["rp"].as_f64().map_or_else(dash, signed), if e["rp"].is_number() { tf!("over {} of them", num(n(&e["rp_matches"]))) } else { String::new() }, e["rp"].as_f64().map_or_else(ink, way_colour)),
                ("Their K/D", record["kd"].as_f64().map_or_else(dash, |v| format!("{v:.2}")), ts("this season"), record["kd"].as_f64().map_or_else(ink, kd_colour)),
                ("Their win rate", record["wr"].as_f64().map_or_else(dash, |v| format!("{v:.0}%")), ts("this season"), ink()),
                ("Last met", tracker::ago(e["last"].as_str().unwrap_or("")), String::new(), ink()),
            ]);
            // What went on between the two is only known of the matches played on this PC.
            if let Some([yours, theirs, did, took]) = here.duel.filter(|d| *d != [0; 4]) {
                ui.add_space(12.0);
                let which = |a: u32, b: u32| if a > b { win() } else if a < b { loss() } else { ink() };
                let of = |v: u32| num(f64::from(v));
                stats(ui, 6, &[
                    ("Your kills of them", of(yours), String::new(), which(yours, theirs)),
                    ("Their kills of you", of(theirs), String::new(), which(theirs, yours)),
                    ("Damage you did to them", of(did), String::new(), which(did, took)),
                    ("Damage they did to you", of(took), String::new(), which(took, did)),
                ]);
                ui.add_space(4.0);
                note(ui, "Between you two, in the matches Padloom followed on this PC.", muted());
            }
        });
        ui.add_space(GAP);

        // The matches both were in, as far as they are known without asking about each.
        let listed = Listed::ask(ctx, &who.id, &Default::default(), self.tracker.here.older);
        let last = |side: &str| (e["last_side"].as_str() == Some(side)).then(|| e["last"].as_str()).flatten();
        let list = shared(&listed.list, &who.id, &with.id, [last("with"), last("against")], &here.matches);
        let [[won, lost], [beat, lost_to]] = tallies(&list);
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            head(ui, "Matches both were in", Some(tf!("{} found", list.len())));
            if !list.is_empty() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 26.0;
                    for (label, [won, lost]) in [("Together", [won, lost]), ("Against each other", [beat, lost_to])] {
                        record_of(ui, label, won, lost);
                    }
                });
                ui.add_space(10.0);
            }
            for (m, with) in &list {
                ui.horizontal(|ui| {
                    let (mark, response) = ui.allocate_exact_size(vec2(26.0, 62.0), Sense::hover());
                    let colour = if *with { win() } else { loss() };
                    ui.painter().rect_filled(Rect::from_center_size(mark.center(), vec2(22.0, 22.0)), Rounding::same(6.0), pal().inset);
                    ui.painter().text(mark.center(), egui::Align2::CENTER_CENTER, if *with { "+" } else { "\u{2013}" }, FontId::proportional(15.0), colour);
                    response.on_hover_text(tx(if *with { "On the same team" } else { "Against each other" }));
                    if match_row(ui, config, m).clicked() {
                        self.tracker.next = m["id"].as_str().map(|id| Place::Match { who: who.clone(), id: id.to_string() });
                    }
                });
                ui.add_space(6.0);
            }
            let from = listed.list.last().map(|m| tracker::day_words(&tracker::local_day(ended(m))).1);
            let said = from.map_or_else(|| ts("stats.cc doesn't say which matches they were."), |from| tf!("stats.cc counts them without saying which they were. These are the ones Padloom could tell among the matches since {}: the last one, and any that was opened here.", from));
            note(ui, said, faint());
            ui.add_space(6.0);
            older(ui, &listed, &mut self.tracker.here.older);
        });
        ui.add_space(GAP);
    }
}

/// Won and lost under what they were, with a bar between the two.
fn record_of(ui: &mut egui::Ui, label: &str, won: usize, lost: usize) {
    ui.vertical(|ui| {
        ui.set_width(170.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(rt(label).size(12.0).color(muted()));
        ui.horizontal(|ui| {
            ui.label(din(plain(tf!("{} won", won))).size(17.0).color(if won > 0 { win() } else { muted() }));
            ui.label(din(plain(tf!("{} lost", lost))).size(17.0).color(if lost > 0 { loss() } else { muted() }));
        });
        split_bar(ui, 170.0, 5.0, &[(won as f64, win()), (lost as f64, loss())]);
    });
}

/// The way to older matches, or what is keeping them.
pub(super) fn older(ui: &mut egui::Ui, listed: &Listed, pages: &mut usize) {
    match &listed.asking {
        Some(answer) => {
            waiting(ui, answer);
        }
        None if listed.whole => {}
        None => {
            if ui.add(super::theme::ghost_button("Load older matches")).on_hover_text(tx("Asks stats.cc for 20 more")).clicked() {
                *pages += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn met(id: &str, count: u32, last: &str, rp: Option<f64>) -> Value {
        json!({ "count": count, "last_played_at": last, "rank_points_delta": rp, "rank_points_matches": 2, "profile": { "id": id, "username": id } })
    }

    fn game(id: &str, started: &str, outcome: &str) -> Value {
        json!({ "id": id, "started_at": started, "player_summary": { "outcome": outcome } })
    }

    #[test]
    fn someone_met_on_both_sides_is_one_person() {
        let team = json!([met("birch", 9, "2026-12-20T10:00:00Z", Some(40.0)), met("rowan", 4, "2026-12-01T10:00:00Z", None)]);
        let enemy = json!([met("birch", 3, "2026-12-22T10:00:00Z", Some(-15.0)), met("vesper", 5, "2026-12-03T10:00:00Z", None)]);
        let all = together(&team, &enemy);
        assert_eq!(all.len(), 3);
        let of = |id: &str| all.iter().find(|e| e["profile"]["id"] == *id).unwrap();
        let birch = of("birch");
        assert_eq!((n(&birch["with"]), n(&birch["against"]), n(&birch["rp"]), n(&birch["rp_matches"])), (9.0, 3.0, 25.0, 4.0));
        assert_eq!((birch["last"].as_str(), birch["last_side"].as_str()), (Some("2026-12-22T10:00:00Z"), Some("against")));
        // Fewer than three on a side isn't told, which is not none.
        assert!(of("rowan")["against"].is_null() && of("vesper")["with"].is_null() && of("rowan")["rp"].is_null());
    }

    #[test]
    fn shared_matches_are_told_apart_by_side() {
        let list = [game("e1", "2026-12-22T10:00:00Z", "win"), game("e2", "2026-12-21T10:00:00Z", "loss"), game("e3", "2026-12-20T10:00:00Z", "win"), game("e4", "2026-12-19T10:00:00Z", "loss")];
        // One was opened, one is noted, and one is when they last met.
        tracker::pretend("/match/e2", json!({ "player_summaries": [{ "profile_id": "me", "team": 0 }, { "profile_id": "birch", "team": 1 }] }));
        let found = shared(&list, "me", "birch", [Some("2026-12-22T10:00:00Z"), None], &[("e3".into(), true)]);
        assert_eq!(found.iter().map(|(m, with)| (m["id"].as_str().unwrap(), *with)).collect::<Vec<_>>(), [("e1", true), ("e2", false), ("e3", true)]);
        assert_eq!(tallies(&found), [[2, 0], [0, 1]]);
        // Someone who was in none of them shares none.
        assert!(shared(&list, "me", "rowan", [None, None], &[]).is_empty());
    }
}
