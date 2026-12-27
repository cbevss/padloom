//! The Tracker tab's charts: every ranked player by division with yours lit, the latest matches
//! side by side, and the lines of rank points and of days. Each says more under the pointer.

use super::theme::{display, figures, lerp_color, pal, ts};
use super::tracker_look::*;
use super::tracker_spans::{date_of, Went};
use crate::tracker;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

/// How many ranked players stand in each division, lowest first.
pub(super) struct Crowd {
    pub ranks: Vec<(String, f64)>,
    pub total: f64,
}

impl Crowd {
    pub fn of(answer: &Value) -> Option<Crowd> {
        let ranks: Vec<(String, f64)> = answer["ranks"].as_array()?.iter().filter_map(|r| Some((r["rank"].as_str()?.to_string(), tracker::n(&r["total_profiles"])))).collect();
        let total: f64 = ranks.iter().map(|r| r.1).sum();
        (total > 0.0).then_some(Crowd { ranks, total })
    }

    pub fn place(&self, rank: &str) -> Option<usize> {
        self.ranks.iter().position(|r| r.0 == rank)
    }

    /// How near the top a division is: the share of players who are in it or above it.
    pub fn top(&self, at: usize) -> f64 {
        100.0 - tracker::share(self.ranks[..at].iter().map(|r| r.1).sum(), self.total)
    }
}

/// "82%", with more figures where they tell apart: "4.2%", "0.04%".
pub(super) fn top_text(percent: f64) -> String {
    let shown = if percent >= 10.0 { format!("{percent:.0}") } else if percent >= 1.0 { format!("{percent:.1}") } else { format!("{:.2}", percent.max(0.01)) };
    tf!("Top {}%", shown)
}

/// A round number a little above `most`, to be the top of a chart's scale.
fn round_up(most: f64) -> f64 {
    let step = 10f64.powf(most.max(1.0).log10().floor());
    [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0].iter().map(|m| m * step).find(|v| *v >= most).unwrap_or(10.0 * step)
}

/// Every ranked player as a skyline: a bar for each division in its tier's colour, the player's
/// own lit and the rest dimmed. `whole` is the large one of the leaderboard, with a scale and
/// the badges; without it, only the bars. `mine` is the rank to light and the name to put over
/// it. It rises once, the first time it is seen.
pub(super) fn skyline(ui: &mut egui::Ui, config: Option<&Value>, crowd: &Crowd, mine: Option<(&str, &str)>, size: egui::Vec2, whole: bool, still: bool) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().clone();
    let small = FontId::new(13.0, figures());
    let count = crowd.ranks.len().max(1);
    let most = crowd.ranks.iter().map(|r| r.1).fold(1.0, f64::max);
    let hi = if whole { round_up(most) } else { most };
    let (gutter, foot) = if whole { (50.0, (rect.width() / count as f32).min(26.0) + 8.0) } else { (0.0, 1.0) };
    let plot = Rect::from_min_max(pos2(rect.left() + gutter, rect.top() + 24.0), pos2(rect.right(), rect.bottom() - foot));
    if whole {
        for step in 0..=4 {
            let y = plot.bottom() - plot.height() * step as f32 / 4.0;
            painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, line().gamma_multiply(if step == 0 { 1.0 } else { 0.55 })));
            painter.text(pos2(plot.left() - 10.0, y), Align2::RIGHT_CENTER, num(hi * step as f64 / 4.0), small.clone(), muted());
        }
    } else {
        painter.hline(plot.x_range(), plot.bottom() + 0.5, Stroke::new(1.0_f32, line()));
    }

    // Seconds since it was first drawn, for the bars to rise one after another from the left.
    let id = ui.id().with(("skyline", whole));
    let now = ui.input(|i| i.time);
    let since = now - ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let rise = |i: usize| {
        let t = ((since as f32 - 0.012 * i as f32) / 0.42).clamp(0.0, 1.0);
        if still { 1.0 } else { 1.0 - (1.0 - t).powi(4) }
    };
    let still = still || super::veil::grows() == Some(false);
    if !still && since < 1.0 {
        ui.ctx().request_repaint();
    }

    let step = plot.width() / count as f32;
    let me = mine.and_then(|m| crowd.place(m.0));
    let under = response.hover_pos().filter(|p| p.x >= plot.left()).map(|p| (((p.x - plot.left()) / step) as usize).min(count - 1));
    for (i, (rank, players)) in crowd.ranks.iter().enumerate() {
        let tier = tier_tint(config, rank);
        // On white the pale tiers need some weight.
        let tier = if pal().light { lerp_color(tier, Color32::BLACK, 0.16) } else { tier };
        let lit = under == Some(i) || me == Some(i);
        // With nobody to point out, every bar is in its own full colour.
        let colour = if lit || me.is_none() { tier } else { lerp_color(pal().card, tier, if whole { 0.62 } else { 0.42 }) };
        let x = plot.left() + step * i as f32;
        let gap = (step * 0.16).clamp(1.0, 5.0);
        // A division with hardly anyone in it still shows as a sliver.
        let high = ((plot.height() * (*players / hi) as f32).max(if *players > 0.0 { 1.5 } else { 0.0 })) * rise(i);
        let bar = Rect::from_min_max(pos2(x + gap / 2.0, plot.bottom() - high), pos2(x + step - gap / 2.0, plot.bottom()));
        let round = (bar.width() / 2.0).min(4.0).min(high);
        painter.rect_filled(bar, Rounding { nw: round, ne: round, sw: 0.0, se: 0.0 }, colour);
        if me == Some(i) {
            // Who the lit bar is, over it.
            let y = bar.top() - 5.0;
            painter.add(egui::Shape::convex_polygon(vec![pos2(bar.center().x, y), pos2(bar.center().x - 4.5, y - 6.0), pos2(bar.center().x + 4.5, y - 6.0)], ink(), Stroke::NONE));
            let name = painter.layout_no_wrap(mine.map_or(String::new(), |m| m.1.to_string()), FontId::new(13.5, display()), ink());
            let (w, h) = (name.size().x, name.size().y);
            painter.galley(pos2((bar.center().x - w / 2.0).min(rect.right() - w).max(plot.left()), y - 7.0 - h), name, ink());
        }
        if whole {
            let side = (step - 2.0).clamp(8.0, 26.0);
            paint_tier(ui, Rect::from_center_size(pos2(x + step / 2.0, plot.bottom() + 5.0 + side / 2.0), vec2(side, side)), rank, if lit || me.is_none() { Color32::WHITE } else { Color32::WHITE.gamma_multiply(0.75) });
        }
    }
    if let Some(i) = under {
        let (rank, players) = &crowd.ranks[i];
        response.on_hover_ui_at_pointer(|ui| {
            ui.horizontal(|ui| {
                let (badge, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                paint_tier(ui, badge, rank, Color32::WHITE);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.horizontal(|ui| {
                        ui.label(din(plain(tracker::name(config, "ranks", rank))).size(17.0).color(ink()));
                        ui.label(bold(plain(top_text(crowd.top(i)))).size(13.0).color(legible(tier_tint(config, rank))));
                    });
                    let about = config.map(|c| &c["ranks"][rank.as_str()]);
                    let edge = |key: &str| about.and_then(|a| a[key].as_f64());
                    if let Some(from) = edge("min_points") {
                        // The highest rank has no end to it.
                        let span = edge("max_points").map_or_else(|| tf!("{} RP and up", num(from)), |to| tf!("{} RP", format!("{} \u{2013} {}", num(from), num(to))));
                        ui.label(plain(span).size(12.5).color(ink()));
                    }
                    ui.label(plain(tf!("{} players, {}% of everyone ranked", num(*players), format!("{:.1}", tracker::share(*players, crowd.total)))).size(12.5).color(muted()));
                });
            });
        });
    }
}

