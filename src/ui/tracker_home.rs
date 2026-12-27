//! The tracker's home: how it has been going lately, for the season, playlist, map, platform
//! and stretch of time chosen, with a tab for the matches, the operators and the maps behind it.

use super::theme::{ghost_button, rt, toggle, ts, tx};
use super::tracker_charts::{day_bars, day_line, form_chart, points_said, rp_chart, top_text, Crowd};
use super::tracker_look::*;
use super::tracker_met::older;
use super::tracker_nav::Place;
use super::tracker_page::{best_queue, crowd_path, part_path, playlist_name, progress, waiting, Part, Pick};
use super::tracker_people::portrait;
use super::tracker_spans::{date_of, days, ended, now, Reach, Span, Went};
use super::tracker_sums::{matches_path, sessions_path, Listed, Scope, Told};
use super::tracker_tables::{kd_of, won_of};
use super::App;
use super::veil;
use crate::lang::meant;
use crate::model::{Config, Player};
use crate::tracker::{self, n, Answer};
use eframe::egui::{self, vec2, Align, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

/// Up or down on the stretch before.
struct Change {
    /// None where the two are the same.
    up: Option<bool>,
    by: String,
    /// Good, bad, or neither.
    colour: Color32,
    /// Both figures in full, for when it is pointed at.
    said: String,
}

/// One headline figure, and how it is set against the stretch before.
struct Figure {
    label: &'static str,
    value: String,
    colour: Color32,
    /// Said beside the figure, such as how many of the matches were won.
    beside: String,
    /// Said when it is pointed at, such as which queue the points are of.
    about: String,
    change: Option<Change>,
}

/// How a figure is written, and what its colour says.
struct Way<'a> {
    show: &'a dyn Fn(f64) -> String,
    colour: &'a dyn Fn(f64) -> Color32,
    /// Whether more of it is better. More matches are neither better nor worse.
    good: bool,
}

impl Figure {
    fn new(label: &'static str, now: Option<f64>, was: Option<f64>, way: &Way) -> Figure {
        let show = way.show;
        let change = now.zip(was).map(|(now, was)| {
            if show(now) == show(was) {
                return Change { up: None, by: ts("no change"), colour: muted(), said: tf!("{} in both", show(now)) };
            }
            let up = now > was;
            let colour = if !way.good { muted() } else if up { win() } else { loss() };
            Change { up: Some(up), by: format!("{}{}", if up { "+" } else { "\u{2212}" }, show((now - was).abs())), colour, said: tf!("{} now, {} before", show(now), show(was)) }
        });
        Figure { label, value: now.map_or_else(|| "\u{2013}".to_string(), show), colour: now.map_or_else(faint, way.colour), beside: String::new(), about: String::new(), change }
    }

    fn beside(mut self, said: String) -> Figure {
        self.beside = said;
        self
    }

    fn show(&self, ui: &mut egui::Ui, width: f32, against: &str) {
        let (rect, response) = ui.allocate_exact_size(vec2(width, 90.0), Sense::hover());
        ui.painter().rect(rect, Rounding::same(10.0), super::theme::pal().card, Stroke::new(1.0_f32, line()));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(14.0, 10.0))).layout(Layout::top_down(Align::Min)));
        c.set_clip_rect(rect.intersect(ui.clip_rect()));
        c.spacing_mut().item_spacing.y = 0.0;
        c.add(egui::Label::new(rt(self.label).size(12.5).color(muted())).truncate());
        c.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(din(plain(self.value.as_str())).size(27.0).color(self.colour));
            if !self.beside.is_empty() {
                ui.add(egui::Label::new(plain(self.beside.as_str()).size(12.0).color(muted())).truncate());
            }
        });
        let mut told = Vec::new();
        if !self.about.is_empty() {
            told.push(self.about.clone());
        }
        if let Some(change) = &self.change {
            told.push(format!("{}\n{against}", change.said));
        }
        if !told.is_empty() {
            response.on_hover_text(told.join("\n"));
        }
        let Some(change) = &self.change else { return };
        c.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if let Some(up) = change.up {
                let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
                arrow(ui.painter(), r.center(), up, change.colour);
            }
            ui.label(bold(plain(change.by.as_str())).size(12.0).color(change.colour));
            ui.add(egui::Label::new(plain(against).size(12.0).color(faint())).truncate());
        });
    }
}

