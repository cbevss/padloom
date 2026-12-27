//! Finished matches on the Tracker tab: one in a list, a list of them under the days they were
//! played on, and a page for one of them with both teams and every round.

use super::theme::{display, lerp_color, pal, rt, semibold, ts, tx};
use super::tracker_charts::{gained, points_said, score_of, session_of};
use super::tracker_look::*;
use super::tracker_nav::{trail, Place};
use super::tracker_page::{mode_label, playlist_name, waiting, Part};
use super::tracker_people::portrait;
use super::tracker_spans::{date_of, day_at, days, ended, now, Went};
use super::App;
use super::veil;
use crate::lang::meant;
use crate::model::Player;
use crate::tracker::{self, n};
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

/// A player's part in a match, as tags: an ace, several kills in a round and how often, a clutch.
fn feats(me: &Value) -> Vec<(String, Color32)> {
    let g = |k: &str| n(&me[k]);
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

/// "Ranked Flex / Bomb" for a match.
fn mode_words(config: Option<&Value>, m: &Value) -> String {
    let (name, kind) = mode_label(config, m["mode"].as_str().unwrap_or(""));
    let name = m["playlist"].as_str().map_or(name, |s| playlist_name(config, s));
    if kind.is_empty() { name } else { format!("{name} / {kind}") }
}

/// When a match began, by the clock here, and how long it took.
fn when_words(m: &Value) -> String {
    let (from, to) = (m["started_at"].as_str().unwrap_or(""), m["ended_at"].as_str().unwrap_or(""));
    let begun = tracker::seconds_of(from).map(tracker::local_time).unwrap_or_default();
    [begun, tracker::length(from, to)].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ")
}

/// One match in a list, whichever page it is on: with an edge in the colour of how it went, the
/// map, the score and what stood out, the rank it left the player at, and their own figures.
pub(super) fn match_row(ui: &mut egui::Ui, config: Option<&Value>, m: &Value) -> egui::Response {
    let me = &m["player_summary"];
    let g = |k: &str| n(&me[k]);
    let outcome = me["outcome"].as_str().unwrap_or("");
    let tint = outcome_colour(outcome);
    let (kills, deaths) = (g("kills"), g("deaths"));
    let kd = tracker::ratio(kills, deaths);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let p = ui.painter().with_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
    edged(&p, rect, 9.0, tint, response.hovered());
    ring_focus(ui, &response, rect, 9.0);

    let across = |share: f32| rect.left() + rect.width() * share;
    let wide = rect.width() >= 620.0;
    // Which mode, which map and when.
    let area = Rect::from_min_max(pos2(rect.left() + 18.0, rect.top()), pos2(across(if wide { 0.38 } else { 0.42 }), rect.bottom()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
    c.set_clip_rect(area.intersect(ui.clip_rect()));
    c.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(bold(plain(tracker::name(config, "maps", m["map"].as_str().unwrap_or("")))).size(15.0).color(ink()));
            if !matches!(outcome, "win" | "loss") {
                ui.add(egui::Label::new(plain(tracker::name(config, "profile_match_outcomes", outcome)).size(12.0).color(muted())).truncate());
            }
        });
        ui.add(egui::Label::new(plain(format!("{}   {}", when_words(m), mode_words(config, m))).size(12.0).color(muted())).truncate());
    });

    // The score, and under it what stood out.
    let mid = across(if wide { 0.49 } else { 0.55 });
    let tags = feats(me);
    let y = rect.center().y - if tags.is_empty() { 0.0 } else { 11.0 };
    p.text(pos2(mid, y), Align2::CENTER_CENTER, score_of(m), FontId::new(20.0, display()), if matches!(outcome, "win" | "loss") { legible(tint) } else { muted() });
    if !tags.is_empty() {
        let laid: Vec<_> = tags.into_iter().map(|(text, colour)| (p.layout_no_wrap(text, FontId::new(11.5, semibold()), colour), colour)).collect();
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
        let badge = Rect::from_center_size(pos2(across(0.645), rect.center().y), vec2(40.0, 40.0));
        paint_rank(ui, badge, s["rank"].as_str().unwrap_or(""), Color32::WHITE);
        let points = p.text(badge.right_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, if no_ranks() { String::new() } else { num(n(&s["rank_points"])) }, FontId::new(17.0, display()), ink());
        if let Some(rp) = gained(s).filter(|rp| *rp != 0.0) {
            let text = p.layout_no_wrap(signed(rp), FontId::new(13.0, semibold()), way_colour(rp));
            let r = Rect::from_min_size(pos2(points.right() + 7.0, rect.center().y - text.size().y / 2.0 - 2.0), text.size() + vec2(12.0, 4.0));
            p.rect_filled(r, Rounding::same(6.0), way_colour(rp).gamma_multiply(0.14));
            p.galley(r.min + vec2(6.0, 2.0), text, way_colour(rp));
        }
    }

    // Their own figures, and the way in.
    let right = rect.right() - 40.0;
    p.text(pos2(right, rect.center().y - 9.0), Align2::RIGHT_CENTER, format!("{} / {} / {}", num(kills), num(deaths), num(g("assists"))), FontId::new(17.0, display()), ink());
    p.text(pos2(right, rect.center().y + 11.0), Align2::RIGHT_CENTER, format!("{kd:.2} K/D"), FontId::proportional(12.0), kd_colour(kd));
    chevron(&p, pos2(rect.right() - 20.0, rect.center().y), false, muted());
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tf!("{}. Click for both teams and every round", tracker::ago(m["ended_at"].as_str().unwrap_or(""))))
}