/// The rank session a match counted for, whichever queue it was.
pub(super) fn session_of(m: &Value) -> Option<&Value> {
    ["ranked_session", "ranked_solo_session", "legend_session"].iter().map(|k| &m[*k]).find(|s| s.is_object())
}

/// The rank points some matches gave or took, by the queue they counted for. Each queue has a
/// rank of its own, so their points are never added together.
pub(super) fn points_by_queue(list: &[&Value]) -> Vec<(&'static str, f64)> {
    let of = |key: &str| list.iter().map(|m| &m[key]).filter(|s| s.is_object()).filter_map(gained).fold(None, |sum: Option<f64>, v| Some(sum.unwrap_or(0.0) + v));
    [("ranked", "ranked_session"), ("ranked-solo", "ranked_solo_session"), ("legend-division", "legend_session")].into_iter().filter_map(|(queue, key)| Some((queue, of(key)?))).collect()
}

/// The same in words, such as "+39 RP", each with its queue's name. The name is part of the
/// words where there is more than one queue to tell apart.
pub(super) fn points_said(config: Option<&Value>, list: &[&Value]) -> Vec<(String, f64, String)> {
    let of = points_by_queue(list);
    let several = of.len() > 1;
    of.into_iter().map(|(queue, rp)| {
        let (name, said) = (super::tracker_page::playlist_name(config, queue), tf!("{} RP", signed(rp)));
        (if several { format!("{name} {said}") } else { said }, rp, name)
    }).collect()
}

/// The rank points a match gave or took. A player's first ranked match of a season "gives"
/// every point they are placed with, which is not a gain, so it counts as nothing.
pub(super) fn gained(session: &Value) -> Option<f64> {
    let (delta, points) = (tracker::n(&session["rank_points_delta"]), tracker::n(&session["rank_points"]));
    (delta != points || points == 0.0).then_some(delta)
}

/// A match's score with the player's own team first.
pub(super) fn score_of(m: &Value) -> String {
    let team = (m["player_summary"]["team"].as_u64().unwrap_or(0) as usize).min(1);
    format!("{} \u{2013} {}", tracker::n(&m["scores"][team]), tracker::n(&m["scores"][1 - team]))
}