/// The headline figures of a stretch, set against the one before where there is one. How many
/// matches there were is set side by side only when both stretches are as long.
fn figures(w: &Went, was: Option<&Went>, as_long: bool) -> Vec<Figure> {
    let plain_ink = |_: f64| ink();
    let two = |v: f64| format!("{v:.2}");
    let one = |v: f64| format!("{v:.1}");
    let rate = |label, of: fn(&Went) -> Option<f64>, show: &dyn Fn(f64) -> String, colour: &dyn Fn(f64) -> Color32| Figure::new(label, of(w), was.and_then(of), &Way { show, colour, good: true });
    let tally = if w.matches > 0.0 { format!("{}, {}", tf!("{} won", num(w.won)), tf!("{} lost", num(w.lost))) } else { String::new() };
    vec![
        Figure::new("Matches played", Some(w.matches), was.filter(|_| as_long).map(|b| b.matches), &Way { show: &num, colour: &plain_ink, good: false }).beside(tally),
        rate("Win rate", Went::win_rate, &pct, &rate_colour),
        rate("K/D", Went::kd, &two, &kd_colour),
        rate("Kills per match", Went::kills_a_match, &one, &plain_ink),
        rate("Headshots", Went::headshot_rate, &pct, &plain_ink),
    ]
}

/// A block's title with the way to all of it at the right. Says whether that was pressed.
fn more_head(ui: &mut egui::Ui, title: &str, side: &str) -> bool {
    let mut pressed = false;
    ui.horizontal(|ui| {
        ui.label(din(rt(title)).size(super::theme::SECTION).color(ink()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            pressed = quiet(ui, "View more").clicked();
            if !side.is_empty() {
                ui.add_space(8.0);
                ui.add(egui::Label::new(plain(side).size(12.0).color(faint())).truncate());
            }
        });
    });
    ui.add_space(8.0);
    pressed
}

/// One of the things played most: its picture where it has one, its name over how often, and
/// at the right how it goes with it.
fn most_row(ui: &mut egui::Ui, icon: Option<(&str, Color32)>, name: &str, under: String, won: Option<f64>, kd: Option<f64>) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    let back = r.expand2(vec2(6.0, -1.0));
    if response.hovered() {
        ui.painter().rect_filled(back, Rounding::same(8.0), ink().gamma_multiply(0.05));
    }
    ring_focus(ui, &response, back, 8.0);
    let mut left = r.left();
    if let Some((slug, tint)) = icon {
        paint_operator(ui, Rect::from_center_size(egui::pos2(left + 18.0, r.center().y), vec2(36.0, 36.0)), slug, tint);
        left += 46.0;
    }
    let p = ui.painter();
    let figure = |y: f32, text: String, unit: &str, colour: Color32| {
        let unit = p.text(egui::pos2(r.right(), y), egui::Align2::RIGHT_CENTER, ts(unit), egui::FontId::proportional(12.0), faint());
        p.text(egui::pos2(unit.left() - 5.0, y), egui::Align2::RIGHT_CENTER, text, egui::FontId::new(14.5, super::theme::figures()), colour).left()
    };
    let dash = || "\u{2013}".to_string();
    let a = figure(r.center().y - 9.0, won.map_or_else(dash, |v| format!("{v:.0}%")), meant("won", "Share of matches or rounds won, short"), won.map_or_else(faint, rate_colour));
    let b = figure(r.center().y + 9.0, kd.map_or_else(dash, |v| format!("{v:.2}")), "K/D", kd.map_or_else(faint, kd_colour));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(egui::pos2(left, r.top()), egui::pos2(a.min(b) - 8.0, r.bottom()))).layout(Layout::left_to_right(Align::Center)));
    two_lines(&mut c, bold(plain(name)).size(14.0).color(ink()), plain(under).size(12.0).color(muted()));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// How a list of matches went, in the row above its chart: how many of each colour, the rank