/// Which side a team was on in a round, from what its players' operators are for.
fn side_of_team(config: Option<&Value>, round: &Value, team: &[&str]) -> Option<&'static str> {
    let sides: Vec<&str> = round["player_summaries"].as_array().into_iter().flatten().filter(|p| p["profile_id"].as_str().is_some_and(|id| team.contains(&id))).filter_map(|p| config?["operators"][p["operator"].as_str()?]["side"].as_str()).collect();
    let count = |side: &str| sides.iter().filter(|s| **s == side).count();
    match count("attacker").cmp(&count("defender")) {
        std::cmp::Ordering::Greater => Some("attacker"),
        std::cmp::Ordering::Less => Some("defender"),
        std::cmp::Ordering::Equal => None,
    }
}

/// The score after each round, for the two teams.
fn running(rounds: &[Value]) -> Vec<[u64; 2]> {
    let mut sum = [0, 0];
    rounds.iter().map(|r| {
        if let Some(won) = r["winner_team"].as_u64().filter(|t| *t < 2) {
            sum[won as usize] += 1;
        }
        sum
    }).collect()
}

/// The rank so many points are, among those a season has.
pub(super) fn rank_at<'a>(config: Option<&'a Value>, season: &str, points: f64) -> Option<&'a str> {
    let config = config?;
    config["seasons"][season]["ranks"].as_array()?.iter().filter_map(Value::as_str).find(|r| {
        let of = &config["ranks"][*r];
        of["min_points"].as_f64().zip(of["max_points"].as_f64()).is_some_and(|(lo, hi)| (lo..=hi).contains(&points))
    })
}

/// The season a match was played in, by its date.
fn season_at(config: Option<&Value>, at: i64) -> Option<String> {
    let when = |v: &Value| v.as_str().and_then(tracker::seconds_of);
    config?["seasons"].as_object()?.iter().find(|(_, s)| when(&s["started_at"]).is_some_and(|from| from <= at) && when(&s["ended_at"]).is_none_or(|to| at < to)).map(|(slug, _)| slug.clone())
}