/// The latest matches side by side, oldest first: kills rise from the line and deaths hang
/// from it, in the colour of how the match went, with the rank points it gave under each.
/// Says which match was clicked.
pub(super) fn form_chart(ui: &mut egui::Ui, config: Option<&Value>, list: &[&Value]) -> Option<String> {
    let shown: Vec<&Value> = list.iter().rev().copied().collect();
    if shown.is_empty() {
        return None;
    }
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 178.0), Sense::click());
    let painter = ui.painter().clone();
    let small = FontId::new(13.0, figures());
    let k = |m: &Value| tracker::n(&m["player_summary"]["kills"]);
    let d = |m: &Value| tracker::n(&m["player_summary"]["deaths"]);
    let (top, low) = (shown.iter().map(|m| k(m)).fold(1.0, f64::max), shown.iter().map(|m| d(m)).fold(1.0, f64::max));
    let words = [ts("Kills"), ts("Deaths")].map(|w| painter.layout_no_wrap(w, FontId::proportional(12.0), muted()));
    let gutter = words[0].size().x.max(words[1].size().x) + 14.0;
    let plot = Rect::from_min_max(pos2(rect.left() + gutter, rect.top() + 18.0), pos2(rect.right(), rect.bottom() - 24.0));
    let unit = plot.height() / (top + low) as f32;
    let mid = plot.top() + unit * top as f32;
    let [kills, deaths] = words;
    painter.galley(pos2(rect.left(), (plot.top() + mid) / 2.0 - kills.size().y / 2.0), kills, muted());
    painter.galley(pos2(rect.left(), (plot.bottom() + mid) / 2.0 - deaths.size().y / 2.0), deaths, muted());
    let step = plot.width() / shown.len() as f32;
    let under = response.hover_pos().filter(|p| p.x >= plot.left()).map(|p| (((p.x - plot.left()) / step) as usize).min(shown.len() - 1));
    if let Some(i) = under {
        painter.rect_filled(Rect::from_min_max(pos2(plot.left() + step * i as f32, rect.top()), pos2(plot.left() + step * (i + 1) as f32, rect.bottom())), Rounding::same(8.0), ink().gamma_multiply(0.06));
    }
    let best = shown.iter().position(|m| k(m) == top);
    let unit = unit * grown(ui, response.id);
    for (i, m) in shown.iter().enumerate() {
        let tint = outcome_colour(m["player_summary"]["outcome"].as_str().unwrap_or(""));
        let x = plot.left() + step * (i as f32 + 0.5);
        let half = (step * 0.31).clamp(2.0, 13.0);
        let round = half.min(4.0);
        let up = Rect::from_min_max(pos2(x - half, mid - 1.0 - unit * k(m) as f32), pos2(x + half, mid - 1.0));
        let down = Rect::from_min_max(pos2(x - half, mid + 1.0), pos2(x + half, mid + 1.0 + unit * d(m) as f32));
        painter.rect_filled(up, Rounding { nw: round, ne: round, sw: 0.0, se: 0.0 }, tint);
        painter.rect_filled(down, Rounding { nw: 0.0, ne: 0.0, sw: round, se: round }, lerp_color(pal().bg, tint, 0.38));
        if best == Some(i) || under == Some(i) {
            painter.text(pos2(x, up.top() - 2.0), Align2::CENTER_BOTTOM, num(k(m)), FontId::new(14.0, display()), ink());
        }
        if step >= 30.0 {
            if let Some(rp) = session_of(m).and_then(gained) {
                painter.text(pos2(x, rect.bottom() - 10.0), Align2::CENTER_CENTER, signed(rp), small.clone(), muted());
            }
        }
    }
    painter.hline(plot.x_range(), mid, Stroke::new(1.0_f32, line()));
    let m = shown[under?];
    let me = &m["player_summary"];
    let clicked = response.clicked();
    let mut said = format!("{}   {}   {}\n{} / {} / {}   K/D {:.2}", tracker::name(config, "maps", m["map"].as_str().unwrap_or("")), score_of(m), tracker::name(config, "profile_match_outcomes", me["outcome"].as_str().unwrap_or("")), num(k(m)), num(d(m)), num(tracker::n(&me["assists"])), tracker::ratio(k(m), d(m)));
    if let Some(rp) = session_of(m).and_then(gained) {
        said.push_str(&format!("   {}", tf!("{} RP", signed(rp))));
    }
    said.push_str(&format!("\n{}", tracker::ago(m["ended_at"].as_str().unwrap_or(""))));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text_at_pointer(said);
    clicked.then(|| m["id"].as_str().map(str::to_string)).flatten()
}

/// How long a chart over the game takes to grow in, in seconds.
const GROWS: f64 = 0.45;

/// How far something is grown that has been there for so long, from nothing to whole.
fn grown_at(since: f64) -> f32 {
    1.0 - (1.0 - (since / GROWS).clamp(0.0, 1.0) as f32).powi(3)
}

/// How much of a chart stands by now: all of it, but for the moment after it comes up on a page
/// over the game. One that was away grows again.
fn grown(ui: &egui::Ui, id: egui::Id) -> f32 {
    if super::veil::grows() != Some(true) {
        return 1.0;
    }
    let (now, turn) = (ui.input(|i| i.time), ui.ctx().cumulative_pass_nr());
    let since = ui.ctx().data_mut(|d| {
        let of = d.get_temp_mut_or_insert_with(id.with("grown"), || (now, turn));
        if turn > of.1 + 1 {
            of.0 = now;
        }
        of.1 = turn;
        now - of.0
    });
    if since < GROWS {
        ui.ctx().request_repaint();
    }
    grown_at(since)
}

/// Draws a line with a light tint of its colour below it.
fn filled(painter: &egui::Painter, line: &[egui::Pos2], bottom: f32, colour: Color32) {
    let mut mesh = egui::Mesh::default();
    for (i, p) in line.iter().enumerate() {
        mesh.colored_vertex(*p, colour.gamma_multiply(0.09));
        mesh.colored_vertex(pos2(p.x, bottom), colour.gamma_multiply(0.09));
        if i > 0 {
            let b = (i * 2) as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(line.to_vec(), Stroke::new(2.0_f32, colour)));
}

/// A scale's lines across a plot, with their figures at the left.
fn scale(painter: &egui::Painter, rect: Rect, plot: Rect, steps: usize, show: impl Fn(f64) -> String) {
    for step in 0..=steps {
        let share = step as f32 / steps as f32;
        let y = plot.bottom() - plot.height() * share;
        painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, line().gamma_multiply(if step == 0 { 1.0 } else { 0.55 })));
        painter.text(pos2(plot.left() - 10.0, y).max(pos2(rect.left(), y)), Align2::RIGHT_CENTER, show(share as f64), FontId::new(13.0, figures()), muted());
    }
}

/// How a player's days went, oldest first, each with its number since 1970. Days without a
/// match aren't in it.
pub(super) type Days = [(i64, Went)];

