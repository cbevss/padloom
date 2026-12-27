//! A player's own page on the Tracker tab, yours or anyone's: the banner with their picture and
//! the page's tabs, the cards beside every tab, and the overview, matches, seasons and linked
//! accounts. Whom they met is in `tracker_met`, their operators and maps in `tracker_tables`.

use super::marks;
use super::theme::{display, ghost_button, lerp_color, pal, primary_button, rt, segmented, semibold, toggle, ts, tx};
use super::tracker_charts::{day_chart, ring, rp_chart, won_ring};
use super::tracker_details::{of_side, sum_of};
use super::tracker_filters::{self as filters, newest};
use super::tracker_look::*;
use super::tracker_met::older;
use super::tracker_nav::{in_sight, trail, Place};
use super::tracker_page::{best_queue, part_path, playlist_name, progress, waiting, Detail, Part, Pick, Seen, PLATFORMS};
use super::tracker_peak::{highest, season_end, season_high, Held};
use super::tracker_people::portrait;
use super::tracker_spans::{damage_a_round, day_at, now, Span, Went};
use super::tracker_sums::{sessions_path, Listed, Scope, Told};
use super::tracker_tables::{kd_of, won_of};
use super::App;
use super::veil;
use crate::lang::meant;
use crate::model::{Config, Player};
use crate::tracker::{self, Answer};
use crate::avatars;
use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Rounding, Sense, Stroke};
use serde_json::Value;

/// The ranked queues a profile's cards can be of: the playlist, and where its records are.
const QUEUES: [(&str, &str); 2] = [("ranked", "ranked_season_records"), ("ranked-solo", "ranked_solo_season_records")];

/// A figure and what it is, in one line, for the cards' small columns.
fn pair(ui: &mut egui::Ui, label: &str, value: String, colour: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 17.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, ts(label), FontId::proportional(11.5), muted());
    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, value, FontId::new(14.5, display()), colour);
}

/// What you want to remember about somebody: it is under their name on the Siege scoreboard.
fn side_note(ui: &mut egui::Ui, id: &str, name: &str) {
    use crate::board::known;
    let key = egui::Id::new(("siege-note", id));
    let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| known::note(id).map(|n| n.text).unwrap_or_default());
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        head(ui, "Your note", None);
        let field = egui::TextEdit::singleline(&mut text).hint_text(rt("Add a note").color(faint())).margin(egui::Margin::symmetric(10.0, 7.0)).desired_width(f32::INFINITY).char_limit(known::LONGEST);
        if ui.add(field).lost_focus() {
            known::set_note(id, name, &text);
        }
        ui.add_space(4.0);
        ui.label(rt("Shown under their name on the Siege scoreboard. Only you can see it.").size(12.0).color(muted()));
    });
    ui.add_space(GAP);
    ui.data_mut(|d| d.insert_temp(key, text));
}