impl App {
    /// Matches, newest first, each day of them under its own date with how it went.
    pub(super) fn match_days(&mut self, ui: &mut egui::Ui, config: Option<&Value>, who: &Player, list: &[&Value]) {
        let offset = tracker::clock_offset();
        let today = day_at(now(), offset);
        let ends: Vec<i64> = list.iter().map(|m| ended(m)).collect();
        for (day, of) in days(&ends, offset) {
            let group = &list[of];
            let w = Went::of(group.iter().copied());
            let (weekday, date) = tracker::day_words(&date_of(day));
            let weekday = if day == today { ts("Today") } else if day == today - 1 { ts("Yesterday") } else { weekday };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(din(plain(weekday)).size(18.0).color(ink()));
                ui.label(plain(date).size(13.0).color(muted()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (said, rp, queue) in points_said(config, group).into_iter().filter(|p| p.1 != 0.0) {
                        chip(ui, said, way_colour(rp)).on_hover_text(queue);
                    }
                    if w.lost > 0.0 {
                        ui.label(bold(plain(tf!("{} lost", num(w.lost)))).size(13.0).color(loss()));
                    }
                    if w.won > 0.0 {
                        ui.label(bold(plain(tf!("{} won", num(w.won)))).size(13.0).color(win()));
                    }
                    ui.label(plain(tf!("{} matches", num(w.matches))).size(13.0).color(muted()));
                    // A hairline from the day to its tally.
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().max(0.0), 18.0), Sense::hover());
                    if r.width() > 20.0 {
                        ui.painter().hline(r.shrink2(vec2(8.0, 0.0)).x_range(), r.center().y, Stroke::new(1.0_f32, line()));
                    }
                });
            });
            ui.add_space(6.0);
            for m in group {
                if match_row(ui, config, m).clicked() {
                    self.tracker.next = m["id"].as_str().map(|id| Place::Match { who: who.clone(), id: id.to_string() });
                }
                ui.add_space(6.0);
            }
            ui.add_space(10.0);
        }
    }

    /// The page of one finished match: how it went and what it did to the player's rank, both
    /// teams, the player's own report, and every round with how it ended.
    pub(super) fn tracker_match(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player, me: bool, match_id: &str) {
        let answer = tracker::get(ctx, &format!("/match/{match_id}"));
        let m = answer.ready();
        let day = m.map(ended).filter(|at| *at > 0).map(|at| tracker::day_words(&tracker::local_day(at)).1);
        let map = m.map(|m| tracker::name(config, "maps", m["map"].as_str().unwrap_or("")));
        let part = |part| Place::Profile { who: who.clone(), part };
        let here = map.as_ref().zip(day).map_or_else(|| ts("Match"), |(map, day)| format!("{map}, {day}"));
        if let Some(to) = trail(ui, &[(veil::called(who), Some(part(Part::Home))), (ts("Matches"), Some(part(Part::Matches))), (here, None)]) {
            self.tracker.next = Some(to);
        }
        ui.add_space(10.0);
        if !waiting(ui, &answer) {
            ui.add_space(GAP);
            return;
        }
        let Some(m) = m else { return };
        let team = Teams { you: me, ..Teams::of(m, &who.id) };
        self.match_head(ui, config, who, m, &team);
        self.match_teams(ui, config, who, m, &team);
        if let Some(mine) = team.mine {
            report(ui, who, me, mine);
        }
        self.match_rounds(ui, config, who, m, &team);
    }

    /// Where it was played, the score between the teams, when, and the rank before and after.
    fn match_head(&mut self, ui: &mut egui::Ui, config: Option<&Value>, who: &Player, m: &Value, team: &Teams) {
        let outcome = team.mine.and_then(|p| p["outcome"].as_str()).unwrap_or("");
        let tint = outcome_colour(outcome);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 122.0), Sense::hover());
        edged(ui.painter(), rect, 10.0, tint, false);
        let third = |i: f32, of: f32| Rect::from_min_max(pos2(rect.left() + 20.0 + (rect.width() - 40.0) * i, rect.top() + 14.0), pos2(rect.left() + 20.0 + (rect.width() - 40.0) * (i + of), rect.bottom() - 10.0));
        let child = |ui: &mut egui::Ui, r: Rect, layout: Layout| {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout));
            c.set_clip_rect(r.expand(3.0).intersect(ui.clip_rect()));
            c.spacing_mut().item_spacing.y = 4.0;
            c
        };

        let mut l = child(ui, third(0.0, 0.34), Layout::top_down(Align::Min));
        let slug = m["map"].as_str().unwrap_or("");
        if linked(&mut l, din(plain(tracker::name(config, "maps", slug))).size(24.0), ink()).on_hover_text(tx("How it goes on this map")).clicked() {
            self.tracker.next = Some(Place::Map { who: who.clone(), slug: slug.to_string() });
        }
        l.add(egui::Label::new(plain(mode_words(config, m)).size(13.0).color(muted())).truncate());
        let centre = m["datacenter"].as_str().map(|d| tracker::name(config, "datacenters", d)).unwrap_or_default();
        if !centre.is_empty() {
            l.add(egui::Label::new(plain(tf!("Played on {}", centre)).size(12.5).color(faint())).truncate());
        }

        let middle = third(0.34, 0.24);
        let p = ui.painter();
        let score = |t: usize| num(n(&m["scores"][t]));
        p.text(middle.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, format!("{} \u{2013} {}", score(team.own), score(1 - team.own)), FontId::new(40.0, display()), ink());
        let said = if outcome.is_empty() { tracker::name(config, "end_game_reasons", m["end_reason"].as_str().unwrap_or("")) } else { tracker::name(config, "profile_match_outcomes", outcome) };
        p.text(middle.center() + vec2(0.0, 24.0), Align2::CENTER_CENTER, said, FontId::new(15.0, display()), if tint == faint() { muted() } else { legible(tint) });

        let mut r = child(ui, third(0.60, 0.40), Layout::top_down(Align::Max));
        let (weekday, date) = tracker::day_words(&tracker::local_day(ended(m)));
        r.add(egui::Label::new(plain(format!("{weekday}, {date}   {}", when_words(m))).size(13.0).color(ink())).truncate());
        // The rank before is the one after less what the match gave.
        if let Some(s) = team.profile(&who.id).and_then(session_of) {
            let (after, points) = (s["rank"].as_str().unwrap_or(""), n(&s["rank_points"]));
            let before = gained(s).and_then(|rp| Some((rank_at(config, &season_at(config, ended(m))?, points - rp)?, points - rp, rp)));
            r.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.set_height(44.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                let mut stand = |rank: &str, points: f64| {
                    two_lines(ui, plain(rank_name(config, rank)).size(12.5).color(ink()), fig(plain(points_text(points))).size(13.5).color(muted()));
                    rank_badge(ui, config, rank, 36.0);
                };
                stand(after, points);
                if let Some((rank, was, rp)) = before {
                    let (at, _) = ui.allocate_exact_size(vec2(52.0, 30.0), Sense::hover());
                    ui.painter().text(at.center() - vec2(0.0, 5.0), Align2::CENTER_CENTER, signed(rp), FontId::new(14.0, semibold()), way_colour(rp));
                    let y = at.center().y + 8.0;
                    ui.painter().arrow(pos2(at.left() + 10.0, y), vec2(at.width() - 20.0, 0.0), Stroke::new(1.3_f32, faint()));
                    if rect.width() >= 900.0 {
                        two_lines(ui, plain(rank_name(config, rank)).size(12.5).color(muted()), fig(plain(points_text(was))).size(13.5).color(faint()));
                    }
                    rank_badge(ui, config, rank, 36.0);
                }
            });
        }
        let id = m["id"].as_str().unwrap_or("");
        r.horizontal(|ui| {
            if !veil::hides(|h| h.match_id) && quiet(ui, "Copy match ID").on_hover_text(plain(id)).clicked() {
                ui.output_mut(|o| o.copied_text = id.to_string());
            }
        });
        ui.add_space(GAP);
    }

    /// Both teams, the player's own first, each player the way to their page.
    fn match_teams(&mut self, ui: &mut egui::Ui, config: Option<&Value>, who: &Player, m: &Value, team: &Teams) {
        // The most kills in the match, whichever team.
        let best = team.players.iter().max_by(|a, b| n(&a["kills"]).total_cmp(&n(&b["kills"]))).and_then(|p| p["profile_id"].as_str());
        let most = team.players.iter().map(|p| n(&p["kills"])).fold(1.0, f64::max);
        let parties = parties(m);
        for (i, t) in [team.own, 1 - team.own].into_iter().enumerate() {
            let tint = if i == 0 { win() } else { loss() };
            panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 10.0, bottom: 8.0 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(din(plain(num(n(&m["scores"][t])))).size(22.0).color(ink()));
                    ui.label(din(rt(team.names()[i])).size(16.0).color(if team.mine.is_some() { tint } else { ink() }));
                });
                ui.add_space(4.0);
                let (some, all) = (f32::from(u8::from(ui.available_width() >= 860.0)), f32::from(u8::from(ui.available_width() >= 1060.0)));
                use Side::{Left, Right};
                let w = cols(ui.available_width(), &[(meant("Player", "Player name"), 2.7, Left), ("Rank", 1.45, Left), ("Rank points", 1.15, Left), ("Kills", 1.0, Left), ("D", 0.45, Right), ("A", 0.45, Right), ("K/D", 0.65, Right), ("Headshots", 0.95, Right), ("First kills / deaths", 1.35 * some, Right), ("Trades", 0.7 * some, Right), ("Operators", 1.75 * all, Left)]);
                header(ui, &w, None, |_| false);
                let mut players: Vec<&Value> = team.players.iter().filter(|p| p["team"].as_u64() == Some(t as u64)).collect();
                players.sort_by(|a, b| n(&b["kills"]).total_cmp(&n(&a["kills"])));
                for p in players {
                    let pid = p["profile_id"].as_str().unwrap_or("");
                    let prof = team.profile(pid);
                    let mine = pid == who.id;
                    let session = prof.and_then(session_of);
                    let (k, d) = (n(&p["kills"]), n(&p["deaths"]));
                    let response = row(ui, &w, 38.0, mine.then(|| accent().gamma_multiply(0.14)), |r| {
                        r.cell(|ui| {
                            let (picture, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                            portrait(ui, picture, &team.player(pid), None);
                            ui.add(egui::Label::new(bold(plain(veil::called(&team.player(pid)))).size(13.5).color(ink())).truncate());
                            if let Some(level) = prof.map(|q| n(&q["level"])).filter(|l| *l > 0.0) {
                                ui.label(fig(plain(num(level))).size(13.0).color(faint())).on_hover_text(tx(meant("Level", "Player level")));
                            }
                            if let Some(party) = parties.iter().position(|of| of.contains(&pid)).filter(|_| !veil::hides(|h| h.party)) {
                                party_mark(ui, party, &parties[party].iter().map(|id| veil::called(&team.player(id))).collect::<Vec<_>>());
                            }
                            // Where the name leaves no room for it, the gold bar says so.
                            if best == Some(pid) && ui.available_width() >= 90.0 {
                                chip(ui, ts("Most kills"), gold());
                            }
                        });
                        r.cell(|ui| rank_cell(ui, config, session.and_then(|s| s["rank"].as_str()).unwrap_or(""), 28.0));
                        r.cell(|ui| {
                            if let Some(s) = session {
                                ui.label(fig(plain(if no_ranks() { "\u{2013}".into() } else { num(n(&s["rank_points"])) })).size(15.0).color(ink()));
                                if let Some(delta) = gained(s).filter(|d| *d != 0.0) {
                                    ui.label(fig(plain(signed(delta))).size(14.0).color(way_colour(delta)));
                                }
                            } else {
                                ui.label(plain("\u{2013}").color(faint()));
                            }
                        });
                        r.cell(|ui| metered(ui, num(k), k / most, if best == Some(pid) { gold() } else { tint }));
                        r.text(num(d), ink());
                        r.text(num(n(&p["assists"])), ink());
                        r.strong(format!("{:.2}", tracker::ratio(k, d)), kd_colour(tracker::ratio(k, d)));
                        r.maybe((k > 0.0).then(|| tracker::share(n(&p["headshots"]), k)), |v| format!("{v:.0}%"), |_| ink());
                        r.text(format!("{} / {}", num(n(&p["opening_kills"])), num(n(&p["opening_deaths"]))), ink());
                        r.text(num(n(&p["trades"])), ink());
                        r.cell(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            for (slug, rounds) in played_by(m, pid).into_iter().take(6) {
                                operator_icon(ui, slug, 24.0, tracker::colour(config, "operators", slug).map_or_else(muted, rgb)).on_hover_text(format!("{}, {}", tracker::name(config, "operators", slug), tf!("{} rounds", rounds)));
                            }
                        });
                    });
                    if let Some(to) = prof.filter(|_| !mine).and_then(tracker::player_of) {
                        if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Look this player up")).clicked() {
                            self.tracker.next = Some(Place::page_of(to));
                        }
                    }
                }
            });
            ui.add_space(GAP);
        }
    }

    /// Every round: the side, how it ended, the score after it, who was played and what the
    /// player did in it. Pressed, it lists who killed whom.
    fn match_rounds(&mut self, ui: &mut egui::Ui, config: Option<&Value>, who: &Player, m: &Value, team: &Teams) {
        let Some(rounds) = m["rounds"].as_array().filter(|r| !r.is_empty()) else { return };
        let sums = running(rounds);
        let ids = [team.ids(team.own), team.ids(1 - team.own)];
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 12.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.vertical(|ui| head(ui, "Rounds", None));
            });
            use Side::{Left, Right};
            let some = f32::from(u8::from(ui.available_width() >= 760.0));
            // Someone who wasn't in the match has no team in it, and no figures.
            let there = f32::from(u8::from(team.mine.is_some()));
            let names = team.names();
            let w = cols(ui.available_width(), &[("Round", 0.5, Right), ("Side", 0.8, Left), ("How it ended", 2.1, Left), ("Score", 0.75, Right), (names[0], 1.65 * some, Left), (names[1], 1.65 * some, Left), ("Played as", 1.4 * there, Left), ("", 0.25, Right)]);
            header(ui, &w, None, |_| false);
            for (i, round) in rounds.iter().enumerate() {
                let won = round["winner_team"].as_u64().map(|t| t as usize == team.own);
                let tint = won.map_or_else(faint, |won| if won { win() } else { loss() });
                let own = round["player_summaries"].as_array().into_iter().flatten().find(|p| p["profile_id"].as_str() == Some(who.id.as_str()));
                let open = self.tracker.here.round == Some(i);
                let at = ui.cursor().min;
                let response = row(ui, &w, 42.0, open.then(|| ink().gamma_multiply(0.05)), |r| {
                    r.text((i + 1).to_string(), muted());
                    r.cell(|ui| {
                        let side = side_of_team(config, round, &ids[0]);
                        ui.label(match side { Some("attacker") => rt("Attack"), Some(_) => rt("Defence"), None => plain("\u{2013}") }.size(13.0).color(ink()));
                    });
                    r.cell(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if let Some(won) = won {
                            ui.label(bold(rt(if won { meant("Won", "A round that was won") } else { meant("Lost", "A round that was lost") })).size(13.0).color(tint));
                        }
                        ui.add(egui::Label::new(plain(tracker::name(config, "round_end_reasons", round["end_reason"].as_str().unwrap_or(""))).size(13.0).color(muted())).truncate());
                    });
                    r.strong(format!("{} \u{2013} {}", sums[i][team.own], sums[i][1 - team.own]), ink());
                    for ids in &ids {
                        r.cell(|ui| faces(ui, config, round, ids));
                    }
                    r.cell(|ui| match own {
                        Some(p) if p["operator"].is_string() => {
                            let slug = p["operator"].as_str().unwrap_or("");
                            operator_icon(ui, slug, 28.0, tracker::colour(config, "operators", slug).map_or_else(muted, rgb));
                            ui.label(fig(plain(format!("{} K  {} D", num(n(&p["kills"])), num(n(&p["deaths"]))))).size(14.0).color(ink()));
                        }
                        _ => {
                            ui.label(rt("Not there").size(12.5).color(faint()));
                        }
                    });
                    r.cell(|ui| {
                        let (c, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                        chevron(ui.painter(), c.center(), open, muted());
                    });
                });
                ui.painter().rect_filled(Rect::from_min_size(at + vec2(0.0, 7.0), vec2(3.0, 28.0)), Rounding::same(1.5), tint);
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tracker.here.round = (!open).then_some(i);
                }
                if open {
                    feed(ui, config, round, team, &who.id);
                }
            }
        });
        ui.add_space(GAP);
    }
}