/// points, and how the last ones went. Drawn from the right.
fn tally(ui: &mut egui::Ui, config: Option<&Value>, some: &[&Value]) {
    let w = Went::of(some.iter().copied());
    ui.spacing_mut().item_spacing.x = 6.0;
    if let Some(s) = w.streak.filter(|s| s.abs() >= 2.0) {
        chip(ui, if s > 0.0 { tf!("{} won in a row", num(s)) } else { tf!("{} lost in a row", num(-s)) }, way_colour(s));
        ui.add_space(8.0);
    }
    for (said, rp, queue) in points_said(config, some) {
        ui.label(din(plain(said)).size(15.0).color(way_colour(rp))).on_hover_text(queue);
        ui.add_space(12.0);
    }
    for (text, colour) in [(tf!("{} lost", num(w.lost)), loss()), (tf!("{} won", num(w.won)), win())] {
        ui.label(plain(text).size(12.5).color(ink()));
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().rect_filled(r, Rounding::same(3.0), colour);
        ui.add_space(12.0);
    }
}

/// Matches by day, oldest first. Where the list stops short of what was asked for, its first
/// day may be missing some, and is left out.
fn by_day(shown: &[&Value], offset: i64, short: bool) -> Vec<(i64, Went)> {
    let ends: Vec<i64> = shown.iter().map(|m| ended(m)).collect();
    let mut out: Vec<(i64, Went)> = days(&ends, offset).into_iter().map(|(day, of)| (day, Went::of(shown[of].iter().copied()))).collect();
    if short && out.len() > 1 {
        out.pop();
    }
    out.reverse();
    out
}

/// A season's record in one of the ranked queues.
fn record_in<'a>(profile: &'a Value, season: &str, queue: &str) -> Option<&'a Value> {
    let key = if queue == "ranked-solo" { "ranked_solo_season_records" } else { "ranked_season_records" };
    Some(&profile[key][season]).filter(|r| r["rank"].is_string())
}

impl App {
    /// The home, on whichever of its tabs is open.
    pub(super) fn tracker_home(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, profile: &Value, who: &Player) {
        self.home_welcome(ui, ctx, config, profile, who);
        if self.closed_page(ui, profile) {
            return;
        }
        if tracker::seasons_of(config, profile).is_empty() {
            note(ui, "stats.cc has no matches for this player yet.", muted());
            ui.add_space(GAP);
            return self.block_card(ui, cfg);
        }
        self.choices(ui, config, profile, &[Pick::Season(true), Pick::Playlist, Pick::Map, Pick::Platform, Pick::Span(Span::Season)]);
        wide_tabs(ui, &mut self.tracker.home, &[(Part::Home, "Overview"), (Part::Matches, "Matches"), (Part::Operators, "Operators"), (Part::Maps, "Maps")]);
        ui.add_space(GAP);
        match self.tracker.home {
            Part::Matches => self.home_matches(ui, ctx, config, profile, who),
            Part::Operators => {
                self.undated(ui, config, profile);
                self.tracker_operators(ui, ctx, config, profile, who, true);
            }
            Part::Maps => {
                self.undated(ui, config, profile);
                self.tracker_maps(ui, ctx, config, profile, who, true);
            }
            _ => {
                self.home_overview(ui, ctx, config, profile, who);
                self.block_card(ui, cfg);
            }
        }
        if self.tracker.preview {
            self.show_last_card(ctx, cfg, who);
        }
    }

    /// The after-match card with the last match, as soon as that match is in.
    fn show_last_card(&mut self, ctx: &egui::Context, cfg: &Config, who: &Player) {
        let answer = tracker::get(ctx, &matches_path(&who.id, &Default::default(), None));
        if matches!(answer, Answer::Loading) {
            return;
        }
        self.tracker.preview = false;
        if let Some(me) = cfg.tracker.me() {
            tracker::show_last(me, tracker::kept("/config"), answer.ready().cloned().map(std::sync::Arc::new));
        }
    }