/// One side of the game in a row: how its rounds go, and the operator played most on it.
fn side_row(ui: &mut egui::Ui, config: Option<&Value>, title: &str, sum: &Value, most: &Value) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(r, Rounding::ZERO, pal().card_hi);
    }
    ring_focus(ui, &response, r.shrink(2.0), 6.0);
    let slug = most["operator"].as_str().unwrap_or("");
    let icon = Rect::from_center_size(pos2(r.left() + 34.0, r.center().y), vec2(38.0, 38.0));
    paint_operator(ui, icon, slug, tracker::colour(config, "operators", slug).map_or_else(accent, rgb));
    let figures = Rect::from_min_max(pos2(r.right() - 88.0, r.top() + 11.0), pos2(r.right() - 14.0, r.bottom()));
    let words = Rect::from_min_max(pos2(icon.right() + 9.0, r.top()), pos2(figures.left() - 6.0, r.bottom()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
    let name = tracker::name(config, "operators", slug);
    two_lines(&mut c, bold(rt(title)).size(13.5).color(ink()), plain(tf!("mostly {}", name)).size(12.0).color(muted()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(figures).layout(Layout::top_down(Align::Min)));
    c.spacing_mut().item_spacing.y = 0.0;
    let dash = || "\u{2013}".to_string();
    pair(&mut c, "K/D", kd_of(sum).map_or_else(dash, |v| format!("{v:.2}")), kd_of(sum).map_or_else(faint, kd_colour));
    pair(&mut c, meant("Won", "Matches won, short"), won_of(sum).map_or_else(dash, |v| format!("{v:.0}%")), won_of(sum).map_or_else(faint, rate_colour));
    let told = tf!("{} rounds, {} of them with {}", num(tracker::n(&sum["rounds_played"])), num(tracker::n(&most["rounds_played"])), name);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(told)
}

/// The figures of a stretch for the strip over the matches: a dash where there is nothing to
/// tell, and dots while it is being asked for.
fn cells(told: &Told, damage: Option<f64>) -> Vec<(&'static str, String, Color32, &'static str)> {
    let went = told.went();
    let blank = if matches!(told, Told::Asking) { "\u{2026}" } else { "\u{2013}" };
    let say = |v: Option<f64>, show: &dyn Fn(f64) -> String, colour: &dyn Fn(f64) -> Color32| v.map_or_else(|| (blank.to_string(), ink()), |v| (show(v), colour(v)));
    let of = |f: &dyn Fn(&Went) -> Option<f64>| went.and_then(f);
    let run = |v: f64| if v >= 0.0 { tf!("{} won", num(v)) } else { tf!("{} lost", num(-v)) };
    let mut out = vec![
        ("Matches", say(of(&|w| Some(w.matches)), &num, &|_| ink())),
        ("Streak", say(of(&|w| w.streak.filter(|_| w.matches > 0.0)), &run, &way_colour)),
        ("Rank points", say(of(&|w| w.rp.filter(|_| w.matches > 0.0)), &signed, &way_colour)),
        ("Win rate", say(of(&Went::win_rate), &|v| format!("{v:.0}%"), &rate_colour)),
        ("K/D", say(of(&Went::kd), &|v| format!("{v:.2}"), &kd_colour)),
        ("Kills per match", say(of(&Went::kills_a_match), &|v| format!("{v:.1}"), &|_| ink())),
    ];
    if damage.is_some() {
        out.push(("Damage per round", say(damage, &num, &|_| ink())));
    }
    let about = |label: &str| if label == "Damage per round" { "From the matches Padloom followed on this PC. stats.cc has no damage." } else { "" };
    out.into_iter().map(|(label, (value, colour))| (label, value, colour, about(label))).collect()
}

impl App {
    /// A player's page: the banner, the cards at the left and the open tab at the right. One
    /// thing of theirs opened up takes the whole page.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tracker_person(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config, config: Option<&Value>, answer: &Answer, who: &Player, me: bool) {
        if let Some(detail) = self.tracker.here.detail.clone() {
            return self.tracker_detail(ui, ctx, config, answer, who, me, &detail);
        }
        self.tracker_banner(ui, cfg, config, answer.ready(), who, me);
        ui.add_space(GAP);
        if self.tracker.picking {
            self.versus_picker(ui, cfg, config, who);
        }
        let (true, Some(profile)) = (waiting(ui, answer), answer.ready()) else { return };
        if self.closed_page(ui, profile) || profile["id"].as_str().is_none() {
            return;
        }
        // In a narrow window what the tab is about comes before the cards.
        const NARROW: f32 = 900.0;
        let across = ui.available_width();
        let narrow = across < NARROW;
        let part = self.tracker.here.part;
        // The tables want the whole width, and the cards say nothing about them.
        if matches!(part, Part::Operators | Part::Maps) {
            return if part == Part::Operators { self.tracker_operators(ui, ctx, config, profile, who, false) } else { self.tracker_maps(ui, ctx, config, profile, who, false) };
        }
        // The cards need so much, however little is left for the rest.
        let side = ((across - GAP) * 0.286).max(286.0);
        columns(ui, &[side, across - GAP - side], NARROW, |ui, n| {
            if (n == 0) != narrow {
                return self.tracker_side(ui, ctx, config, profile, who, me);
            }
            match part {
                Part::Seasons => self.part_seasons(ui, ctx, config, profile, who),
                Part::Encounters if veil::hides(|h| h.met) => self.kept_note(ui, "Streamer mode hides whom somebody has met."),
                Part::Linked if me && veil::hides(|h| h.proof) => self.kept_note(ui, "Streamer mode hides linked accounts and claims."),
                Part::Encounters => self.part_encounters(ui, ctx, config, who),
                Part::Linked => self.part_linked(ui, config, profile, who),
                _ => self.part_matches(ui, ctx, config, profile, who, part == Part::Home),
            }
        });
    }

    /// Said in place of the page of someone who doesn't show their stats. True when that is so.
    pub(super) fn closed_page(&mut self, ui: &mut egui::Ui, profile: &Value) -> bool {
        let hidden = profile["hidden"].as_bool() == Some(true);
        if hidden {
            if dead_end(ui, "This player has hidden their stats.", muted(), "Check again") {
                self.tracker.refresh(ui.input(|i| i.time));
            }
            ui.add_space(GAP);
        }
        hidden
    }

    /// A match, an operator, a map or somebody met, each on a page of its own.
    #[allow(clippy::too_many_arguments)]
    fn tracker_detail(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, answer: &Answer, who: &Player, me: bool, detail: &Detail) {
        let Some(profile) = answer.ready() else {
            if let Some(to) = trail(ui, &[(veil::called(who), Some(Place::Profile { who: who.clone(), part: Part::Home }))]) {
                self.tracker.next = Some(to);
            }
            ui.add_space(10.0);
            waiting(ui, answer);
            return;
        };
        if self.closed_page(ui, profile) {
            return;
        }
        match detail {
            Detail::Match(id) => self.tracker_match(ui, ctx, config, who, me, id),
            Detail::Operator(slug) => self.tracker_operator(ui, ctx, config, profile, who, slug),
            Detail::Map(slug) => self.tracker_map(ui, ctx, config, profile, who, slug),
            Detail::Encounter(_) if veil::hides(|h| h.met) => self.kept_note(ui, "Streamer mode hides whom somebody has met."),
            Detail::Encounter(with) => self.tracker_encounter(ui, ctx, config, who, with),
        }
    }

    /// Who this is, over their own picture softened into a backdrop, and the page's tabs.
    fn tracker_banner(&mut self, ui: &mut egui::Ui, cfg: &mut Config, config: Option<&Value>, known: Option<&Value>, who: &Player, me: bool) {
        const HIGH: f32 = 222.0;
        const PICTURE: f32 = 116.0;
        const TABS: f32 = 46.0;
        let season = tracker::current_season(config);
        let best = known.zip(season.as_deref()).and_then(|(p, s)| best_queue(p, s));
        let rank = best.and_then(|(r, _)| r["rank"].as_str()).unwrap_or("");
        // How its owner has it look, when it was claimed. The figures are the same either way.
        let worn = super::tracker_claim::worn(ui, cfg, &who.id);
        let own = worn.as_ref().and_then(|w| w.accent).map(rgb);
        let tier = own.unwrap_or(if rank.is_empty() { faint() } else { rank_tint(config, rank) });
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
        let round = Rounding::same(12.0);
        ui.painter().rect_filled(rect, round, pal().card);
        if let Some(name) = worn.as_ref().and_then(|w| w.banner.as_deref()) {
            super::tracker_claim::banner(ui.painter(), rect, round, name, own.unwrap_or_else(accent));
        } else if let Some(soft) = avatars::backdrop(ui.ctx(), if veil::hidden(who) { "" } else { &who.user_id }, rect.width() / rect.height()) {
            egui::Image::from_texture((soft.id(), rect.size())).rounding(round).paint_at(ui, rect);
            // What is written over it has to be read whatever the picture is.
            ui.painter().rect_filled(rect, round, pal().card.gamma_multiply(if pal().light { 0.84 } else { 0.78 }));
        }
        // The tabs stand on the plain card.
        let foot_all = rect.with_min_y(rect.bottom() - TABS);
        ui.painter().rect_filled(foot_all, Rounding { nw: 0.0, ne: 0.0, ..round }, pal().card);
        ui.painter().hline(rect.x_range(), foot_all.top(), Stroke::new(1.0_f32, line()));
        ui.painter().rect_stroke(rect, round, Stroke::new(1.0_f32, line()));

        let picture = Rect::from_min_size(pos2(rect.left() + 18.0, rect.bottom() - 22.0 - PICTURE), vec2(PICTURE, PICTURE));
        portrait(ui, picture, who, Some(tier));
        let left = picture.right() + 20.0;
        let foot = Rect::from_min_max(pos2(left, foot_all.top()), rect.max - vec2(14.0, 0.0));
        let row = Rect::from_min_max(pos2(left, foot.top() - 46.0), pos2(rect.right() - 18.0, foot.top() - 6.0));
        let facts_end = self.banner_tools(ui, cfg, row, who, me);
        self.banner_corner(ui, cfg, Rect::from_min_max(pos2(rect.center().x, rect.top() + 14.0), pos2(rect.right() - 18.0, rect.top() + 48.0)), who, me);

        // Their name, their rank beside it, and when they played.
        let area = Rect::from_min_max(pos2(left, foot.top() - 90.0), pos2(rect.right() - 18.0, row.top()));
        let mut l = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
        l.set_clip_rect(area.intersect(ui.clip_rect()));
        l.spacing_mut().item_spacing.x = 10.0;
        let label = l.label(din(plain(veil::called(who))).size(31.0).color(ink()));
        let mut past: Vec<&str> = known.and_then(|p| p["username_history"].as_array()).into_iter().flatten().filter_map(|h| h["username"].as_str()).filter(|n| *n != who.username).collect();
        past.dedup();
        if !past.is_empty() && !veil::hidden(who) {
            label.on_hover_text(tf!("Also known as {}", past.join(", ")));
        }
        if worn.is_some() && !veil::hides(|h| h.proof) {
            super::tracker_claim::verified_mark(&mut l, 20.0, own.unwrap_or_else(accent));
        }
        if let Some(p) = known {
            banner_badges(&mut l, config, p, rank, best.map_or(0.0, |b| tracker::n(&b.0["rank_points"])));
        }
        let facts = Rect::from_min_max(pos2(left, row.top()), pos2(facts_end, row.bottom()));
        if let Some(p) = known {
            banner_facts(ui, facts, p);
        }
        subtabs(ui, foot, &mut self.tracker.here.part, &[(Part::Home, "Overview"), (Part::Matches, "Matches"), (Part::Seasons, "Seasons"), (Part::Encounters, "Encounters"), (Part::Operators, "Operators"), (Part::Maps, "Maps"), (Part::Linked, "Linked accounts")]);
    }

    /// What can be done with them, at the right over the tabs. Says where the room for the
    /// facts beside it ends.
    fn banner_tools(&mut self, ui: &mut egui::Ui, cfg: &mut Config, row: Rect, who: &Player, me: bool) -> f32 {
        let mut r = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center)));
        r.spacing_mut().item_spacing.x = 10.0;
        roomy(&mut r);
        self.compare_button(&mut r, cfg, who, me);
        let time = r.input(|i| i.time);
        let left = self.tracker.nav.cooling(time);
        let said = left.map_or_else(|| ts("Asks stats.cc again. Its own numbers change a minute or two after a match ends"), |s| tf!("Just refreshed. Again in {} seconds", format!("{:.0}", s.ceil())));
        if r.add_enabled(left.is_none(), over_picture("Refresh")).on_hover_text(said.as_str()).on_disabled_hover_text(said.as_str()).clicked() {
            self.tracker.refresh(time);
        }
        r.min_rect().left() - 12.0
    }

    /// Whose profile this is, up in the corner, and what is seldom wanted.
    fn banner_corner(&mut self, ui: &mut egui::Ui, cfg: &mut Config, area: Rect, who: &Player, me: bool) {
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
        c.spacing_mut().item_spacing.x = 10.0;
        roomy(&mut c);
        self.claim_slot(&mut c, who, me);
        if !me {
            if c.add(over_picture("Close")).on_hover_text(tx("Closes this player's tab")).clicked() {
                self.tracker.viewing = None;
            }
            if cfg.tracker.me().is_none() && c.add(over_picture("This is me")).on_hover_text(tx("Remembers this player as you: the tracker opens on it from now on")).clicked() && cfg.tracker.claim(who) {
                self.tracker.viewing = None;
                self.tracker.show(cfg, who.clone());
            }
        } else if self.tracker.here.letting_go {
            // One player is remembered at a time, so letting go is asked twice.
            if c.add(over_picture("Keep it")).clicked() {
                self.tracker.here.letting_go = false;
            }
            if c.add(primary_button("Not me")).clicked() {
                self.tracker.here.letting_go = false;
                self.tracker.versus = None;
                cfg.tracker.unclaim();
            }
            c.label(rt("Is this no longer you?").size(13.0).color(ink()));
        } else if quiet(&mut c, "Not me").on_hover_text(tx("The tracker remembers one player as you. Let this one go to choose another")).clicked() {
            self.tracker.here.letting_go = true;
        }
    }

    /// The cards beside every tab: the account's other platforms, where the player stands in
    /// ranked, and the ranks they have held.
    fn tracker_side(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player, me: bool) {
        let id = who.id.as_str();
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
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tf!("{} on {}", veil::called(&p), *name)).clicked() {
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
        if let Some(who) = go {
            self.tracker.next = Some(Place::Profile { who, part: self.tracker.here.part });
        }

        if !me {
            side_note(ui, id, profile["username"].as_str().unwrap_or(""));
        }
        self.side_ranked(ui, ctx, config, profile, who);
        self.side_ranks(ui, config, profile, who);
        if let Some(seen) = self.tracker_seen(config, profile, id) {
            self.block_daily(ui, &seen);
            self.block_names(ui, &seen);
        }
    }

    /// The season being played: the rank, how the matches went, the highest rank there ever
    /// was, how each side goes, and how each playlist is going.
    fn side_ranked(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player) {
        let id = who.id.as_str();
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
                    if !no_ranks() {
                        rank_badge(ui, config, rank, 48.0);
                    }
                    // In a narrow card the ring and the figures give up a little of their room.
                    let (round, side) = if ui.available_width() < 214.0 { (40.0, 68.0) } else { (48.0, 76.0) };
                    let words = (ui.available_width() - round - side - 20.0).max(48.0);
                    ui.allocate_ui_with_layout(vec2(words, 48.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(words);
                        two_lines(ui, bold(plain(rank_name(config, rank))).size(14.0).color(ink()), din(plain(points_text(points))).size(17.0).color(legible(rank_tint(config, rank))));
                    });
                    won_ring(ui, round, t.wins, t.losses, t.matches);
                    ui.allocate_ui_with_layout(vec2(side, 51.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        pair(ui, "K/D", format!("{:.2}", t.kd()), kd_colour(t.kd()));
                        pair(ui, meant("Won", "Matches won, short"), format!("{:.0}%", t.win_rate()), rate_colour(t.win_rate()));
                        pair(ui, meant("HS", "Headshots, short"), aim(&t), ink());
                    });
                });
                if let Some((share, to_go, next)) = progress(config, &season, rank, points).filter(|_| !no_ranks()) {
                    ui.add_space(10.0);
                    bar(ui, ui.available_width(), share, rank_tint(config, rank));
                    ui.add_space(3.0);
                    ui.label(plain(tf!("{} RP to {}", num(to_go), tracker::name(config, "ranks", next))).size(12.0).color(muted()));
                }
            });

            // The highest rank of any season, with the badge of the system it was reached in.
            if let Some(held) = highest(config, profile) {
                rule(ui);
                pad(ui, 10.0, &mut |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        held.badge(ui, 48.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(rt("Highest rank").size(11.5).color(faint()));
                            ui.add(egui::Label::new(bold(plain(format!("{}   {}", held.name, tf!("{} RP", num(held.points))))).size(14.0).color(ink())).truncate());
                            ui.add(egui::Label::new(plain(held.said()).size(12.0).color(muted())).truncate());
                        });
                    });
                });
            }

            // Both sides and the operator played most on each, from the same answer the
            // operators' tab shows.
            let operators = tracker::get(ctx, &part_path(id, "operators", Some(&season), None, None));
            if let Some(list) = operators.ready() {
                for (side, title) in [("attacker", "Attack"), ("defender", "Defence")] {
                    let of = of_side(config, list, side);
                    let Some(most) = of.iter().max_by(|a, b| tracker::n(&a["rounds_played"]).total_cmp(&tracker::n(&b["rounds_played"]))) else { continue };
                    rule(ui);
                    if side_row(ui, config, title, &sum_of(&of), most).clicked() {
                        self.tracker.next = Some(Place::Operator { who: who.clone(), slug: most["operator"].as_str().unwrap_or("").to_string() });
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
                            (self.tracker.here.filters.playlist, self.tracker.here.filters.season) = (Some(p.clone()), None);
                            self.tracker.next = Some(Place::Profile { who: who.clone(), part: Part::Matches });
                        }
                    }
                });
            }
        });
        ui.add_space(GAP);
    }

    /// The rank of every season in the queue chosen: the highest it reached or where it ended.
    fn side_ranks(&mut self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value, who: &Player) {
        let (playlist, records) = QUEUES[self.tracker.queue.min(1)];
        let seasons = tracker::seasons_of(config, profile);
        let last = self.tracker.final_ranks;
        let held: Vec<(&String, Held)> = seasons.iter().filter_map(|s| Some((s, Held::of(config, s, &profile[records][s.as_str()], last)?))).collect();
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
                        segmented(ui, &mut self.tracker.final_ranks, &[(true, meant("Final", "Rank at the end of a season")), (false, meant("Season high", "Highest rank of a season"))]);
                    });
                });
            });
            let shown = if self.tracker.every_rank { held.len() } else { 5 };
            for (season, held) in held.iter().take(shown) {
                let t = tracker::totals(config, profile, season, Some(playlist));
                let tint = season_tint(config, season);
                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, line()));
                if response.hovered() {
                    ui.painter().rect_filled(r.with_min_y(r.top() + 1.0), Rounding::ZERO, pal().card_hi);
                }
                ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0.0, 1.0), vec2(3.0, r.height() - 1.0)), Rounding::ZERO, tint);
                held.paint(ui, Rect::from_center_size(pos2(r.left() + 34.0, r.center().y), vec2(38.0, 38.0)));
                let words = Rect::from_min_max(pos2(r.left() + 62.0, r.top()), pos2(r.right() - 96.0, r.bottom()));
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
                two_lines(&mut c, bold(plain(tracker::name(config, "seasons", season))).size(13.0).color(legible(tint)), plain(format!("{}   {}", held.name, num(held.points))).size(12.0).color(muted()));
                let figures = Rect::from_min_max(pos2(r.right() - 88.0, r.top() + 11.0), pos2(r.right() - 14.0, r.bottom()));
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(figures).layout(Layout::top_down(Align::Min)));
                c.spacing_mut().item_spacing.y = 0.0;
                pair(&mut c, "K/D", format!("{:.2}", t.kd()), kd_colour(t.kd()));
                pair(&mut c, meant("Won", "Matches won, short"), format!("{:.0}%", t.win_rate()), rate_colour(t.win_rate()));
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}\n{}", held.said(), tf!("{} matches", num(t.matches)))).clicked() {
                    self.tracker.here.season = Some((*season).clone());
                    self.tracker.next = Some(Place::Profile { who: who.clone(), part: Part::Seasons });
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

    /// The overview of a player's page, with the rank points of the season over the latest
    /// matches, or every match there is.
    fn part_matches(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player, home: bool) {
        if home {
            self.block_points(ui, ctx, config, who);
        }
        let picks = [Pick::Season(true), Pick::Playlist, Pick::Map, Pick::Outcome];
        self.choices(ui, config, profile, if home { &picks[..3] } else { &picks });
        let filters = self.tracker.here.filters.clone();
        let listed = Listed::ask(ctx, &who.id, &filters, if home { 0 } else { self.tracker.here.older });
        self.block_strip(ui, ctx, &Scope { config, profile, id: &who.id, filters: &filters, now: now(), offset: tracker::clock_offset() }, &listed);

        // The matches, under the day they were played.
        let outcome = if home { 0 } else { filters.outcome };
        let fits = |m: &&Value| match (outcome, m["player_summary"]["outcome"].as_str().unwrap_or("")) { (1, o) => o == "win", (2, o) => o == "loss" || o == "abandon", _ => true };
        let shown: Vec<&Value> = listed.list.iter().filter(fits).take(if home { 10 } else { usize::MAX }).collect();
        if shown.is_empty() && listed.asking.is_none() {
            note(ui, if !listed.list.is_empty() { "None of the matches listed so far." } else if filters.playlist.is_none() && filters.map.is_none() { "stats.cc has no matches for this player yet." } else { "No matches that fit these choices." }, muted());
            ui.add_space(GAP);
        }
        self.match_days(ui, config, who, &shown);
        if home && !listed.list.is_empty() {
            if ui.add(ghost_button("View all matches")).clicked() {
                self.tracker.next = Some(Place::Profile { who: who.clone(), part: Part::Matches });
            }
        } else if listed.whole && !listed.list.is_empty() {
            note(ui, "That is every match stats.cc has for these choices.", faint());
        } else {
            older(ui, &listed, &mut self.tracker.here.older);
        }
        ui.add_space(GAP);
    }

    /// The rank points of the season being played, match by match, small or large.
    fn block_points(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player) {
        let (queue, _) = QUEUES[self.tracker.queue.min(1)];
        let answer = tracker::get(ctx, &sessions_path(&who.id, queue));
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
                Some(list) => rp_chart(ui, config, &tracker::current_season(config).unwrap_or_default(), list, if self.tracker.tall_chart { 420.0 } else { 220.0 }),
                None => {
                    waiting(ui, &answer);
                }
            }
        });
        ui.add_space(GAP);
    }

    /// How a stretch of the matches went, with the stretch to choose at its left.
    fn block_strip(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, scope: &Scope, listed: &Listed) {
        let span = scope.span(Span::Days(7));
        let told = scope.over(ctx, span, listed);
        // Which map it was done on isn't added up.
        let damage = scope.filters.map.is_none().then(|| damage_a_round(scope.id, scope.reach(span, listed), scope.filters.playlist.as_deref())).flatten();
        let cells = cells(&told, damage);
        let here = &mut self.tracker.here;
        let longest = super::tracker_spans::SPANS.iter().map(|s| ui.painter().layout_no_wrap(s.name(), FontId::proportional(13.5), ink()).size().x).fold(0.0, f32::max);
        strip(ui, (longest + 66.0).clamp(150.0, 210.0), |ui| {
            roomy(ui);
            let wide = ui.available_width() - 4.0;
            if scope.current() {
                filters::span(ui, "match-span", wide, span, &mut here.filters.span, &mut here.dating, day_at(scope.now, scope.offset));
            } else {
                shut(ui, "Only the season being played has recent days to choose from", |ui| {
                    egui::ComboBox::from_id_salt("no-span").width(wide).selected_text(plain(span.name())).show_ui(ui, |_| {});
                });
            }
        }, &cells);
        ui.add_space(8.0);
        filters::calendar(ui, &mut here.dating, &mut here.filters.span, scope.now, scope.offset);
        match told {
            Told::Problem(why) => {
                waiting(ui, &Answer::Problem(why));
            }
            Told::Never(why) => note(ui, why, muted()),
            _ => {}
        }
        ui.add_space(GAP - 8.0);
    }

    /// Every season in a table, and one of them opened up under it.
    fn part_seasons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            filters::playlist(ui, config, profile, &mut self.tracker.here.filters.playlist);
            ui.vertical(|ui| {
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    toggle(ui, &mut self.tracker.hide_empty);
                    ui.label(rt("Hide seasons without a match").size(13.0).color(muted()));
                });
            });
        });
        ui.add_space(10.0);
        let playlist = self.tracker.here.filters.playlist.clone();
        let played = tracker::seasons_of(config, profile);
        let chosen = self.tracker.here.season.clone().filter(|s| played.contains(s)).or_else(|| newest(config, &played));
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            use Side::{Left, Right};
            let more = f32::from(u8::from(ui.available_width() >= 760.0));
            let w = cols(ui.available_width(), &[("Season", 1.9, Left), ("Season high", 1.75, Left), ("Ended on", 1.75 * more, Left), ("K/D", 0.7, Right), ("Kills", 0.75, Right), ("Deaths", 0.8, Right), ("Win rate", 0.95, Right), (meant("Won", "Matches won, short"), 0.7, Right), (meant("Lost", "Matches lost"), 0.7, Right), ("Headshots", 1.05 * more, Right)]);
            header(ui, &w, None, |_| false);
            for s in &seasons_there_were(config, &played) {
                let t = tracker::totals(config, profile, s, playlist.as_deref());
                let ranks = [season_high(config, profile, s, playlist.as_deref()), season_end(config, profile, s, playlist.as_deref())];
                let empty = t.matches == 0.0 && ranks[0].is_none();
                if empty && self.tracker.hide_empty {
                    continue;
                }
                let open = chosen.as_deref() == Some(s);
                let edge = Rect::from_min_size(ui.cursor().min + vec2(0.0, 8.0), vec2(3.0, 36.0));
                let response = row(ui, &w, 52.0, open.then(|| accent().gamma_multiply(0.12)), |r| season_row(r, config, s, &t, &ranks, tracker::current_season(config).as_ref() == Some(s)));
                ui.painter().rect_filled(edge, Rounding::same(1.5), if empty { line() } else { season_tint(config, s) });
                if !empty && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tracker.here.season = Some(s.clone());
                }
            }
        });
        ui.add_space(GAP);
        // The one pressed in the table, in full.
        let Some(chosen) = chosen else { return };
        let Some(seen) = self.tracker_season(config, profile, &who.id, &chosen, playlist.clone()) else { return };
        self.block_season(ui, &seen);
        self.block_ladder(ui, &seen);
        // What it was played with is asked for once it is scrolled to.
        if in_sight(ui, 300.0) || tracker::kept(&part_path(&who.id, "operators", Some(&chosen), playlist.as_deref(), None)).is_some() {
            self.block_operators(ui, ctx, config, who, Some(&chosen), playlist.as_deref(), None, "");
            self.block_maps(ui, ctx, config, who, Some(&chosen), playlist.as_deref(), "");
            if self.tracker.next.is_some() {
                self.tracker.here.filters.season = Some(chosen).filter(|s| Some(s) != newest(config, &played).as_ref());
            }
        } else {
            ui.add_space(300.0);
        }
    }

    /// The same account on every platform stats.cc knows it on.
    fn part_linked(&mut self, ui: &mut egui::Ui, config: Option<&Value>, profile: &Value, who: &Player) {
        let here = who.platform.as_str();
        let mut all: Vec<Player> = profile["platform_profiles"].as_array().into_iter().flatten().filter_map(tracker::player_of).filter(|p| p.platform != here).collect();
        note(ui, "One Ubisoft account can play on several platforms, each with stats and ranks of its own.", faint());
        ui.add_space(8.0);
        all.insert(0, who.clone());
        panel().inner_margin(egui::Margin::same(8.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            use Side::{Left, Right};
            let w = cols(ui.available_width(), &[("Platform", 1.0, Left), (meant("Player", "Player name"), 2.0, Left), (meant("Level", "Player level"), 0.6, Right), ("", 1.0, Right)]);
            header(ui, &w, None, |_| false);
            for p in &all {
                let own = p.platform == here;
                let response = row(ui, &w, 56.0, None, |r| {
                    r.cell(|ui| {
                        let (mark, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        marks::platform(ui.painter(), mark, if own { accent() } else { muted() }, &p.platform);
                        ui.label(plain(tracker::name(config, "platforms", &p.platform)).size(13.5).color(ink()));
                    });
                    r.cell(|ui| {
                        let (picture, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                        portrait(ui, picture, &Player { level: 0, ..p.clone() }, None);
                        ui.add(egui::Label::new(bold(plain(veil::called(p))).size(14.0).color(ink())).truncate());
                    });
                    r.maybe(Some(f64::from(p.level)).filter(|l| *l > 0.0), num, |_| ink());
                    r.text(ts(if own { "This page" } else { "Open their page" }), if own { faint() } else { accent() });
                });
                if !own && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tracker.next = Some(Place::page_of(p.clone()));
                }
            }
        });
        if all.len() == 1 {
            ui.add_space(8.0);
            note(ui, "stats.cc knows this account on no other platform.", muted());
        }
        ui.add_space(GAP);
    }

    fn block_season(&self, ui: &mut egui::Ui, seen: &Seen) {
        let (config, t) = (seen.config, seen.totals);
        // Rates are set against the season before; how many matches there were isn't better or worse.
        let was = |of: &dyn Fn(&tracker::Totals) -> f64, show: &dyn Fn(f64) -> String| seen.before.as_ref().map(|b| tf!("{} the season before", show(of(b)))).unwrap_or_default();
        let two = |v: f64| format!("{v:.2}");
        let one = |v: f64| format!("{v:.1}");
        let kda = |t: &tracker::Totals| tracker::ratio(t.kills + t.assists, t.deaths);
        let kills = |t: &tracker::Totals| tracker::ratio(t.kills, t.matches);
        let title = seen.playlist.as_deref().map_or_else(|| tracker::name(config, "seasons", &seen.season), |p| format!("{}, {}", tracker::name(config, "seasons", &seen.season), tracker::name(config, "playlists", p)));
        boxed(ui, "Season overview", Some(title), |ui| {
            ui.horizontal(|ui| {
                ring(ui, 124.0, t.win_rate() / 100.0, if t.win_rate() >= 50.0 { win() } else { loss() }, pct(t.win_rate()), "Win rate");
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    stats(ui, 4, &[
                        ("Matches", num(t.matches), was(&|t| t.matches, &num), ink()),
                        ("Wins", num(t.wins), String::new(), ink()),
                        ("Losses", num(t.losses), String::new(), ink()),
                        ("Left early", num(t.abandons), String::new(), ink()),
                        ("K/D", two(t.kd()), was(&|t| t.kd(), &two), kd_colour(t.kd())),
                        ("KDA", two(kda(&t)), was(&kda, &two), ink()),
                        ("Kills per match", one(kills(&t)), was(&kills, &one), ink()),
                        ("Headshots", aim(&t), was(&|t| t.headshot_rate(), &pct), ink()),
                        ("Kills", num(t.kills), String::new(), ink()),
                        ("Deaths", num(t.deaths), String::new(), ink()),
                        ("Assists", num(t.assists), String::new(), ink()),
                        ("Headshot kills", if t.aimed > 0.0 { num(t.headshots) } else { "\u{2013}".into() }, String::new(), ink()),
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

    fn block_ladder(&self, ui: &mut egui::Ui, seen: &Seen) {
        if no_ranks() {
            return;
        }
        // The season's whole ladder, from the registry, with this player's ranks lit.
        let ladder = crate::ranks::available_ranks(seen.when.0, seen.when.1, None);
        if !ladder.is_empty() {
            let mine: Vec<(&'static str, &str)> = seen.ranks.iter().filter_map(|(queue, rec)| Some((crate::ranks::icon_for_slug(rec["rank"].as_str()?)?, *queue))).collect();
            let system = crate::ranks::ranking_system(seen.when.0, seen.when.1).map(|era| era.name.to_string());
            boxed(ui, "Season ladder", system, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
                    for rank in ladder {
                        let Some(meta) = crate::ranks::historical_rank_metadata(rank, seen.when.0, seen.when.1) else { continue };
                        let Some(icon) = meta.icon else { continue };
                        let held: Vec<String> = mine.iter().filter(|m| m.0 == icon).map(|m| m.1.to_string()).collect();
                        let lit = !held.is_empty();
                        let size = if lit { 42.0 } else { 26.0 };
                        let (rect, response) = ui.allocate_exact_size(vec2(size, 42.0), Sense::hover());
                        if let Some(texture) = rank_texture(ui.ctx(), icon, size) {
                            let at = Rect::from_center_size(rect.center(), vec2(size, size));
                            ui.painter().image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if lit { Color32::WHITE } else { Color32::WHITE.gamma_multiply(0.4) });
                        }

                        let whose = if lit { format!("\n{}", held.join(", ")) } else { String::new() };
                        response.on_hover_text(format!("{}{whose}\n{}", meta.name, meta.system));
                    }
                });
            });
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

    fn block_names(&self, ui: &mut egui::Ui, seen: &Seen) {
        let profile = seen.profile;
        let names: Vec<&Value> = profile["username_history"].as_array().into_iter().flatten().collect();
        if names.len() > 1 && !tracker::player_of(profile).is_some_and(|p| veil::hidden(&p)) {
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
}

/// What there is to say about an account beside its name: the rank it has, the highest one it
/// ever had, and what stats.cc marks it with.
fn banner_badges(ui: &mut egui::Ui, config: Option<&Value>, profile: &Value, rank: &str, points: f64) {
    if !rank.is_empty() {
        let badge = rank_badge(ui, config, rank, 34.0);
        if !no_ranks() {
            badge.on_hover_text(tf!("{} RP, this season", num(points)));
        }
    }
    if let Some(high) = highest(config, profile) {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(rt("Highest").size(12.5).color(muted()));
        high.badge(ui, 34.0);
        ui.spacing_mut().item_spacing.x = 10.0;
    }
    if profile["is_premium"].as_bool() == Some(true) {
        chip(ui, ts("stats.cc Premium"), gold());
    }
    let bans = ["bans", "external_bans"].iter().filter_map(|k| profile[*k].as_array()).map(Vec::len).sum::<usize>();
    if bans > 0 || profile["is_cheating_banned"].as_bool() == Some(true) {
        chip(ui, ts("Ban on record"), loss());
    }
}

/// A quiet button that stands out from whatever picture is behind it.
fn over_picture(text: &str) -> egui::Button<'static> {
    ghost_button(text).fill(pal().card)
}

/// When they played, how often they were looked at, and how old all of it is, in one line as
/// far as it fits.
fn banner_facts(ui: &mut egui::Ui, area: Rect, profile: &Value) {
    let mut f = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center)));
    f.set_clip_rect(area.intersect(ui.clip_rect()));
    f.spacing_mut().item_spacing.x = 6.0;
    let mut fact = |label: &str, value: String| {
        let fits = |ui: &egui::Ui| ui.painter().layout_no_wrap(format!("{}  {value}", ts(label)), FontId::proportional(13.0), muted()).size().x + 14.0 <= area.right() - ui.cursor().left();
        if fits(&f) {
            f.label(rt(label).size(13.0).color(lerp_color(muted(), ink(), 0.3)));
            f.label(bold(plain(value)).size(13.0).color(ink()));
            f.add_space(10.0);
        }
    };
    if let Some(at) = profile["last_played_at"].as_str() {
        fact("Last played", tracker::ago(at));
    }
    if profile["views"].is_number() {
        fact("Views", num(tracker::n(&profile["views"])));
    }
    if let Some(at) = profile["updated_at"].as_str() {
        fact("Updated", tracker::ago(at));
    }
}

/// Every season there has been, the player's own among them, newest first.
fn seasons_there_were(config: Option<&Value>, played: &[String]) -> Vec<String> {
    let started = |s: &str| config.and_then(|c| c["seasons"][s]["started_at"].as_str()).unwrap_or("").to_string();
    let now = crate::health::today();
    let mut all: Vec<String> = config.and_then(|c| c["seasons"].as_object()).into_iter().flatten().map(|s| s.0.clone()).filter(|s| !started(s).is_empty() && started(s).as_str() <= now.as_str()).collect();
    all.extend(played.iter().filter(|s| !all.contains(s)).cloned().collect::<Vec<_>>());
    all.sort_by_key(|s| std::cmp::Reverse(started(s)));
    all
}

/// One season in the table: what it was, the highest rank in it and the one it ended on, and
/// how it went.
fn season_row(r: &mut Row, config: Option<&Value>, season: &str, t: &tracker::Totals, ranks: &[Option<Held>; 2], playing: bool) {
    let dim = if t.matches == 0.0 && ranks[0].is_none() { faint() } else { ink() };
    r.cell(|ui| {
        ui.add_space(6.0);
        two_lines(ui, bold(plain(tracker::name(config, "seasons", season))).size(14.0).color(dim), plain(season_code(config, season)).size(12.0).color(faint()));
    });
    for (last, held) in [false, true].into_iter().zip(ranks) {
        r.cell(|ui| match held {
            Some(held) => {
                held.badge(ui, 34.0);
                // The season being played hasn't ended on anything yet.
                let points = if last && playing { tf!("now {}", num(held.points)) } else { tf!("{} RP", num(held.points)) };
                two_lines(ui, plain(held.name.as_str()).size(13.5).color(ink()), plain(points).size(12.0).color(muted()));
            }
            None => {
                ui.label(plain("\u{2013}").color(faint()));
            }
        });
    }
    if t.matches == 0.0 {
        for _ in 0..7 {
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
    r.text(aim(t), ink());
}

/// The share of kills by a headshot. Seasons whose headshots weren't counted have none, which
/// isn't the same as never having hit a head.
fn aim(t: &tracker::Totals) -> String {
    if t.aimed > 0.0 { format!("{:.0}%", t.headshot_rate()) } else { "\u{2013}".into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_not_known_is_a_dash_and_not_nought() {
        crate::lang::set(crate::lang::Lang::English);
        let said = |told: &Told| cells(told, None).into_iter().map(|c| c.1).collect::<Vec<_>>();
        let dash = "\u{2013}";
        // No matches is nought of them, and nothing else can be said.
        assert_eq!(said(&Told::Known(Went::default())), ["0", dash, dash, dash, dash, dash]);
        let w = Went { matches: 4.0, won: 3.0, lost: 1.0, kills: 20.0, deaths: 10.0, headshots: None, rp: None, streak: Some(-1.0) };
        assert_eq!(said(&Told::Known(w)), ["4", "1 lost", dash, "75%", "2.00", "5.0"]);
        // While it is asked for, it is neither.
        assert!(said(&Told::Asking).iter().all(|v| v == "\u{2026}"));
        // Damage has a place of its own once there is any.
        assert_eq!((cells(&Told::Asking, None).len(), cells(&Told::Asking, Some(98.0)).last().map(|c| c.1.clone())), (6, Some("98".to_string())));
    }

    #[test]
    fn every_season_is_listed_newest_first() {
        let config = json!({ "seasons": { "old": { "started_at": "2023-03-07T15:00:00Z" }, "new": { "started_at": "2024-03-07T15:00:00Z" }, "next": { "started_at": "2999-01-01T00:00:00Z" } } });
        assert_eq!(seasons_there_were(Some(&config), &["old".to_string(), "lost".to_string()]), ["new", "old", "lost"]);
        assert_eq!(seasons_there_were(None, &["old".to_string()]), ["old"]);
    }
}