/// Who was in a match, on which team, and which of them the page is about.
struct Teams<'a> {
    players: &'a [Value],
    profiles: &'a [Value],
    mine: Option<&'a Value>,
    /// The player's own team, 0 or 1.
    own: usize,
    /// The page is about whoever is reading it.
    you: bool,
}

impl<'a> Teams<'a> {
    fn of(m: &'a Value, me: &str) -> Teams<'a> {
        let list = |k: &str| m[k].as_array().map_or(&[] as &[Value], Vec::as_slice);
        let players = list("player_summaries");
        let mine = players.iter().find(|p| p["profile_id"].as_str() == Some(me));
        Teams { players, profiles: list("profiles"), mine, own: mine.and_then(|p| p["team"].as_u64()).unwrap_or(0).min(1) as usize, you: false }
    }

    /// What the two teams are called, the player's own first.
    fn names(&self) -> [&'static str; 2] {
        match (self.mine.is_some(), self.you) {
            (false, _) => ["One team", "The other team"],
            (_, true) => ["Your team", "Their team"],
            _ => [meant("Own team", "The team of the player the page is about"), "The other team"],
        }
    }

    fn profile(&self, id: &str) -> Option<&'a Value> {
        self.profiles.iter().find(|p| p["id"].as_str() == Some(id))
    }