    /// Who you are, your rank and how far it is to the next one.
    fn home_welcome(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player) {
        let season = tracker::current_season(config);
        let best = season.as_deref().and_then(|s| best_queue(profile, s));
        let rank = best.and_then(|(r, _)| r["rank"].as_str()).unwrap_or("");
        let points = best.map_or(0.0, |(r, _)| n(&r["rank_points"]));
        let tier = rank_tint(config, rank);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let (r, response) = ui.allocate_exact_size(vec2(66.0, 70.0), Sense::click());
            portrait(ui, Rect::from_min_size(r.min, vec2(66.0, 66.0)), who, Some(if rank.is_empty() { line() } else { tier }));
            let mut open = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx("Open my profile")).clicked();
            let right = if rank.is_empty() || no_ranks() || ui.available_width() < 640.0 { 0.0 } else { 300.0 };
            ui.allocate_ui_with_layout(vec2(ui.available_width() - right - 16.0, 70.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(6.0);
                ui.add(egui::Label::new(din(plain(if veil::hidden(who) { ts("Welcome back") } else { tf!("Welcome back, {}", who.username) })).size(29.0).color(ink())).truncate());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let ago = profile["last_played_at"].as_str().map(tracker::ago);
                    let said = match ago {
                        Some(ago) if ui.available_width() < 420.0 => tf!("Last played {}", ago),
                        Some(ago) => tf!("Here is how it has been going. Last played {}", ago),
                        None => ts("Here is how it has been going"),
                    };
                    // The way to the profile always has its room; the sentence gives way.
                    let link = ui.painter().layout_no_wrap(ts("Open my profile"), FontId::proportional(12.5), ink()).size().x;
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - link - 14.0).max(40.0));
                        ui.add(egui::Label::new(plain(said).size(13.0).color(muted())).truncate());
                    });
                    open |= quiet(ui, "Open my profile").clicked();
                });
            });
            if open {
                self.tracker.next = Some(Place::page_of(who.clone()));
            }
            if right == 0.0 {
                return;
            }
            // Where they stand among everyone: the same answer the leaderboard shows.
            let top = best.filter(|(_, queue)| *queue != "legend-division").and_then(|(_, queue)| {
                let crowd = tracker::get(ctx, &crowd_path(&who.platform, queue));
                crowd.ready().and_then(Crowd::of).and_then(|c| c.place(rank).map(|at| tf!("{} of {} ranked players", top_text(c.top(at)), num(c.total))))
            });
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                rank_badge(ui, config, rank, 54.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(din(plain(tracker::name(config, "ranks", rank))).size(17.0).color(legible(tier)));
                        ui.label(din(plain(tf!("{} RP", num(points)))).size(17.0).color(ink()));
                    });
                    if let Some((share, to_go, next)) = progress(config, season.as_deref().unwrap_or(""), rank, points) {
                        bar(ui, 200.0, share, tier);
                        ui.add(egui::Label::new(plain(tf!("{} RP to {}", num(to_go), tracker::name(config, "ranks", next))).size(12.0).color(muted())).truncate());
                    }
                    if let Some(top) = top {
                        ui.add(egui::Label::new(plain(top).size(12.0).color(faint())).truncate());
                    }
                });
            });
        });
        ui.add_space(GAP);
    }

    /// Said where days were chosen over something stats.cc only has whole seasons of.
    fn undated(&self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value) {
        let f = &self.tracker.here.filters;
        if f.span.is_some_and(|s| s != Span::Season) && f.current(config, &tracker::seasons_of(config, profile)) {
            note(ui, "stats.cc adds these up by season, not by day: this is the whole season, whatever time is chosen.", gold());
            ui.add_space(8.0);
        }
    }

    /// The matches of the stretch chosen, under their days.
    fn home_matches(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player) {
        let filters = self.tracker.here.filters.clone();
        let listed = Listed::ask(ctx, &who.id, &filters, self.tracker.here.older);
        let scope = Scope { config, profile, id: &who.id, filters: &filters, now: now(), offset: tracker::clock_offset() };
        let reach = scope.reach(scope.span(Span::Season), &listed);
        let shown: Vec<&Value> = listed.list.iter().filter(|m| reach.is_none_or(|r| r.holds(ended(m)))).collect();
        if shown.is_empty() && listed.asking.is_none() {
            note(ui, if listed.whole { "No matches that fit these choices." } else { "None of the matches listed so far." }, muted());
            ui.add_space(8.0);
        }
        self.match_days(ui, config, who, &shown);
        if !reach.is_some_and(|r| listed.covers(&r)) || listed.asking.is_some() {
            older(ui, &listed, &mut self.tracker.here.older);
        }
        ui.add_space(GAP);
    }

    /// The stretch chosen in figures, over its days, and with what it was played.
    fn home_overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player) {
        let filters = self.tracker.here.filters.clone();
        let listed = Listed::ask(ctx, &who.id, &filters, self.tracker.here.older);
        let scope = Scope { config, profile, id: &who.id, filters: &filters, now: now(), offset: tracker::clock_offset() };
        let span = scope.span(Span::Season);
        self.home_figures(ui, ctx, &scope, span, &listed);

        let reach = scope.reach(span, &listed);
        let shown: Vec<&Value> = listed.list.iter().filter(|m| reach.is_none_or(|r| r.holds(ended(m)))).collect();
        let short = !reach.map_or(listed.whole, |r| listed.covers(&r));
        if listed.list.is_empty() && !listed.whole {
            older(ui, &listed, &mut self.tracker.here.older);
        } else if shown.is_empty() {
            note(ui, "No matches that fit these choices.", muted());
        } else {
            let days = by_day(&shown, scope.offset, short);
            self.home_charts(ui, ctx, &scope, &days, reach);
            self.home_latest(ui, config, who, &shown[..shown.len().min(20)]);
            if short {
                ui.horizontal(|ui| {
                    roomy(ui);
                    older(ui, &listed, &mut self.tracker.here.older);
                    if let Some(first) = days.first() {
                        ui.add(egui::Label::new(plain(tf!("The charts by day reach back to {} so far.", tracker::day_words(&date_of(first.0)).1)).size(12.5).color(faint())).truncate());
                    }
                });
            }
        }
        ui.add_space(GAP);
        let whole = if span == Span::Season { String::new() } else { ts("whole season") };
        let season = scope.season();
        columns(ui, &[1.2, 1.0], 760.0, |ui, i| {
            let (season, playlist, map) = (season.as_deref(), filters.playlist.as_deref(), filters.map.as_deref());
            if i == 0 { self.block_operators(ui, ctx, config, who, season, playlist, map, &whole) } else { self.block_maps(ui, ctx, config, who, season, playlist, &whole) }
        });
    }

    /// How the latest matches went, one bar each.
    fn home_latest(&mut self, ui: &mut egui::Ui, config: Option<&Value>, who: &Player, some: &[&Value]) {
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(din(plain(tf!("Latest {} matches", some.len()))).size(super::theme::SECTION).color(ink()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| tally(ui, config, some));
            });
            ui.add_space(4.0);
            if let Some(id) = form_chart(ui, config, some) {
                self.tracker.next = Some(Place::Match { who: who.clone(), id });
            }
        });
        ui.add_space(8.0);
    }

    /// The stretch in six figures, or why they can't be told.
    fn home_figures(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, scope: &Scope, span: Span, listed: &Listed) {
        let told = scope.over(ctx, span, listed);
        let Some(w) = told.went() else {
            match &told {
                Told::Problem(why) => {
                    waiting(ui, &Answer::Problem(why.clone()));
                }
                Told::Never(why) => note(ui, *why, muted()),
                _ => {
                    waiting(ui, &Answer::Loading);
                }
            }
            return ui.add_space(GAP);
        };
        let was = scope.before(ctx, span, listed);
        let against = span.against();
        let mut all = figures(w, was.as_ref(), scope.as_long(span));
        all.push(points_of(scope, w, was.as_ref()));
        let across = if ui.available_width() >= 1060.0 { 6 } else { 3 };
        let gap = 10.0;
        let wide = (ui.available_width() - gap * (across as f32 - 1.0)) / across as f32;
        for some in all.chunks(across) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                some.iter().for_each(|f| f.show(ui, wide, &against));
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
        ui.add_space(GAP - gap + ui.spacing().item_spacing.y);
    }

    /// Matches, win rate, K/D and rank points over the days of the stretch.
    fn home_charts(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, scope: &Scope, days: &[(i64, Went)], reach: Option<Reach>) {
        const HIGH: f32 = 168.0;
        columns(ui, &[1.0, 1.0], 760.0, |ui, i| {
            if i == 0 {
                boxed(ui, "Matches played", Some(ts("by day")), |ui| day_bars(ui, HIGH, days));
                boxed(ui, "Win rate", Some(ts("by day")), |ui| day_line(ui, HIGH, days, 50.0, Went::win_rate, |v| format!("{v:.0}%")));
            } else {
                boxed(ui, "K/D", Some(ts("by day")), |ui| day_line(ui, HIGH, days, 1.0, Went::kd, |v| format!("{v:.2}")));
                points_chart(ui, ctx, scope, reach, HIGH);
            }
        });
    }

    /// The operators played most, each the way to its own page.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn block_operators(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player, season: Option<&str>, playlist: Option<&str>, map: Option<&str>, whole: &str) {
        let operators = tracker::get(ctx, &part_path(&who.id, "operators", season, playlist, map));
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if more_head(ui, "Most played operators", whole) {
                self.tracker.next = Some(Place::Profile { who: who.clone(), part: Part::Operators });
            }
            let Some(list) = operators.ready().and_then(Value::as_array) else {
                waiting(ui, &operators);
                return;
            };
            let mut rows: Vec<&Value> = list.iter().filter(|o| n(&o["rounds_played"]) > 0.0).collect();
            rows.sort_by(|a, b| n(&b["rounds_played"]).total_cmp(&n(&a["rounds_played"])));
            rows.truncate(8);
            if rows.is_empty() {
                return note(ui, "No rounds that fit these choices.", muted());
            }
            let across = if ui.available_width() >= 420.0 { 2 } else { 1 };
            let down = rows.len().div_ceil(across);
            ui.spacing_mut().item_spacing = vec2(28.0, 0.0);
            for y in 0..down {
                ui.columns(across, |cols| {
                    for (x, ui) in cols.iter_mut().enumerate() {
                        let Some(o) = rows.get(y * across + x) else { continue };
                        let slug = o["operator"].as_str().unwrap_or("");
                        let side = match config.and_then(|c| c["operators"][slug]["side"].as_str()) { Some("attacker") => ts("Attack"), Some("defender") => ts("Defence"), _ => String::new() };
                        let under = [tf!("{} rounds", num(n(&o["rounds_played"]))), side].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
                        if most_row(ui, Some((slug, tracker::colour(config, "operators", slug).map_or_else(muted, rgb))), &tracker::name(config, "operators", slug), under, won_of(o), kd_of(o)).clicked() {
                            self.tracker.next = Some(Place::Operator { who: who.clone(), slug: slug.to_string() });
                        }
                    }
                });
            }
        });
        ui.add_space(GAP);
    }

    /// The maps played most, each the way to its own page.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn block_maps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player, season: Option<&str>, playlist: Option<&str>, whole: &str) {
        let maps = tracker::get(ctx, &part_path(&who.id, "maps", season, playlist, None));
        panel().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if more_head(ui, "Top maps", whole) {
                self.tracker.next = Some(Place::Profile { who: who.clone(), part: Part::Maps });
            }
            let Some(list) = maps.ready().and_then(Value::as_array) else {
                waiting(ui, &maps);
                return;
            };
            let mut rows: Vec<&Value> = list.iter().filter(|m| n(&m["matches_played"]) > 0.0).collect();
            rows.sort_by(|a, b| n(&b["matches_played"]).total_cmp(&n(&a["matches_played"])));
            if rows.is_empty() {
                return note(ui, "No map that fits these choices.", muted());
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            for m in rows.into_iter().take(4) {
                let slug = m["map"].as_str().unwrap_or("");
                if most_row(ui, None, &tracker::name(config, "maps", slug), tf!("{} matches", num(n(&m["matches_played"]))), won_of(m), kd_of(m)).clicked() {
                    self.tracker.next = Some(Place::Map { who: who.clone(), slug: slug.to_string() });
                }
            }
        });
        ui.add_space(GAP);
    }

    /// The card that shows how a match went once it is over. It is about one's own matches.
    fn block_card(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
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

/// Rank points: what the stretch gave where that is known, and else where the season ended.
fn points_of(scope: &Scope, w: &Went, was: Option<&Went>) -> Figure {
    let gain = Figure::new("Rank points", w.rp, was.and_then(|b| b.rp), &Way { show: &num, colour: &way_colour, good: true });
    let queue = scope.queue();
    if no_ranks() {
        return Figure { value: w.rp.map_or_else(|| "\u{2013}".into(), signed), about: queue.map(|q| playlist_name(scope.config, q)).unwrap_or_default(), ..gain };
    }
    let record = scope.season().zip(queue).and_then(|(s, q)| record_in(scope.profile, &s, q)).filter(|_| scope.filters.map.is_none());
    let gain = Figure { about: queue.map(|q| playlist_name(scope.config, q)).unwrap_or_default(), ..gain };
    match (w.rp, record) {
        (Some(rp), Some(r)) if scope.current() => Figure { value: signed(rp), ..gain }.beside(tf!("now {}", num(n(&r["rank_points"])))),
        (Some(rp), _) => Figure { value: signed(rp), ..gain },
        (None, Some(r)) => Figure { value: num(n(&r["rank_points"])), colour: ink(), ..gain }.beside(tf!("season high {}", num(n(&r["max_rank_points"])))),
        _ => gain,
    }
}

/// The rank points match by match.
fn points_chart(ui: &mut egui::Ui, ctx: &egui::Context, scope: &Scope, reach: Option<Reach>, height: f32) {
    let config = scope.config;
    let season = scope.season();
    let queue = scope.queue();
    boxed(ui, "Rank points", queue.map(|q| playlist_name(config, q)), |ui| {
        let Some(queue) = queue else { return note(ui, "This playlist has no rank points.", muted()) };
        if !scope.current() {
            return note(ui, "Match by match, stats.cc has the rank points of the season being played only.", muted());
        }
        let answer = tracker::get(ctx, &sessions_path(scope.id, queue));
        let Some(list) = answer.ready().and_then(Value::as_array) else {
            waiting(ui, &answer);
            return;
        };
        let within = |s: &&Value| reach.is_none_or(|r| tracker::seconds_of(s["created_at"].as_str().unwrap_or("")).is_some_and(|at| r.holds(at)));
        let list: Vec<Value> = list.iter().filter(within).cloned().collect();
        rp_chart(ui, config, season.as_deref().unwrap_or(""), &list, height);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn went(matches: f64, won: f64, kills: f64, deaths: f64) -> Went {
        Went { matches, won, lost: matches - won, kills, deaths, headshots: Some(kills / 2.0), rp: None, streak: None }
    }

    #[test]
    fn a_figure_is_compared_only_with_something_as_long() {
        crate::lang::set(crate::lang::Lang::English);
        let (now, was) = (went(10.0, 6.0, 80.0, 40.0), went(20.0, 10.0, 80.0, 80.0));
        let of = |was: Option<&Went>, as_long: bool| figures(&now, was, as_long).into_iter().map(|f| f.change.map(|c| (c.up, c.by))).collect::<Vec<_>>();
        let up = |by: &str| Some((Some(true), by.to_string()));
        assert_eq!(of(Some(&was), true), [Some((Some(false), "\u{2212}10".to_string())), up("+10.0%"), up("+1.00"), up("+4.0"), Some((None, "no change".to_string()))]);
        // A season still going on is shorter than the one before: how many isn't set side by side.
        assert_eq!(of(Some(&was), false)[0], None);
        // With nothing before it there is no arrow at all.
        assert!(of(None, true).iter().all(Option::is_none));
        // No matches is nought of them, and no rates.
        let none = figures(&went(0.0, 0.0, 0.0, 0.0), None, true);
        assert_eq!(none.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(), ["0", "\u{2013}", "\u{2013}", "\u{2013}", "\u{2013}"]);
    }

    #[test]
    fn a_day_cut_short_is_left_out_of_the_charts() {
        let game = |at: &str| json!({ "started_at": at, "ended_at": at, "player_summary": { "outcome": "win", "kills": 1, "deaths": 1 } });
        let list = [game("2026-12-22T10:00:00Z"), game("2026-12-22T09:00:00Z"), game("2026-12-20T10:00:00Z"), game("2026-12-19T10:00:00Z")];
        let shown: Vec<&Value> = list.iter().collect();
        let of = |short: bool| by_day(&shown, 0, short).iter().map(|d| (date_of(d.0), d.1.matches)).collect::<Vec<_>>();
        assert_eq!(of(false), [("2026-12-19".to_string(), 1.0), ("2026-12-20".to_string(), 1.0), ("2026-12-22".to_string(), 2.0)]);
        assert_eq!(of(true).len(), 2);
        // The only day there is, is shown even so.
        assert_eq!(by_day(&shown[..2], 0, true).len(), 1);
    }
}
