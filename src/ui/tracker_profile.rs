//! A player's own page on the Tracker tab, yours or anyone's: the banner with their picture and
//! the page's tabs, the cards beside every tab, and the home, matches, seasons and encounters.
//! The operators and maps are in `tracker_tables`.

use super::marks;
use super::theme::{display, ghost_button, lerp_color, pal, primary_button, rt, segmented, semibold, toggle, ts, tx};
use super::tracker_charts::{gained, rp_chart, session_of, won_ring};
use super::tracker_look::*;
use super::tracker_page::{best_queue, encounters_path, match_row, part_path, playlist_name, progress, waiting, Part, PLATFORMS};
use super::tracker_people::portrait;
use super::App;
use crate::lang::meant;
use crate::model::{Config, Player};
use crate::tracker::{self, Answer};
use crate::avatars;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

/// The ranked queues a profile's cards can be of: the playlist, and where its records are.
const QUEUES: [(&str, &str); 2] = [("ranked", "ranked_season_records"), ("ranked-solo", "ranked_solo_season_records")];

/// How the matches of a stretch of time went.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Went {
    matches: f64,
    won: f64,
    lost: f64,
    kills: f64,
    deaths: f64,
    rp: f64,
    /// Wins in a row when above nought, losses when below.
    streak: f64,
}

impl Went {
    /// Added up from the matches themselves, newest first.
    fn of<'a>(list: impl Iterator<Item = &'a Value>) -> Went {
        let mut w = Went::default();
        let mut running = true;
        for m in list {
            let me = &m["player_summary"];
            let outcome = me["outcome"].as_str().unwrap_or("");
            w.matches += 1.0;
            w.kills += tracker::n(&me["kills"]);
            w.deaths += tracker::n(&me["deaths"]);
            w.rp += session_of(m).and_then(gained).unwrap_or(0.0);
            let way = match outcome {
                "win" => 1.0,
                "loss" | "abandon" => -1.0,
                // A match nobody won neither makes a run nor ends one.
                _ => continue,
            };
            w.won += f64::from(way > 0.0);
            w.lost += f64::from(outcome == "loss");
            running &= w.streak * way >= 0.0;
            if running {
                w.streak += way;
            }
        }
        w
    }
}

/// The stretches of time the figures over the matches can be of.
const STRETCHES: [&str; 4] = ["Past 7 days", "Past 30 days", "Today", "Past 24 hours"];
/// Which of them is the last 24 hours. It comes first in the list.
const DAY_BACK: usize = 3;

/// Since when a stretch of time over the matches reaches, in seconds since 1970, with the
/// relay's address for its totals.
fn stretch(id: &str, window: usize, playlist: Option<&str>, now: i64) -> (i64, String) {
    let only = playlist.map(|p| format!("&playlist={p}")).unwrap_or_default();
    let date = |at: i64| format!("{}T{:02}:00:00Z", crate::health::day_of(at.max(0) as u64), at.rem_euclid(86_400) / 3600);
    // Whole days, so the question stays the same all day and is asked once. The last 24 hours go
    // back from this moment, and are asked for from the full hour before that.
    let (first, from) = match window {
        DAY_BACK => (now - 86_400, now - 86_400 - now.rem_euclid(3600)),
        _ => {
            let first = (now / 86_400 - [7, 30, 1][window.min(2)] + 1) * 86_400;
            (first, first)
        }
    };
    (first, format!("/profile/{id}/summary?end_date={}{only}&start_date={}", date((now / 86_400 + 1) * 86_400), date(from)))
}

/// Lights a button-like box under the pointer.
fn press(ui: &mut egui::Ui, r: Rect, salt: impl std::hash::Hash) -> egui::Response {
    ui.interact(r, ui.id().with(salt), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A figure and what it is, in one line, for the cards' small columns.
fn pair(ui: &mut egui::Ui, label: &str, value: String, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 17.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, ts(label), FontId::proportional(11.5), muted());
    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, value, FontId::new(14.5, display()), colour);
}