    fn name(&self, id: &str) -> &'a str {
        self.players.iter().find(|p| p["profile_id"].as_str() == Some(id)).and_then(|p| p["username"].as_str()).or_else(|| self.profile(id).and_then(|p| p["username"].as_str())).unwrap_or("?")
    }

    /// One of them, as far as the match says who they are.
    fn player(&self, id: &str) -> Player {
        let user = self.profile(id).and_then(|p| p["user_id"].as_str()).unwrap_or("");
        Player { username: self.name(id).to_string(), id: id.to_string(), user_id: user.to_string(), ..Default::default() }
    }

    fn ids(&self, team: usize) -> Vec<&'a str> {
        self.players.iter().filter(|p| p["team"].as_u64() == Some(team as u64)).filter_map(|p| p["profile_id"].as_str()).collect()
    }
}

/// Those who queued together, in twos or more.
fn parties(m: &Value) -> Vec<Vec<&str>> {
    m["parties"].as_array().into_iter().flatten().map(|p| p.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>()).filter(|p| p.len() > 1).collect()
}

/// A small numbered mark behind the names of those who queued together.
fn party_mark(ui: &mut egui::Ui, party: usize, names: &[String]) {
    let (r, response) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    ui.painter().rect_stroke(r.shrink(0.5), Rounding::same(5.0), Stroke::new(1.0_f32, lerp_color(line(), ink(), 0.25)));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, (party + 1).to_string(), FontId::new(11.0, semibold()), muted());
    response.on_hover_text(tf!("Queued together: {}", names.join(", ")));
}