/// The dates under a chart over days, as many as fit, and where each day stands across it.
fn day_scale(painter: &egui::Painter, plot: Rect, bottom: f32, from: i64, to: i64) -> impl Fn(i64) -> f32 {
    let span = (to - from).max(1) as f32;
    let step = plot.width() / (to - from + 1).max(1) as f32;
    let x = move |day: i64| plot.left() + step / 2.0 + (plot.width() - step) * (day - from) as f32 / span;
    let every = ((to - from + 1) as f32 * 62.0 / plot.width()).ceil().max(1.0) as i64;
    // The last day is always named, and the others back from it.
    for day in (from..=to).rev().step_by(every as usize) {
        let words = painter.layout_no_wrap(tracker::day_words(&date_of(day)).1, FontId::proportional(12.0), faint());
        let left = (x(day) - words.size().x / 2.0).clamp(plot.left(), (plot.right() - words.size().x).max(plot.left()));
        painter.galley(pos2(left, bottom - words.size().y), words, faint());
    }
    x
}

/// The day nearest the pointer, of those with matches.
fn day_under(response: &egui::Response, days: &Days, x: &impl Fn(i64) -> f32) -> Option<usize> {
    let at = response.hover_pos()?.x;
    days.iter().enumerate().min_by(|a, b| (x(a.1.0) - at).abs().total_cmp(&(x(b.1.0) - at).abs())).map(|(i, _)| i)
}

/// A day in full with how many matches it had, for what is said about it under the pointer.
fn day_said(day: i64, w: &Went) -> String {
    let (weekday, date) = tracker::day_words(&date_of(day));
    format!("{weekday}, {date}\n{}, {}, {}", tf!("{} matches", num(w.matches)), tf!("{} won", num(w.won)), tf!("{} lost", num(w.lost)))
}

/// How many matches each day had, as bars: a day without one is a real nought.
pub(super) fn day_bars(ui: &mut egui::Ui, height: f32, days: &Days) {
    let (Some(first), Some(last)) = (days.first(), days.last()) else {
        return note(ui, "No matches in this time.", muted());
    };
    let hi = round_up(days.iter().map(|d| d.1.matches).fold(2.0, f64::max));
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plot = Rect::from_min_max(pos2(rect.left() + 34.0, rect.top() + 8.0), pos2(rect.right() - 6.0, rect.bottom() - 24.0));
    let painter = ui.painter();
    scale(painter, rect, plot, 2, |share| if (hi * share).fract() == 0.0 { num(hi * share) } else { format!("{:.1}", hi * share) });
    let x = day_scale(painter, plot, rect.bottom(), first.0, last.0);
    let half = (plot.width() / (last.0 - first.0 + 1) as f32 * 0.32).clamp(1.5, 17.0);
    let grown = grown(ui, response.id);
    let under = day_under(&response, days, &x);
    for (i, (day, w)) in days.iter().enumerate() {
        let top = plot.bottom() - plot.height() * (w.matches / hi) as f32 * grown;
        let round = half.min(4.0);
        painter.rect_filled(Rect::from_min_max(pos2(x(*day) - half, top), pos2(x(*day) + half, plot.bottom())), Rounding { nw: round, ne: round, sw: 0.0, se: 0.0 }, if under.is_none_or(|u| u == i) { accent() } else { accent().gamma_multiply(0.55) });
    }
    if let Some((day, w)) = under.map(|i| &days[i]) {
        response.on_hover_text_at_pointer(day_said(*day, w));
    }
}

/// One figure of each day as a line, from one day with matches to the next. `middle` is where
/// good and bad part, which the scale always reaches over.
pub(super) fn day_line(ui: &mut egui::Ui, height: f32, days: &Days, middle: f64, of: impl Fn(&Went) -> Option<f64>, show: impl Fn(f64) -> String) {
    let points: Vec<(i64, f64, &Went)> = days.iter().filter_map(|(day, w)| Some((*day, of(w)?, w))).collect();
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return note(ui, "No matches in this time.", muted());
    };
    let hi = round_up(points.iter().map(|p| p.1).fold(middle * 1.2, f64::max) * 100.0) / 100.0;
    // A share never goes past all of it.
    let hi = if middle == 50.0 { 100.0 } else { hi };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let plot = Rect::from_min_max(pos2(rect.left() + 44.0, rect.top() + 8.0), pos2(rect.right() - 6.0, rect.bottom() - 24.0));
    let painter = ui.painter();
    scale(painter, rect, plot, 2, |share| show(hi * share));
    let up = |v: f64| plot.bottom() - plot.height() * (v / hi) as f32;
    painter.extend(egui::Shape::dashed_line(&[pos2(plot.left(), up(middle)), pos2(plot.right(), up(middle))], Stroke::new(1.0_f32, muted().gamma_multiply(0.7)), 4.0, 4.0));
    let x = day_scale(painter, plot, rect.bottom(), first.0, last.0);
    let grown = grown(ui, response.id);
    let path: Vec<egui::Pos2> = points.iter().map(|p| pos2(x(p.0), plot.bottom() - (plot.bottom() - up(p.1)) * grown)).collect();
    filled(painter, &path, plot.bottom(), accent());
    for dot in &path {
        painter.circle_filled(*dot, 4.5, pal().card);
        painter.circle_filled(*dot, 3.0, accent());
    }
    let kept: Vec<(i64, Went)> = points.iter().map(|p| (p.0, *p.2)).collect();
    if let Some(i) = day_under(&response, &kept, &x) {
        painter.vline(path[i].x, plot.y_range(), Stroke::new(1.0_f32, muted().gamma_multiply(0.6)));
        painter.circle_filled(path[i], 5.0, ink());
        response.on_hover_text_at_pointer(format!("{}\n{}", show(points[i].1), day_said(points[i].0, points[i].2)));
    }
}