impl App {
    /// A player's page: the banner, the cards at the left and the open tab at the right.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tracker_person(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, answer: &Answer, who: &Player, me: bool) {
        self.tracker_banner(ui, cfg, config, answer.ready(), who, me);
        ui.add_space(GAP);
        if self.tracker.picking {
            self.versus_picker(ui, cfg, config, who);
        }
        let (true, Some(profile)) = (waiting(ui, answer), answer.ready()) else { return };
        if profile["hidden"].as_bool() == Some(true) {
            return note(ui, "This player has hidden their stats.", muted());
        }
        let Some(id) = profile["id"].as_str() else { return };
        // In a narrow window what the tab is about comes before the cards.
        let narrow = ui.available_width() < 860.0;
        let part = self.tracker.here.part;
        columns(ui, &[0.40, 1.0], 860.0, |ui, n| {
            if (n == 0) != narrow {
                self.tracker_side(ui, ctx, cfg, config, profile, id);
            } else {
                match part {
                    Part::Home | Part::Matches => self.part_matches(ui, ctx, cfg, config, profile, id, part == Part::Home),
                    Part::Seasons => self.part_seasons(ui, config, profile, id),
                    Part::Encounters => self.part_encounters(ui, ctx, cfg, config, id),
                    Part::Operators => self.tracker_operators(ui, ctx, config, profile, id),
                    Part::Maps => self.tracker_maps(ui, ctx, config, profile, id),
                }
            }
        });
    }

    /// Who this is, over their own picture softened into a backdrop, and the page's tabs.
    fn tracker_banner(&mut self, ui: &mut egui::Ui, cfg: &mut Config, config: Option<&Value>, known: Option<&Value>, who: &Player, me: bool) {
        const HIGH: f32 = 222.0;
        const PICTURE: f32 = 116.0;
        const TABS: f32 = 46.0;
        let season = tracker::current_season(config);
        let best = known.zip(season.as_deref()).and_then(|(p, s)| best_queue(p, s));
        let rank = best.and_then(|(r, _)| r["rank"].as_str()).unwrap_or("");
        let tier = if rank.is_empty() { faint() } else { rank_tint(config, rank) };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
        let card = pal().card;
        gradient(ui.painter(), rect, 14.0, |x, y| lerp_color(card, tier, 0.30 * (1.0 - y) * (0.4 + 0.6 * x)));
        if let Some(soft) = avatars::backdrop(ui.ctx(), &who.user_id, rect.width() / rect.height()) {
            egui::Image::from_texture((soft.id(), rect.size())).rounding(Rounding::same(14.0)).paint_at(ui, rect);
            // Darker towards the foot, where the words are.
            let veil = if pal().light { [0.55, 0.96] } else { [0.34, 0.95] };
            gradient(ui.painter(), rect, 14.0, |_, y| card.gamma_multiply(veil[0] + (veil[1] - veil[0]) * (y * 1.45).min(1.0)));
        }
        ui.painter().rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, lerp_color(line(), tier, 0.30)));

        let picture = Rect::from_min_size(pos2(rect.left() + 18.0, rect.bottom() - 22.0 - PICTURE), vec2(PICTURE, PICTURE));
        portrait(ui, picture, who, Some(tier));
        let left = picture.right() + 20.0;

        // What can be done with them, at the right, over the tabs.
        let foot = Rect::from_min_max(pos2(left, rect.bottom() - TABS), rect.max - vec2(14.0, 0.0));
        let row = Rect::from_min_max(pos2(left, foot.top() - 46.0), pos2(rect.right() - 18.0, foot.top() - 6.0));
        let mut r = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center)));
        r.spacing_mut().item_spacing.x = 10.0;
        roomy(&mut r);
        self.compare_button(&mut r, cfg, who, me);
        if r.add(ghost_button("Refresh")).on_hover_text(tx("Asks stats.cc again. Its own numbers change a minute or two after a match ends")).clicked() {
            tracker::forget(who);
        }
        if cfg.tracker.me().is_none() && r.add(ghost_button("Claim profile")).on_hover_text(tx("Remembers this player as you: the tracker opens on it from now on")).clicked() && cfg.tracker.claim(who) {
            self.tracker.viewing = None;
            self.tracker.show(cfg, who.clone());
        }
        let facts_end = r.min_rect().left() - 12.0;

        // What is seldom wanted, up in the corner.
        let corner = Rect::from_min_max(pos2(rect.center().x, rect.top() + 14.0), pos2(rect.right() - 18.0, rect.top() + 46.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(corner).layout(Layout::right_to_left(Align::Center)));
        c.spacing_mut().item_spacing.x = 10.0;
        roomy(&mut c);
        if !me {
            if c.add(ghost_button("Close")).clicked() {
                self.tracker.viewing = None;
            }
        } else if self.tracker.here.letting_go {
            // One profile is claimed at a time, so letting it go is asked twice.
            if c.add(ghost_button("Keep it")).clicked() {
                self.tracker.here.letting_go = false;
            }
            if c.add(primary_button("Unclaim")).clicked() {
                self.tracker.here.letting_go = false;
                self.tracker.versus = None;
                cfg.tracker.unclaim();
            }
            c.label(rt("Is this no longer you?").size(13.0).color(ink()));
        } else if quiet(&mut c, "Unclaim").on_hover_text(tx("You can claim one profile at a time. Unclaim this one to claim another")).clicked() {
            self.tracker.here.letting_go = true;
        }

        // Their name, their rank beside it, and when they played.
        let area = Rect::from_min_max(pos2(left, foot.top() - 84.0), pos2(rect.right() - 18.0, foot.top()));
        let mut l = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
        l.spacing_mut().item_spacing.y = 4.0;
        l.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let label = ui.label(din(plain(who.username.as_str())).size(31.0).color(ink()));
            let mut past: Vec<&str> = known.and_then(|p| p["username_history"].as_array()).into_iter().flatten().filter_map(|h| h["username"].as_str()).filter(|n| *n != who.username).collect();
            past.dedup();
            if !past.is_empty() {
                label.on_hover_text(tf!("Also known as {}", past.join(", ")));
            }
            if !rank.is_empty() {
                rank_badge(ui, config, rank, 32.0);
            }
            if known.is_some_and(|p| p["is_cheating_banned"].as_bool() == Some(true)) {
                chip(ui, ts("Banned for cheating"), loss());
            }
        });
        let facts = Rect::from_min_max(pos2(left, row.top()), pos2(facts_end, row.bottom()));
        let mut f = ui.new_child(egui::UiBuilder::new().max_rect(facts).layout(Layout::left_to_right(Align::Center)));
        f.set_clip_rect(facts.intersect(ui.clip_rect()));
        f.spacing_mut().item_spacing.x = 6.0;
        if let Some(p) = known {
            let mut fact = |label: &str, value: String| {
                f.label(rt(label).size(13.0).color(lerp_color(muted(), ink(), 0.3)));
                f.label(bold(plain(value)).size(13.0).color(ink()));
                f.add_space(10.0);
            };
            if let Some(at) = p["last_played_at"].as_str() {
                fact("Last played", tracker::ago(at));
            }
            if tracker::n(&p["views"]) > 0.0 {
                fact("Views", num(tracker::n(&p["views"])));
            }
            if let Some(at) = p["updated_at"].as_str() {
                // Said only where all of it fits.
                let said = tf!("updated {}", tracker::ago(at));
                if f.painter().layout_no_wrap(said.clone(), egui::FontId::proportional(13.0), muted()).size().x <= facts.right() - f.cursor().left() {
                    f.label(plain(said).size(13.0).color(muted()));
                }
            }
        }

        subtabs(ui, foot, &mut self.tracker.here.part, &[(Part::Home, meant("Home", "Home page")), (Part::Matches, "Matches"), (Part::Seasons, "Seasons"), (Part::Encounters, "Encounters"), (Part::Operators, "Operators"), (Part::Maps, "Maps")]);
    }

    /// The cards beside every tab: the account's other platforms, where the player stands in
    /// ranked, and the ranks they have held.
    fn tracker_side(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, profile: &Value, id: &str) {
        // The same person on each platform.
        let here = profile["platform"].as_str().unwrap_or("pc");
        let mut go = None;
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        ui.painter().rect(all, Rounding::same(10.0), pal().card, Stroke::new(1.0_f32, line()));
        let each = (all.width() - 8.0) / 3.0;
        for (i, (slug, name)) in PLATFORMS.iter().enumerate() {
            let r = Rect::from_min_size(all.min + vec2(4.0 + each * i as f32, 4.0), vec2(each, all.height() - 8.0));
            let there = profile["platform_profiles"].as_array().into_iter().flatten().find(|p| p["platform"].as_str() == Some(slug)).and_then(tracker::player_of);
            let on = *slug == here;
            let response = ui.interact(r, ui.id().with(("platform", i)), if there.is_some() { Sense::click() } else { Sense::hover() });
            let hot = there.is_some() && response.hovered();
            if on || hot {
                ui.painter().rect_filled(r, Rounding::same(8.0), if on { pal().accent_dim } else { pal().card_hi });
            }
            let colour = if on { accent() } else if there.is_some() { if hot { ink() } else { muted() } } else { muted().gamma_multiply(0.35) };
            marks::platform(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), colour, slug);
            match there {
                Some(p) => {
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tf!("{} on {}", p.username, *name)).clicked() {
                        go = Some(p);
                    }
                }
                None if !on => {
                    response.on_hover_text(tf!("No profile on {}", *name));
                }
                None => {}
            }
        }
        ui.add_space(10.0);
        if let Some(p) = go {
            return self.tracker.show(cfg, p);
        }

        self.side_ranked(ui, ctx, config, profile, id);
        self.side_ranks(ui, config, profile);
        if let Some((seen, ..)) = self.tracker_seen(config, profile, id) {
            self.block_daily(ui, &seen);
            self.block_names(ui, &seen);
        }
    }

    /// The season being played: the rank, how the matches went, the operators most played on
    /// each side, and how each playlist is going.
    fn side_ranked(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, id: &str) {
        let Some(season) = tracker::current_season(config) else { return };
        panel().inner_margin(egui::Margin::ZERO).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let pad = |ui: &mut egui::Ui, v: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
                egui::Frame::none().inner_margin(egui::Margin::symmetric(14.0, v)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    add(ui);
                });
            };
            let rule = |ui: &mut egui::Ui| {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, line()));
            };
            pad(ui, 9.0, &mut |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(super::theme::CTL_H);
                    ui.label(din(rt("Ranked")).size(super::theme::SECTION).color(ink()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Given from the right, as this side of the row is laid out.
                        segmented(ui, &mut self.tracker.queue, &[(1, "Solo/Duo"), (0, "Flex")]);
                    });
                });
            });
            rule(ui);
            let (playlist, records) = QUEUES[self.tracker.queue.min(1)];
            let record = &profile[records][season.as_str()];
            let t = tracker::totals(config, profile, &season, Some(playlist));
            pad(ui, 12.0, &mut |ui| {
                ui.label(rt("Current season").size(11.5).color(faint()));
                ui.add_space(8.0);
                let Some(rank) = record["rank"].as_str() else {
                    return note(ui, "No ranked matches this season.", muted());
                };
                let points = tracker::n(&record["rank_points"]);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    rank_badge(ui, config, rank, 48.0);
                    let words = (ui.available_width() - 48.0 - 76.0 - 20.0).max(60.0);
                    ui.allocate_ui_with_layout(vec2(words, 48.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(words);
                        two_lines(ui, bold(plain(tracker::name(config, "ranks", rank))).size(14.0).color(ink()), din(plain(tf!("{} RP", num(points)))).size(17.0).color(legible(rank_tint(config, rank))));
                    });
                    won_ring(ui, 48.0, t.wins, t.losses, t.matches);
                    ui.allocate_ui_with_layout(vec2(76.0, 51.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        pair(ui, "K/D", format!("{:.2}", t.kd()), kd_colour(t.kd()));
                        pair(ui, meant("Won", "Matches won, short"), format!("{:.0}%", t.win_rate()), rate_colour(t.win_rate()));
                        pair(ui, meant("HS", "Headshots, short"), format!("{:.0}%", t.headshot_rate()), ink());
                    });
                });
                if let Some((share, to_go, next)) = progress(config, &season, rank, points) {
                    ui.add_space(10.0);
                    bar(ui, ui.available_width(), share, rank_tint(config, rank));
                    ui.add_space(3.0);
                    ui.label(plain(tf!("{} RP to {}", num(to_go), tracker::name(config, "ranks", next))).size(12.0).color(muted()));
                }
            });

            // The attacker and the defender played most, from the same answer the operators' tab shows.
            let operators = tracker::get(ctx, &part_path(id, "operators", Some(&season), None, None));
            if let Some(list) = operators.ready().and_then(Value::as_array) {
                let most = |side: &str| list.iter().filter(|o| tracker::n(&o["rounds_played"]) > 0.0 && config.and_then(|c| c["operators"][o["operator"].as_str().unwrap_or("")]["side"].as_str()) == Some(side)).max_by(|a, b| tracker::n(&a["rounds_played"]).total_cmp(&tracker::n(&b["rounds_played"])));
                let both = [most("attacker"), most("defender")];
                if both.iter().any(Option::is_some) {
                    rule(ui);
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0_f32, line()));
                    for (n, o) in both.into_iter().enumerate() {
                        let Some(o) = o else { continue };
                        let slug = o["operator"].as_str().unwrap_or("");
                        let half = Rect::from_min_size(pos2(r.left() + r.width() / 2.0 * n as f32, r.top()), vec2(r.width() / 2.0, r.height()));
                        let icon = Rect::from_center_size(pos2(half.left() + 32.0, half.center().y), vec2(38.0, 38.0));
                        let tint = tracker::colour(config, "operators", slug).map_or_else(accent, rgb);
                        paint_operator(ui, icon, slug, tint);
                        let won = tracker::share(tracker::n(&o["wins"]), tracker::n(&o["wins"]) + tracker::n(&o["losses"]));
                        let words = half.with_min_x(icon.right() + 8.0);
                        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
                        two_lines(&mut c, bold(plain(tracker::name(config, "operators", slug))).size(13.0).color(ink()), plain(format!("{}  {won:.0}%", tf!("{} rounds", num(tracker::n(&o["rounds_played"]))))).size(11.5).color(muted()));
                        if press(ui, half, ("top-operator", n)).on_hover_text(tf!("{} rounds, {} won", num(tracker::n(&o["rounds_played"])), format!("{won:.0}%"))).clicked() {
                            self.tracker.here.part = Part::Operators;
                        }
                    }
                }
            }

            // Every playlist of the season, each the way to its matches.
            let mut played: Vec<(String, tracker::Totals)> = Vec::new();
            for mode in profile["season_mode_records"][season.as_str()].as_object().into_iter().flatten().map(|m| m.0) {
                let Some(p) = config.and_then(|c| c["modes"][mode.as_str()]["playlist"].as_str()) else { continue };
                if !played.iter().any(|(have, _)| have == p) {
                    played.push((p.to_string(), tracker::totals(config, profile, &season, Some(p))));
                }
            }
            played.sort_by(|a, b| b.1.matches.total_cmp(&a.1.matches));
            if !played.is_empty() {
                rule(ui);
                pad(ui, 6.0, &mut |ui| {
                    let across = ui.available_width();
                    let line_of = |ui: &mut egui::Ui, sense: Sense| ui.allocate_exact_size(vec2(across, 28.0), sense);
                    let columns = |r: Rect| [r.right() - 80.0, r.right() - 20.0];
                    let (r, _) = line_of(ui, Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, ts("Playlist"), FontId::proportional(12.0), faint());
                    for (x, text) in columns(r).into_iter().zip(["K/D", "Won"]) {
                        ui.painter().text(pos2(x, r.center().y), Align2::RIGHT_CENTER, ts(if text == "Won" { meant("Won", "Matches won, short") } else { text }), FontId::proportional(12.0), faint());
                    }
                    for (p, t) in played.iter().take(6) {
                        let (r, response) = line_of(ui, Sense::click());
                        if response.hovered() {
                            ui.painter().rect_filled(r.expand2(vec2(6.0, 0.0)), Rounding::same(6.0), pal().card_hi);
                        }
                        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, playlist_name(config, p), FontId::new(13.0, semibold()), ink());
                        for (x, (text, colour)) in columns(r).into_iter().zip([(format!("{:.2}", t.kd()), kd_colour(t.kd())), (format!("{:.0}%", t.win_rate()), rate_colour(t.win_rate()))]) {
                            ui.painter().text(pos2(x, r.center().y), Align2::RIGHT_CENTER, text, FontId::new(14.5, display()), colour);
                        }
                        let tip = r.right_center() - vec2(5.0, 0.0);
                        ui.painter().add(egui::Shape::line(vec![tip + vec2(-2.0, -4.0), tip + vec2(2.0, 0.0), tip + vec2(-2.0, 4.0)], Stroke::new(1.4_f32, faint())));
                        if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tf!("{} matches", num(t.matches))).clicked() {
                            self.tracker.here.part = Part::Matches;
                            self.tracker.here.match_playlist = Some(p.clone());
                            self.tracker.here.older = 0;
                        }
                    }
                });
            }
        });
        ui.add_space(GAP);
    }

    /// The rank of every season in the queue chosen: the highest it reached or where it ended.
    fn side_ranks(&mut self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value) {
        let (playlist, records) = QUEUES[self.tracker.queue.min(1)];
        let seasons = tracker::seasons_of(config, profile);
        let (rank_key, points_key) = if self.tracker.final_ranks { ("rank", "rank_points") } else { ("max_rank", "max_rank_points") };
        let held: Vec<(&String, &Value)> = seasons.iter().map(|s| (s, &profile[records][s.as_str()])).filter(|(_, r)| r[rank_key].is_string() && tracker::n(&r[points_key]) > 0.0).collect();
        if held.is_empty() {
            return;
        }
        panel().inner_margin(egui::Margin { left: 0.0, right: 0.0, top: 0.0, bottom: 4.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::Frame::none().inner_margin(egui::Margin::symmetric(14.0, 9.0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(super::theme::CTL_H);
                    ui.label(din(rt("Ranks")).size(super::theme::SECTION).color(ink()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        segmented(ui, &mut self.tracker.final_ranks, &[(true, meant("Final", "Rank at the end of a season")), (false, meant("Highest", "Highest rank of a season"))]);
                    });
                });
            });
            let shown = if self.tracker.every_rank { held.len() } else { 5 };
            for (season, record) in held.iter().take(shown) {
                let t = tracker::totals(config, profile, season, Some(playlist));
                let tint = season_tint(config, season);
                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, line()));
                let card = pal().card;
                let hot = response.hovered();
                gradient(ui.painter(), r.with_min_y(r.top() + 1.0), 0.0, |x, _| lerp_color(if hot { pal().card_hi } else { card }, tint, 0.16 * (1.0 - x / 0.7).max(0.0)));
                ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0.0, 1.0), vec2(3.0, r.height() - 1.0)), Rounding::ZERO, tint);
                let rank = record[rank_key].as_str().unwrap_or("");
                paint_rank(ui, Rect::from_center_size(pos2(r.left() + 34.0, r.center().y), vec2(38.0, 38.0)), rank, Color32::WHITE);
                let words = Rect::from_min_max(pos2(r.left() + 62.0, r.top()), pos2(r.right() - 96.0, r.bottom()));
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
                two_lines(&mut c, bold(plain(tracker::name(config, "seasons", season))).size(13.0).color(legible(tint)), plain(format!("{}   {}", tracker::name(config, "ranks", rank), num(tracker::n(&record[points_key])))).size(12.0).color(muted()));
                let figures = Rect::from_min_max(pos2(r.right() - 88.0, r.top() + 11.0), pos2(r.right() - 14.0, r.bottom()));
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(figures).layout(Layout::top_down(Align::Min)));
                c.spacing_mut().item_spacing.y = 0.0;
                pair(&mut c, "K/D", format!("{:.2}", t.kd()), kd_colour(t.kd()));
                pair(&mut c, meant("Won", "Matches won, short"), format!("{:.0}%", t.win_rate()), rate_colour(t.win_rate()));
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}   {}", season_code(config, season), tf!("{} matches", num(t.matches)))).clicked() {
                    self.tracker.here.part = Part::Seasons;
                    self.tracker.here.season = Some((*season).clone());
                }
            }
            if held.len() > 5 {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    if quiet(ui, if self.tracker.every_rank { "Show fewer" } else { "Show every season" }).clicked() {
                        self.tracker.every_rank = !self.tracker.every_rank;
                    }
                });
                ui.add_space(6.0);
            }
        });
        ui.add_space(GAP);
    }

    /// A list to choose a playlist from, among those the player has anything in.
    pub(super) fn playlist_list(ui: &mut egui::Ui, salt: &str, width: f32, config: Option<&Value>, profile: &Value, chosen: &mut Option<String>) -> bool {
        let before = chosen.clone();
        let mut played: Vec<String> = profile["season_mode_records"].as_object().into_iter().flatten().flat_map(|(_, modes)| modes.as_object().into_iter().flatten().map(|m| m.0)).filter_map(|m| config?["modes"][m.as_str()]["playlist"].as_str().map(str::to_string)).collect();
        let order = |p: &String| config.map_or(0.0, |c| tracker::n(&c["playlists"][p.as_str()]["priority"]));
        played.sort_by(|a, b| order(a).total_cmp(&order(b)).then_with(|| a.cmp(b)));
        played.dedup();
        egui::ComboBox::from_id_salt(salt).width(width).selected_text(chosen.as_deref().map_or_else(|| rt("All playlists"), |p| plain(playlist_name(config, p)))).show_ui(ui, |ui| {
            if ui.selectable_label(chosen.is_none(), rt("All playlists")).clicked() {
                *chosen = None;
            }
            for p in played {
                if ui.selectable_label(chosen.as_ref() == Some(&p), plain(playlist_name(config, &p))).clicked() {
                    *chosen = Some(p);
                }
            }
        });
        *chosen != before
    }

    /// The home of a player's page, with the rank points of the season over the latest matches,
    /// or every match there is.
    #[allow(clippy::too_many_arguments)]
    fn part_matches(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, profile: &Value, id: &str, home: bool) {
        let (queue, _) = QUEUES[self.tracker.queue.min(1)];
        let sessions = |queue: &str| if queue == "ranked" { format!("/profile/{id}/sessions") } else { format!("/profile/{id}/sessions?playlist={queue}") };
        if home {
            let answer = tracker::get(ctx, &sessions(queue));
            panel().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(din(rt("Rank points this season")).size(super::theme::SECTION).color(ink()));
                    ui.label(plain(playlist_name(config, queue)).size(12.5).color(faint()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if quiet(ui, if self.tracker.tall_chart { "Smaller" } else { "Larger" }).clicked() {
                            self.tracker.tall_chart = !self.tracker.tall_chart;
                        }
                    });
                });
                ui.add_space(8.0);
                match answer.ready().and_then(Value::as_array) {
                    Some(list) => rp_chart(ui, config, &tracker::current_season(config).unwrap_or_default(), list, if self.tracker.tall_chart { 380.0 } else { 220.0 }),
                    None => {
                        waiting(ui, &answer);
                    }
                }
            });
            ui.add_space(GAP);
        }

        // Which matches.
        ui.horizontal(|ui| {
            roomy(ui);
            let room = ui.available_width() - 200.0;
            if Self::playlist_list(ui, "match-playlist", room.clamp(150.0, 420.0), config, profile, &mut self.tracker.here.match_playlist) {
                self.tracker.here.older = 0;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if home {
                    if ui.add(ghost_button("View all matches")).clicked() {
                        self.tracker.here.part = Part::Matches;
                        self.tracker.here.open_match = None;
                    }
                } else {
                    segmented(ui, &mut self.tracker.here.match_kind, &[(2, meant("Lost", "Matches lost")), (1, meant("Won", "Wins")), (0, "All")]);
                }
            });
        });
        ui.add_space(8.0);

        // The latest ones, and as many pages of older ones as were asked for.
        let playlist = self.tracker.here.match_playlist.clone();
        let only = playlist.as_deref().map(|p| format!("&playlist={p}")).unwrap_or_default();
        let first = tracker::get(ctx, &format!("/profile/{id}/matches?limit=20{only}"));
        let mut list: Vec<Value> = match first.ready().and_then(Value::as_array) {
            Some(l) => l.clone(),
            None => {
                waiting(ui, &first);
                return;
            }
        };
        let mut more = list.len() >= 20;
        let mut asking = None;
        if !home {
            for _ in 0..self.tracker.here.older {
                let Some(last) = list.last().and_then(|m| m["id"].as_str()).filter(|_| more) else { break };
                let page = tracker::get(ctx, &format!("/profile/{id}/matches?before={last}&limit=20{only}"));
                let Some(l) = page.ready().and_then(Value::as_array) else {
                    asking = Some(page);
                    break;
                };
                more = l.len() >= 20;
                list.extend(l.iter().cloned());
            }
        }
        if list.is_empty() {
            return note(ui, "stats.cc has no matches for this player yet.", muted());
        }

        // How a stretch of them went. The matches at hand say it when they reach back far
        // enough; only otherwise is stats.cc asked to add them up.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let (since, path) = stretch(id, self.tracker.window, playlist.as_deref(), now);
        let ended = |m: &Value| tracker::seconds_of(m["ended_at"].as_str().unwrap_or("")).unwrap_or(0);
        let whole = list.len() < 20 || list.last().is_some_and(|m| ended(m) < since);
        let went = if whole {
            Some(Went::of(list.iter().filter(|m| ended(m) >= since)))
        } else {
            // The rank points come from the season's own list, which tells a gain from the match
            // that placed the player and so "gave" every point they start with.
            let board = if playlist.as_deref() == Some("ranked-solo") { "ranked-solo" } else { "ranked" };
            let moves = matches!(playlist.as_deref(), None | Some("ranked" | "ranked-solo"));
            let points = moves.then(|| tracker::get(ctx, &sessions(board)));
            let sum = tracker::get(ctx, &path);
            sum.ready().filter(|_| !matches!(points, Some(Answer::Loading))).map(|s| {
                let g = |k: &str| tracker::n(&s[k]);
                let rp = points.as_ref().and_then(|p| p.ready()).and_then(Value::as_array).map(|l| l.iter().filter(|s| tracker::seconds_of(s["created_at"].as_str().unwrap_or("")).is_some_and(|at| at >= since)).filter_map(gained).sum());
                Went { matches: g("matches"), won: g("wins"), lost: g("losses"), kills: g("kills"), deaths: g("deaths"), rp: rp.unwrap_or(g("rank_points_delta")), streak: g("streak") }
            })
        };
        let said = |f: &dyn Fn(&Went) -> (String, Color32)| went.as_ref().map_or_else(|| ("\u{2026}".to_string(), ink()), |w| if w.matches > 0.0 { f(w) } else { ("\u{2013}".to_string(), ink()) });
        let cells = [
            ("Matches", said(&|w| (num(w.matches), ink()))),
            ("Streak", said(&|w| (if w.streak >= 0.0 { tf!("{} won", num(w.streak)) } else { tf!("{} lost", num(-w.streak)) }, way_colour(w.streak)))),
            ("Rank points", said(&|w| (signed(w.rp), way_colour(w.rp)))),
            ("Win rate", said(&|w| (format!("{:.0}%", tracker::share(w.won, w.matches)), rate_colour(tracker::share(w.won, w.matches))))),
            ("K/D", said(&|w| (format!("{:.2}", tracker::ratio(w.kills, w.deaths)), kd_colour(tracker::ratio(w.kills, w.deaths))))),
            ("Kills per match", said(&|w| (format!("{:.1}", tracker::ratio(w.kills, w.matches)), ink()))),
        ]
        .map(|(label, (value, colour))| (label, value, colour));
        let window = &mut self.tracker.window;
        let longest = STRETCHES.iter().map(|name| ui.painter().layout_no_wrap(ts(name), egui::FontId::proportional(13.5), ink()).size().x).fold(0.0, f32::max);
        strip(ui, (longest + 66.0).max(150.0), |ui| {
            roomy(ui);
            egui::ComboBox::from_id_salt("match-window").width(ui.available_width() - 4.0).selected_text(rt(STRETCHES[(*window).min(DAY_BACK)])).show_ui(ui, |ui| {
                for n in [DAY_BACK, 0, 1, 2] {
                    if ui.selectable_label(*window == n, rt(STRETCHES[n])).clicked() {
                        *window = n;
                    }
                }
            });
        }, &cells);
        ui.add_space(GAP);

        // The matches, under the day they were played.
        let kind = if home { 0 } else { self.tracker.here.match_kind };
        let shown: Vec<&Value> = list.iter().filter(|m| match (kind, m["player_summary"]["outcome"].as_str().unwrap_or("")) { (1, o) => o == "win", (2, o) => o == "loss" || o == "abandon", _ => true }).take(if home { 10 } else { usize::MAX }).collect();
        if shown.is_empty() {
            note(ui, "None of the matches listed so far.", muted());
            ui.add_space(GAP);
        }
        let (today, yesterday) = (tracker::local_day(now), tracker::local_day(now - 86_400));
        let mut at = 0;
        while at < shown.len() {
            let day = tracker::local_day(ended(shown[at]));
            let end = shown[at..].iter().position(|m| tracker::local_day(ended(m)) != day).map_or(shown.len(), |n| at + n);
            let group = &shown[at..end];
            at = end;
            let w = Went::of(group.iter().copied());
            let (weekday, date) = tracker::day_words(&day);
            let weekday = if day == today { ts("Today") } else if day == yesterday { ts("Yesterday") } else { weekday };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(din(plain(weekday)).size(18.0).color(ink()));
                ui.label(plain(date).size(13.0).color(muted()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w.rp != 0.0 {
                        chip(ui, tf!("{} RP", signed(w.rp)), way_colour(w.rp));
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
                let Some(match_id) = m["id"].as_str() else { continue };
                let open = !home && self.tracker.here.open_match.as_deref() == Some(match_id);
                if match_row(ui, config, m, open).clicked() {
                    self.tracker.here.open_match = (!open).then(|| match_id.to_string());
                    self.tracker.here.part = Part::Matches;
                }
                if open {
                    let tint = outcome_colour(m["player_summary"]["outcome"].as_str().unwrap_or(""));
                    ui.add_space(4.0);
                    panel().stroke(Stroke::new(1.0_f32, lerp_color(line(), tint, 0.5))).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.tracker_match(ui, ctx, cfg, config, match_id, id);
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(6.0);
            }
            ui.add_space(10.0);
        }
        match asking {
            Some(page) => {
                waiting(ui, &page);
            }
            None if home || more => {
                ui.horizontal(|ui| {
                    if ui.add(ghost_button(if home { "View all matches" } else { "Show older matches" })).clicked() {
                        if home {
                            self.tracker.here.part = Part::Matches;
                            self.tracker.here.open_match = None;
                        } else {
                            self.tracker.here.older += 1;
                        }
                    }
                });
            }
            None => note(ui, "That is every match stats.cc has for this player.", faint()),
        }
        ui.add_space(GAP);
    }

    /// Every season in a table, and one of them opened up under it.
    fn part_seasons(&mut self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value, id: &str) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            labelled(ui, "Playlist", |ui| {
                Self::playlist_list(ui, "season-playlist", 190.0, config, profile, &mut self.tracker.here.season_playlist);
            });
            ui.vertical(|ui| {
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    toggle(ui, &mut self.tracker.hide_empty);
                    ui.label(rt("Hide seasons without a match").size(13.0).color(muted()));
                });
            });
        });
        ui.add_space(10.0);
        let playlist = self.tracker.here.season_playlist.clone();
        let played = tracker::seasons_of(config, profile);
        let now = crate::health::today();
        // Every season there has been, the player's own among them, newest first.
        let started = |s: &str| config.and_then(|c| c["seasons"][s]["started_at"].as_str()).unwrap_or("").to_string();
        let mut seasons: Vec<String> = config.and_then(|c| c["seasons"].as_object()).into_iter().flatten().map(|s| s.0.clone()).filter(|s| !started(s).is_empty() && started(s).as_str() <= now.as_str()).collect();
        seasons.extend(played.iter().filter(|s| !seasons.contains(s)).cloned().collect::<Vec<_>>());
        seasons.sort_by_key(|s| std::cmp::Reverse(started(s)));
        let records: &[&str] = match playlist.as_deref() {
            None => &["ranked_season_records", "ranked_solo_season_records", "legend_season_records"],
            Some("ranked") => &["ranked_season_records"],
            Some("ranked-solo") => &["ranked_solo_season_records"],
            Some("legend-division") => &["legend_season_records"],
            _ => &[],
        };
        let current = tracker::current_season(config);
        let chosen = self.tracker.here.season.clone().filter(|s| played.contains(s)).or_else(|| current.filter(|s| played.contains(s))).or_else(|| played.first().cloned());
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            use Side::{Left, Right};
            let more = if ui.available_width() >= 860.0 { 1.0 } else { 0.0 };
            let w = cols(ui.available_width(), &[("Season", 2.1, Left), ("Highest rank", 1.75, Left), ("K/D", 0.7, Right), ("Kills", 0.8, Right), ("Deaths", 0.8, Right), ("Win rate", 0.85, Right), ("Wins", 0.75, Right), ("Losses", 0.75, Right), ("Matches", 0.85 * more, Right), ("Headshots", 1.0 * more, Right)]);
            header(ui, &w, None, |_| false);
            for s in &seasons {
                let t = tracker::totals(config, profile, s, playlist.as_deref());
                let peak = records.iter().map(|k| &profile[*k][s.as_str()]).filter(|r| r["max_rank"].is_string()).max_by(|a, b| tracker::n(&a["max_rank_points"]).total_cmp(&tracker::n(&b["max_rank_points"])));
                let empty = t.matches == 0.0 && peak.is_none();
                if empty && self.tracker.hide_empty {
                    continue;
                }
                let tint = season_tint(config, s);
                let open = chosen.as_deref() == Some(s);
                // The wash is drawn first, under the row's own hairline and light.
                let at = ui.cursor().min;
                let area = Rect::from_min_size(at, vec2(ui.available_width(), 52.0));
                if !empty {
                    let card = pal().card;
                    gradient(ui.painter(), area, 0.0, |x, _| lerp_color(card, tint, 0.24 * (1.0 - x / 0.55).max(0.0)));
                }
                let response = row(ui, &w, 52.0, open.then(|| accent().gamma_multiply(0.12)), |r| {
                    let dim = if empty { faint() } else { ink() };
                    r.cell(|ui| two_lines(ui, bold(plain(tracker::name(config, "seasons", s))).size(14.0).color(dim), plain(season_code(config, s)).size(12.0).color(faint())));
                    r.cell(|ui| match peak {
                        Some(p) => {
                            let rank = p["max_rank"].as_str().unwrap_or("");
                            rank_badge(ui, config, rank, 34.0);
                            two_lines(ui, plain(tracker::name(config, "ranks", rank)).size(13.5).color(ink()), plain(tf!("{} RP", num(tracker::n(&p["max_rank_points"])))).size(12.0).color(muted()));
                        }
                        None => {
                            ui.label(plain("\u{2013}").color(faint()));
                        }
                    });
                    if t.matches == 0.0 {
                        for _ in 0..8 {
                            r.text("\u{2013}", faint());
                        }
                        return;
                    }
                    r.strong(format!("{:.2}", t.kd()), kd_colour(t.kd()));
                    r.text(num(t.kills), ink());
                    r.text(num(t.deaths), muted());
                    r.strong(format!("{:.0}%", t.win_rate()), rate_colour(t.win_rate()));
                    r.text(num(t.wins), ink());
                    r.text(num(t.losses), muted());
                    r.text(num(t.matches), ink());
                    r.text(format!("{:.0}%", t.headshot_rate()), ink());
                });
                if !empty && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tracker.here.season = Some(s.clone());
                }
            }
        });
        ui.add_space(GAP);
        // The one pressed in the table, in full.
        let Some(chosen) = chosen else { return };
        if let Some(seen) = self.tracker_season(config, profile, id, &chosen, playlist) {
            self.block_season(ui, &seen);
            self.block_ladder(ui, &seen);
        }
    }

    /// Who the player has shared matches with, on their side or the other.
    fn part_encounters(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, id: &str) {
        ui.horizontal(|ui| {
            segmented(ui, &mut self.tracker.encounters, &[(0, "Played with"), (1, "Played against"), (2, "All")]);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(rt("Three matches or more over the last 90 days").size(12.5).color(faint())).truncate());
            });
        });
        ui.add_space(10.0);
        let kind = ["team", "enemy", ""][self.tracker.encounters.min(2)];
        let answer = tracker::get(ctx, &encounters_path(id, kind));
        if !waiting(ui, &answer) {
            return;
        }
        let Some(list) = answer.ready().and_then(Value::as_array) else { return };
        if list.is_empty() {
            note(ui, "Nobody has been in three of this player's matches lately.", muted());
            ui.add_space(GAP);
            return;
        }
        let mut open = None;
        let across = if ui.available_width() >= 560.0 { 2 } else { 1 };
        let gap = 8.0;
        let wide = (ui.available_width() - gap * (across as f32 - 1.0)) / across as f32;
        for some in list.chunks(across) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for e in some {
                    let Some(p) = tracker::player_of(&e["profile"]) else {
                        ui.allocate_exact_size(vec2(wide, 66.0), Sense::hover());
                        continue;
                    };
                    let (r, response) = ui.allocate_exact_size(vec2(wide, 66.0), Sense::click());
                    let hot = response.hovered();
                    ui.painter().rect(r, Rounding::same(10.0), if hot { pal().card_hi } else { pal().card }, Stroke::new(1.0_f32, line()));
                    // Whichever ranked queue they have more points in.
                    let (season, record) = [("ranked_season_record", "ranked_season_mode_record"), ("ranked_solo_season_record", "ranked_solo_season_mode_record")].map(|(a, b)| (&e["profile"][a], &e["profile"][b])).into_iter().max_by(|a, b| tracker::n(&a.0["rank_points"]).total_cmp(&tracker::n(&b.0["rank_points"]))).unwrap_or((&Value::Null, &Value::Null));
                    let rank = season["rank"].as_str().unwrap_or("");
                    let picture = Rect::from_center_size(pos2(r.left() + 36.0, r.center().y - 2.0), vec2(48.0, 48.0));
                    portrait(ui, picture, &p, Some(if rank.is_empty() { line() } else { rank_tint(config, rank) }));

                    // How many matches, in a box of its own at the end.
                    let count = Rect::from_min_max(pos2(r.right() - 52.0, r.top() + 1.0), r.max - vec2(1.0, 1.0));
                    ui.painter().rect_filled(count, Rounding { ne: 9.0, se: 9.0, ..Rounding::ZERO }, pal().inset);
                    ui.painter().text(count.center(), Align2::CENTER_CENTER, num(tracker::n(&e["count"])), FontId::new(19.0, display()), ink());
                    let end = count.left() - 12.0;
                    let mut taken = 0.0_f32;
                    if let Some(rp) = e["rank_points_delta"].as_f64() {
                        taken = taken.max(ui.painter().text(pos2(end, r.center().y - 10.0), Align2::RIGHT_CENTER, tf!("{} RP", signed(rp)), FontId::new(14.5, display()), way_colour(rp)).width());
                    }
                    if record.is_object() {
                        let said = format!("{:.2} K/D  {:.0}%", tracker::n(&record["kd"]), tracker::n(&record["wr"]));
                        taken = taken.max(ui.painter().text(pos2(end, r.center().y + 10.0), Align2::RIGHT_CENTER, said, FontId::proportional(12.0), muted()).width());
                    }
                    let words = Rect::from_min_max(pos2(picture.right() + 12.0, r.top()), pos2(end - taken - 8.0, r.bottom()));
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
                    c.set_clip_rect(words.intersect(ui.clip_rect()));
                    two_lines(&mut c, bold(plain(p.username.as_str())).size(14.0).color(ink()), plain(tracker::ago(e["last_played_at"].as_str().unwrap_or(""))).size(12.0).color(muted()));
                    let mut told = tf!("{} matches", num(tracker::n(&e["count"])));
                    if let Some(rp) = e["rank_points_delta"].as_f64() {
                        told.push_str(&format!("\n{}", tf!("{} rank points over {} of them", signed(rp), num(tracker::n(&e["rank_points_matches"])))));
                    }
                    if record.is_object() {
                        told.push_str(&format!("\n{}", tf!("Their own season: {} K/D, {} won", format!("{:.2}", tracker::n(&record["kd"])), format!("{:.0}%", tracker::n(&record["wr"])))));
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(told).clicked() {
                        open = Some(p);
                    }
                }
            });
            ui.add_space(gap);
        }
        ui.add_space(GAP - gap);
        if let Some(p) = open {
            self.tracker.show(cfg, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(outcome: &str, delta: i32, points: i32) -> Value {
        json!({ "player_summary": { "outcome": outcome, "kills": 6, "deaths": 4 }, "ranked_session": { "rank_points_delta": delta, "rank_points": points } })
    }

    #[test]
    fn a_stretch_of_matches_adds_up() {
        // Newest first; the oldest is the match that placed the player.
        let list = [m("win", 40, 2680), m("cancel", 0, 2640), m("win", 40, 2640), m("abandon", -30, 2600), m("win", 2630, 2630)];
        let w = Went::of(list.iter());
        assert_eq!((w.matches, w.won, w.lost, w.rp, w.streak), (5.0, 3.0, 0.0, 50.0, 2.0));
        let w = Went::of(list[3..].iter());
        assert_eq!((w.streak, w.rp), (-1.0, -30.0));
        assert_eq!(Went::of(std::iter::empty()), Went::default());
    }

    #[test]
    fn a_stretch_is_whole_days() {
        // 24 December 2026, a little past noon.
        let now = 1_798_113_900 + 86_400 / 2;
        let day = crate::health::day_of(now as u64);
        let (since, path) = stretch("x", 0, Some("ranked"), now);
        assert_eq!(since % 86_400, 0);
        assert_eq!(crate::health::day_of(since as u64 + 6 * 86_400), day);
        assert!(path.starts_with("/profile/x/summary?end_date=") && path.contains("&playlist=ranked&start_date="), "{path}");
        // The same question an hour later, so it is asked once.
        assert_eq!(stretch("x", 0, Some("ranked"), now - now % 86_400), stretch("x", 0, Some("ranked"), now - now % 86_400 + 3600));
    }

    #[test]
    fn the_past_24_hours_reach_over_midnight() {
        assert_eq!(STRETCHES[DAY_BACK], "Past 24 hours");
        // Twenty past two in the morning: "today" began two hours ago, this stretch a day ago.
        let now = 1_798_113_900 / 86_400 * 86_400 + 2 * 3600 + 20 * 60;
        let (since, path) = stretch("x", DAY_BACK, None, now);
        assert_eq!((now - since, now - stretch("x", 2, None, now).0), (86_400, 2 * 3600 + 20 * 60));
        let yesterday = crate::health::day_of(now as u64 - 86_400);
        assert!(path.ends_with(&format!("&start_date={yesterday}T02:00:00Z")), "{path}");
        // Asked once an hour at most, not every second.
        assert_eq!(path, stretch("x", DAY_BACK, None, now + 600).1);
        assert_ne!(path, stretch("x", DAY_BACK, None, now + 3600).1);
    }
}