/// Whom a player played in a match, the most rounds first.
fn played_by<'a>(m: &'a Value, id: &str) -> Vec<(&'a str, usize)> {
    let mut out: Vec<(&str, usize)> = Vec::new();
    for slug in m["rounds"].as_array().into_iter().flatten().filter_map(|r| r["player_summaries"].as_array()?.iter().find(|p| p["profile_id"].as_str() == Some(id))?["operator"].as_str()) {
        match out.iter_mut().find(|o| o.0 == slug) {
            Some(o) => o.1 += 1,
            None => out.push((slug, 1)),
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out
}

/// A team's operators in a round, the ones who died dimmed.
fn faces(ui: &mut egui::Ui, config: Option<&Value>, round: &Value, team: &[&str]) {
    ui.spacing_mut().item_spacing.x = 3.0;
    for p in round["player_summaries"].as_array().into_iter().flatten().filter(|p| p["profile_id"].as_str().is_some_and(|id| team.contains(&id))) {
        let Some(slug) = p["operator"].as_str() else { continue };
        let died = n(&p["deaths"]) > 0.0;
        let (r, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
        paint_operator(ui, r, slug, tracker::colour(config, "operators", slug).map_or_else(muted, rgb));
        if died {
            ui.painter().rect_filled(r, Rounding::same(4.0), pal().card.gamma_multiply(0.68));
        }
        let name = tracker::name(config, "operators", slug);
        response.on_hover_text(if died { tf!("{}, died", name) } else { tf!("{}, survived", name) });
    }
}

/// Who killed whom in a round, in the order it happened.
fn feed(ui: &mut egui::Ui, config: Option<&Value>, round: &Value, team: &Teams, me: &str) {
    let kills = round["kill_feed"].as_array().map_or(&[] as &[Value], Vec::as_slice);
    let own = team.ids(team.own);
    let operator = |id: &str| round["player_summaries"].as_array().into_iter().flatten().find(|p| p["profile_id"].as_str() == Some(id)).and_then(|p| p["operator"].as_str()).unwrap_or("");
    egui::Frame::none().fill(pal().inset).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(16.0, 10.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if kills.is_empty() {
            return note(ui, "stats.cc has no kills for this round.", muted());
        }
        ui.spacing_mut().item_spacing.y = 5.0;
        // Two to a row where there is room for it, one under the other in each column.
        let across = if ui.available_width() >= 760.0 { 2 } else { 1 };
        let down = kills.len().div_ceil(across);
        for i in 0..down {
            ui.columns(across, |cols| {
                for (c, ui) in cols.iter_mut().enumerate() {
                    let Some(kill) = kills.get(c * down + i) else { continue };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        ui.label(fig(plain(format!("{}", c * down + i + 1))).size(13.0).color(faint()));
                        for (n, key) in ["killer_profile_id", "victim_profile_id"].into_iter().enumerate() {
                            let id = kill[key].as_str().unwrap_or("");
                            if n == 1 {
                                ui.label(rt("killed").size(12.5).color(faint()));
                            }
                            operator_icon(ui, operator(id), 20.0, tracker::colour(config, "operators", operator(id)).map_or_else(muted, rgb));
                            let name = plain(veil::called(&team.player(id))).size(13.0).color(if own.contains(&id) { win() } else { loss() });
                            ui.add(egui::Label::new(if id == me { bold(name) } else { name }).truncate());
                        }
                    });
                }
            });
        }
    });
    ui.add_space(6.0);
}