/// Rank points at the end of each day Padloom has seen, oldest first, with the day under the pointer.
pub(super) fn day_chart(ui: &mut egui::Ui, days: &[(String, tracker::Day)]) {
    if days.len() < 2 {
        return note(ui, "Padloom notes your rank points each day you open the tracker. Come back another day and a line starts here.", muted());
    }
    if no_ranks() {
        return note(ui, "Streamer mode hides ranks.", muted());
    }
    let points: Vec<f64> = days.iter().map(|d| d.1.rp).collect();
    let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let (lo, hi) = (lo - (hi - lo).max(20.0) * 0.15, hi + (hi - lo).max(20.0) * 0.15);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
    let plot = rect.shrink2(vec2(6.0, 8.0));
    let grown = grown(ui, response.id);
    let at = |i: usize| pos2(plot.left() + plot.width() * i as f32 / (points.len() - 1) as f32, plot.bottom() - plot.height() * ((points[i] - lo) / (hi - lo)) as f32 * grown);
    let colour = if points[points.len() - 1] >= points[0] { win() } else { loss() };
    filled(ui.painter(), &(0..points.len()).map(at).collect::<Vec<_>>(), plot.bottom(), colour);
    ui.painter().circle_filled(at(points.len() - 1), 4.0, colour);
    if let Some(p) = response.hover_pos() {
        let nearest = (((p.x - plot.left()) / plot.width()).clamp(0.0, 1.0) * (points.len() - 1) as f32).round() as usize;
        ui.painter().circle_filled(at(nearest), 5.0, ink());
        let (day, d) = &days[nearest];
        response.on_hover_text_at_pointer(format!("{day}   {} RP   K/D {:.2}   {}", num(d.rp), d.kd, pct(d.win)));
    }
    let change = points[points.len() - 1] - points[0];
    ui.label(plain(tf!("{} RP over {} days", signed(change), days.len())).size(12.0).color(muted()));
}

/// The rank points at which a rank starts, for the lines across the chart: every rank, or every
/// so many when that would be a crowd.
fn rank_lines(config: Option<&Value>, season: &str, lo: f64, hi: f64) -> Vec<(f64, String)> {
    let of: Vec<(f64, String)> = config.and_then(|c| c["seasons"][season]["ranks"].as_array()).into_iter().flatten().filter_map(Value::as_str).filter_map(|r| {
        let from = config?["ranks"][r]["min_points"].as_f64()?;
        (from >= lo && from <= hi).then(|| (from, tracker::name(config, "ranks", r)))
    }).collect();
    let every = of.len().div_ceil(7).max(1);
    of.into_iter().step_by(every).collect()
}

/// The season's rank points, match by match over the days, with the ranks they pass through at
/// the left. The list comes newest first.
pub(super) fn rp_chart(ui: &mut egui::Ui, config: Option<&Value>, season: &str, list: &[Value], height: f32) {
    if no_ranks() {
        return note(ui, "Streamer mode hides ranks.", muted());
    }
    // A match before the season's rank is given has no points yet, and isn't drawn.
    let seen: Vec<(&Value, f64)> = list.iter().rev().filter(|s| tracker::n(&s["rank_points"]) > 0.0).filter_map(|s| Some((s, tracker::seconds_of(s["created_at"].as_str()?)? as f64))).collect();
    if seen.len() < 2 {
        return note(ui, "Not enough ranked matches this season to draw.", muted());
    }
    let points: Vec<f64> = seen.iter().map(|s| tracker::n(&s.0["rank_points"])).collect();
    let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let (lo, hi) = (lo - (hi - lo).max(60.0) * 0.12, hi + (hi - lo).max(60.0) * 0.12);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    let ranks: Vec<_> = rank_lines(config, season, lo, hi).into_iter().map(|(at, name)| (at, painter.layout_no_wrap(name, FontId::proportional(12.0), muted()))).collect();
    let gutter = ranks.iter().map(|r| r.1.size().x).fold(30.0, f32::max) + 14.0;
    let plot = Rect::from_min_max(pos2(rect.left() + gutter, rect.top() + 6.0), pos2(rect.right() - 8.0, rect.bottom() - 24.0));
    let up = |v: f64| plot.bottom() - plot.height() * ((v - lo) / (hi - lo)) as f32;
    if ranks.len() >= 2 {
        for (at, name) in ranks {
            painter.hline(plot.x_range(), up(at), Stroke::new(1.0_f32, line().gamma_multiply(0.7)));
            painter.galley(pos2(plot.left() - 12.0 - name.size().x, up(at) - name.size().y / 2.0), name, muted());
        }
    } else {
        scale(painter, rect, plot, 3, |share| num(lo + (hi - lo) * share));
    }
    painter.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0_f32, line()));

    // Across, the time itself: a day off is a long flat line, an evening of matches a climb.
    let (from, to) = (seen[0].1, seen[seen.len() - 1].1);
    let span = (to - from).max(1.0);
    let grown = grown(ui, response.id);
    let path: Vec<egui::Pos2> = seen.iter().zip(&points).map(|((_, at), p)| pos2(plot.left() + 6.0 + (plot.width() - 12.0) * ((at - from) / span) as f32, plot.bottom() - (plot.bottom() - up(*p)) * grown)).collect();
    let days = span / 86_400.0;
    let marks = ((plot.width() / 110.0) as usize).clamp(2, 8);
    let mut last = String::new();
    for i in 0..=marks {
        let share = i as f64 / marks as f64;
        // Under a week, days repeat; the day of the month says it once.
        let day = tracker::local_day((from + span * share) as i64);
        if day == last {
            continue;
        }
        let x = plot.left() + 6.0 + (plot.width() - 12.0) * share as f32;
        painter.vline(x, plot.y_range(), Stroke::new(1.0_f32, line().gamma_multiply(0.35)));
        let by = if i == 0 { Align2::LEFT_CENTER } else if i == marks { Align2::RIGHT_CENTER } else { Align2::CENTER_CENTER };
        painter.text(pos2(x, rect.bottom() - 9.0), by, tracker::day_words(&day).1, FontId::proportional(12.0), faint());
        last = day;
    }
    filled(painter, &path, plot.bottom(), accent());
    // With many matches the marks would run into one another, so then only the last is marked.
    let every = days < 60.0 && path.len() <= 160;
    for (i, dot) in path.iter().enumerate().filter(|(i, _)| every || i + 1 == path.len()) {
        let delta = gained(seen[i].0).unwrap_or(0.0);
        let size = if i + 1 == path.len() { 4.5 } else { 2.5 };
        painter.circle_filled(*dot, size + 1.5, pal().card);
        painter.circle_filled(*dot, size, if delta == 0.0 { muted() } else { way_colour(delta) });
    }
    // The match nearest the pointer.
    if let Some(pointer) = response.hover_pos() {
        let nearest = path.iter().enumerate().min_by(|a, b| a.1.distance(pointer).total_cmp(&b.1.distance(pointer))).map_or(0, |(i, _)| i);
        painter.vline(path[nearest].x, plot.y_range(), Stroke::new(1.0_f32, muted().gamma_multiply(0.6)));
        painter.circle_filled(path[nearest], 5.0, ink());
        let s = seen[nearest].0;
        let at = seen[nearest].1 as i64;
        let (weekday, date) = tracker::day_words(&tracker::local_day(at));
        response.on_hover_text_at_pointer(format!("{}   {} RP   {}\n{weekday}, {date}, {}", tracker::name(config, "ranks", s["rank"].as_str().unwrap_or("")), num(points[nearest]), gained(s).map(signed).unwrap_or_default(), tracker::local_time(at)));
    }
}