/// The player's own report, from the match's totals.
fn report(ui: &mut egui::Ui, who: &Player, me: bool, mine: &Value) {
    let g = |k: &str| n(&mine[k]);
    let clutches: f64 = (1..=5).map(|i| g(&format!("clutch_1v{i}_wins"))).sum();
    let multi = [("kills_5k", "ace"), ("kills_4k", "4 kills"), ("kills_3k", "3 kills"), ("kills_2k", "2 kills")].iter().filter(|(k, _)| g(k) > 0.0).map(|(k, what)| format!("{} \u{00D7} {}", num(g(k)), ts(*what))).collect::<Vec<_>>().join(", ");
    let kd = tracker::ratio(g("kills"), g("deaths"));
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if me {
            head(ui, "Your report", None);
        } else {
            ui.label(din(plain(tf!("Report of {}", veil::called(who)))).size(super::theme::SECTION).color(ink()));
            ui.add_space(10.0);
        }
        stats(ui, 8, &[
            ("Kills", num(g("kills")), tf!("{} deaths, {} assists", num(g("deaths")), num(g("assists"))), ink()),
            ("K/D", format!("{kd:.2}"), String::new(), kd_colour(kd)),
            ("Headshots", if g("kills") > 0.0 { format!("{:.0}%", tracker::share(g("headshots"), g("kills"))) } else { "\u{2013}".into() }, String::new(), ink()),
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
    ui.add_space(GAP);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round(winner: Value, operators: &[(&str, &str)]) -> Value {
        json!({ "winner_team": winner, "player_summaries": operators.iter().map(|(id, o)| if o.is_empty() { json!({ "profile_id": id }) } else { json!({ "profile_id": id, "operator": o }) }).collect::<Vec<_>>() })
    }

    #[test]
    fn the_score_grows_round_by_round() {
        let rounds = [round(json!(1), &[]), round(json!(1), &[]), round(json!(0), &[]), round(Value::Null, &[]), round(json!(1), &[])];
        assert_eq!(running(&rounds), [[0, 1], [0, 2], [1, 2], [1, 2], [1, 3]]);
    }

    #[test]
    fn a_side_is_known_by_its_operators() {
        let config = json!({ "operators": { "ash": { "side": "attacker" }, "doc": { "side": "defender" }, "striker": { "side": "both" } } });
        let r = round(json!(0), &[("a", "ash"), ("b", "striker"), ("c", ""), ("x", "doc"), ("y", "doc")]);
        assert_eq!(side_of_team(Some(&config), &r, &["a", "b", "c"]), Some("attacker"));
        assert_eq!(side_of_team(Some(&config), &r, &["x", "y"]), Some("defender"));
        // Nobody there, or only someone who plays either side, says nothing.
        assert_eq!((side_of_team(Some(&config), &r, &["b", "c"]), side_of_team(None, &r, &["a"])), (None, None));
    }

    #[test]
    fn whom_a_player_played_comes_most_first() {
        let m = json!({ "rounds": [round(json!(0), &[("a", "ash")]), round(json!(0), &[("a", "doc")]), round(json!(0), &[("a", "doc")]), round(json!(0), &[("a", "")])] });
        assert_eq!(played_by(&m, "a"), [("doc", 2), ("ash", 1)]);
        assert!(played_by(&m, "b").is_empty());
        assert_eq!(parties(&json!({ "parties": [["a", "b"], ["c"], ["d", "e", "f"]] })), [vec!["a", "b"], vec!["d", "e", "f"]]);
    }

    #[test]
    fn the_rank_before_goes_by_the_points() {
        let config = json!({
            "seasons": { "s": { "started_at": "2026-12-01T00:00:00Z", "ranks": ["low", "high"] }, "r": { "started_at": "2026-09-01T00:00:00Z", "ended_at": "2026-12-01T00:00:00Z" } },
            "ranks": { "low": { "min_points": 2500, "max_points": 2599 }, "high": { "min_points": 2600, "max_points": 2699 } },
        });
        assert_eq!((rank_at(Some(&config), "s", 2599.0), rank_at(Some(&config), "s", 2617.0), rank_at(Some(&config), "s", 100.0)), (Some("low"), Some("high"), None));
        let at = |t: &str| season_at(Some(&config), tracker::seconds_of(t).unwrap());
        assert_eq!((at("2026-12-22T02:00:00Z").as_deref(), at("2026-11-30T23:59:59Z").as_deref(), at("2020-01-01T00:00:00Z")), (Some("s"), Some("r"), None));
    }
}