/// A ring shared out between won and lost, with how many there were in its middle.
pub(super) fn won_ring(ui: &mut egui::Ui, size: f32, won: f64, lost: f64, whole: f64) {
    let (r, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let (c, radius) = (r.center(), size / 2.0 - 2.5);
    let painter = ui.painter();
    painter.circle_stroke(c, radius, Stroke::new(3.0_f32, line()));
    // Won to the left of the top and lost to the right, as far as each reaches.
    let arc = |share: f64, way: f32| -> Vec<egui::Pos2> { (0..=48).map(|i| -std::f32::consts::FRAC_PI_2 + way * share as f32 * std::f32::consts::TAU * i as f32 / 48.0).map(|a| c + vec2(a.cos(), a.sin()) * radius).collect() };
    let grown = f64::from(grown(ui, response.id));
    for (part, way, colour) in [(won, -1.0, win()), (lost, 1.0, loss())] {
        if whole > 0.0 && part > 0.0 {
            painter.add(egui::Shape::line(arc((part / whole).min(1.0) * grown, way), Stroke::new(3.0_f32, colour)));
        }
    }
    painter.text(c, Align2::CENTER_CENTER, num(whole), FontId::new(size * 0.32, display()), ink());
    response.on_hover_text(format!("{}, {}, {}", tf!("{} matches", num(whole)), tf!("{} won", num(won)), tf!("{} lost", num(lost))));
}

/// One operator on the chart of them all.
pub(super) struct Dot<'a> {
    pub slug: &'a str,
    pub name: String,
    pub tint: Color32,
    pub kd: f64,
    pub won: f64,
    pub rounds: f64,
}

/// Operators by what they do for a player: kills to deaths across, rounds won upwards, each by
/// its own icon and the larger the more it is played. The dashed lines are the player's average.
pub(super) fn operator_chart(ui: &mut egui::Ui, dots: &[Dot], average: (f64, f64)) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 360.0), Sense::hover());
    let plot = Rect::from_min_max(pos2(rect.left() + 58.0, rect.top() + 4.0), pos2(rect.right() - 4.0, rect.bottom() - 42.0));
    let p = ui.painter();
    let reach = |of: &dyn Fn(&Dot) -> f64, least: f64, most: f64| dots.iter().map(of).fold((least, most), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let (left, right) = reach(&|d| d.kd, 0.7, 1.4);
    let (low, high) = reach(&|d| d.won, 40.0, 60.0);
    let (left, right) = ((left - 0.1).max(0.0), right + (right - left) * 0.08);
    let (low, high) = ((low - 7.0).max(-6.0), (high + 7.0).min(106.0));
    let x = |v: f64| plot.left() + plot.width() * ((v - left) / (right - left)) as f32;
    let y = |v: f64| plot.bottom() - plot.height() * ((v - low) / (high - low)) as f32;

    // Good at both, and good at neither.
    p.rect_filled(plot, Rounding::same(6.0), pal().inset);
    let (even, half) = (x(1.0).clamp(plot.left(), plot.right()), y(50.0).clamp(plot.top(), plot.bottom()));
    p.rect_filled(Rect::from_min_max(pos2(even, plot.top()), pos2(plot.right(), half)), Rounding { ne: 6.0, ..Rounding::ZERO }, win().gamma_multiply(0.07));
    p.rect_filled(Rect::from_min_max(pos2(plot.left(), half), pos2(even, plot.bottom())), Rounding { sw: 6.0, ..Rounding::ZERO }, loss().gamma_multiply(0.07));
    let small = FontId::new(13.0, figures());
    let step = [5.0, 10.0, 20.0].into_iter().find(|s| (high - low) / s <= 8.0).unwrap_or(25.0);
    let mut at = (low / step).ceil() * step;
    while at <= high.min(100.0) {
        p.hline(plot.x_range(), y(at), Stroke::new(1.0_f32, line().gamma_multiply(0.45)));
        p.text(pos2(plot.left() - 10.0, y(at)), Align2::RIGHT_CENTER, format!("{at:.0}%"), small.clone(), muted());
        at += step;
    }
    let step = [0.1, 0.2, 0.25, 0.5, 1.0].into_iter().find(|s| (right - left) / s <= 9.0).unwrap_or(2.0);
    let mut at = (left / step).ceil() * step;
    while at <= right {
        p.vline(x(at), plot.y_range(), Stroke::new(1.0_f32, line().gamma_multiply(0.45)));
        p.text(pos2(x(at), plot.bottom() + 12.0), Align2::CENTER_CENTER, format!("{at:.2}").trim_end_matches('0').trim_end_matches('.').to_string(), small.clone(), muted());
        at += step;
    }
    p.vline(even, plot.y_range(), Stroke::new(1.0_f32, muted().gamma_multiply(0.8)));
    p.hline(plot.x_range(), half, Stroke::new(1.0_f32, muted().gamma_multiply(0.8)));
    let dash = Stroke::new(1.0_f32, accent());
    let (ax, ay) = (x(average.0).clamp(plot.left(), plot.right()), y(average.1).clamp(plot.top(), plot.bottom()));
    p.extend(egui::Shape::dashed_line(&[pos2(ax, plot.top()), pos2(ax, plot.bottom())], dash, 4.0, 4.0));
    p.extend(egui::Shape::dashed_line(&[pos2(plot.left(), ay), pos2(plot.right(), ay)], dash, 4.0, 4.0));
    for (corner, by, text, colour) in [(plot.right_top() + vec2(-10.0, 12.0), Align2::RIGHT_CENTER, "Strong", win()), (plot.right_bottom() + vec2(-10.0, -12.0), Align2::RIGHT_CENTER, "Kills, few wins", muted()), (plot.left_top() + vec2(10.0, 12.0), Align2::LEFT_CENTER, "Wins, few kills", muted()), (plot.left_bottom() + vec2(10.0, -12.0), Align2::LEFT_CENTER, "Struggling", loss())] {
        p.text(corner, by, ts(text), FontId::new(12.0, super::theme::semibold()), colour);
    }
    // The operators come from where the lines for good and bad cross.
    let grown = grown(ui, response.id);
    let from = pos2(even, half);
    p.text(pos2(plot.center().x, rect.bottom() - 8.0), Align2::CENTER_CENTER, ts("Kills to deaths"), FontId::proportional(12.5), muted());
    let side = p.layout_no_wrap(ts("Rounds won"), FontId::proportional(12.5), muted());
    let turned = egui::epaint::TextShape::new(pos2(rect.left(), plot.center().y + side.size().x / 2.0), side, muted()).with_angle(-std::f32::consts::FRAC_PI_2);
    p.add(turned);

    // The most played are the largest and lie underneath, so none hides another whole.
    let most = dots.iter().map(|d| d.rounds).fold(1.0, f64::max);
    let mut order: Vec<&Dot> = dots.iter().collect();
    order.sort_by(|a, b| b.rounds.total_cmp(&a.rounds));
    let places: Vec<Rect> = order.iter().map(|d| {
        let size = 24.0 + 18.0 * (d.rounds / most).sqrt() as f32;
        let r = Rect::from_center_size(from + (pos2(x(d.kd), y(d.won)) - from) * grown, vec2(size, size));
        r.translate(vec2((plot.left() - r.left()).max(0.0) + (plot.right() - r.right()).min(0.0), (plot.top() - r.top()).max(0.0) + (plot.bottom() - r.bottom()).min(0.0)))
    }).collect();
    let under = response.hover_pos().and_then(|at| places.iter().enumerate().filter(|(_, r)| r.expand(3.0).contains(at)).min_by(|a, b| a.1.center().distance(at).total_cmp(&b.1.center().distance(at))).map(|(i, _)| i));
    for (i, (d, r)) in order.iter().zip(&places).enumerate() {
        if Some(i) != under {
            paint_operator(ui, *r, d.slug, d.tint);
        }
    }
    if let Some(i) = under {
        let (d, r) = (order[i], places[i].expand(4.0));
        ui.painter().rect(r.expand(3.0), Rounding::same(8.0), pal().card, Stroke::new(1.0_f32, accent()));
        paint_operator(ui, r, d.slug, d.tint);
        response.on_hover_text_at_pointer(format!("{}\n{}\nK/D {:.2}", d.name, tf!("{} rounds, {} won", num(d.rounds), format!("{:.0}%", d.won)), d.kd));
    }
}

/// A ring filled to a share, with a figure in its middle.
pub(super) fn ring(ui: &mut egui::Ui, size: f32, share: f64, colour: Color32, big: String, small: &str) {
    let (r, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let (c, radius) = (r.center(), size / 2.0 - 5.0);
    let arc = |to: f32| -> Vec<egui::Pos2> {
        (0..=72).map(|i| {
            let a = to * i as f32 / 72.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            pos2(c.x + radius * a.cos(), c.y + radius * a.sin())
        }).collect()
    };
    let painter = ui.painter();
    painter.circle_stroke(c, radius, Stroke::new(7.0_f32, line()));
    let share = share.clamp(0.0, 1.0) as f32 * grown(ui, response.id);
    if share > 0.003 {
        painter.add(egui::Shape::line(arc(share), Stroke::new(7.0_f32, colour)));
        for end in [0.0, share] {
            let a = end * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            painter.circle_filled(pos2(c.x + radius * a.cos(), c.y + radius * a.sin()), 3.5, colour);
        }
    }
    painter.text(c - vec2(0.0, 6.0), Align2::CENTER_CENTER, big, FontId::new(size * 0.22, display()), ink());
    painter.text(c + vec2(0.0, size * 0.15), Align2::CENTER_CENTER, ts(small), FontId::proportional(12.0), muted());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_over_the_game_grows_in_once() {
        assert_eq!((grown_at(0.0), grown_at(GROWS), grown_at(9.0)), (0.0, 1.0, 1.0));
        assert!(grown_at(0.1) > 0.1 && grown_at(0.1) < grown_at(0.2));
        let ctx = egui::Context::default();
        let mut shown = Vec::new();
        // Away for the third of them, it begins again after that.
        for (time, there) in [(0.0, true), (0.2, true), (0.3, false), (0.4, true), (0.9, true)] {
            let input = egui::RawInput { time: Some(time), ..Default::default() };
            let mut of = |worn: bool| {
                let _ = ctx.run(input.clone(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _over = worn.then(|| crate::ui::veil::wear(Default::default(), None, true));
                        if there {
                            shown.push(grown(ui, egui::Id::new("chart")));
                        }
                    });
                });
            };
            of(true);
        }
        assert_eq!((shown[0], shown[2], shown[3]), (0.0, 0.0, 1.0));
        assert!(shown[1] > 0.5 && shown[1] < 1.0);
    }

    fn crowd() -> Crowd {
        Crowd::of(&serde_json::json!({ "ranks": [
            { "rank": "copper", "total_profiles": 500 },
            { "rank": "gold", "total_profiles": 400 },
            { "rank": "champion", "total_profiles": 100 },
        ] })).unwrap()
    }

    #[test]
    fn rank_points_are_added_up_for_each_queue_apart() {
        crate::lang::set(crate::lang::Lang::English);
        let m = |key: &str, delta: i32, points: i32| serde_json::json!({ key: { "rank_points_delta": delta, "rank_points": points } });
        // Being placed at 2,400 is no gain of 2,400.
        let list = [m("ranked_session", 40, 2440), m("ranked_solo_session", -25, 2575), m("ranked_session", -12, 2400), m("ranked_session", 2412, 2412), m("nothing", 9, 9)];
        let all: Vec<&Value> = list.iter().collect();
        assert_eq!(points_by_queue(&all), [("ranked", 28.0), ("ranked-solo", -25.0)]);
        assert_eq!(points_by_queue(&all[4..]), []);
        // With more than one queue each says which it is.
        assert_eq!(points_said(None, &all[1..2]).iter().map(|p| p.0.clone()).collect::<Vec<_>>(), ["-25 RP"]);
        assert!(points_said(None, &all).iter().all(|p| p.0.starts_with(&p.2)));
    }

    #[test]
    fn the_top_of_the_ladder_is_the_smallest_share() {
        let c = crowd();
        assert_eq!(c.total, 1000.0);
        assert_eq!((c.top(0), c.top(1), c.top(2)), (100.0, 50.0, 10.0));
        assert_eq!((c.place("gold"), c.place("unranked")), (Some(1), None));
        // Nobody counted yet is nothing to draw.
        assert!(Crowd::of(&serde_json::json!({ "ranks": [] })).is_none());
        assert!(Crowd::of(&serde_json::json!({ "kind": "not_found" })).is_none());
    }

    #[test]
    fn pointing_at_a_bar_tells_about_that_rank() {
        let ctx = egui::Context::default();
        crate::ui::theme::apply(&ctx);
        ctx.style_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        let crowd = crowd();
        // Three bars over a chart 350 wide, 50 of them the figures at its left: the middle of the second.
        let mut told = String::new();
        for frame in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                time: Some(frame as f64 * 0.1),
                events: vec![egui::Event::PointerMoved(pos2(200.0, 150.0 + frame as f32 * 0.1))],
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| skyline(ui, None, &crowd, Some(("copper", "me")), vec2(350.0, 240.0), true, false));
            });
            fn words(shape: &egui::Shape, into: &mut String) {
                match shape {
                    egui::Shape::Text(t) => *into = format!("{into}{}\n", t.galley.text()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| words(s, into)),
                    _ => {}
                }
            }
            told.clear();
            out.shapes.iter().for_each(|s| words(&s.shape, &mut told));
        }
        assert!(told.contains("Top 50%") && told.contains("400 players, 40.0% of everyone ranked"), "{told}");
    }

    #[test]
    fn a_share_says_as_much_as_it_can_tell_apart() {
        assert_eq!([82.4, 4.23, 0.041, 0.0].map(top_text), ["Top 82%", "Top 4.2%", "Top 0.04%", "Top 0.01%"]);
    }

    #[test]
    fn a_scale_ends_on_a_round_number() {
        assert_eq!([52_989.0, 1.0, 11.0, 999.0].map(round_up), [60_000.0, 1.0, 15.0, 1000.0]);
    }

    #[test]
    fn the_match_that_places_a_player_is_no_gain() {
        assert_eq!(gained(&serde_json::json!({ "rank_points_delta": 2600, "rank_points": 2600 })), None);
        assert_eq!(gained(&serde_json::json!({ "rank_points_delta": -21, "rank_points": 2579 })), Some(-21.0));
    }
}
