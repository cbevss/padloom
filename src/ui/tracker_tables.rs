//! The Tracker tab's tables of a player's operators and maps, sorted by any of their figures.
//! What one of them is in full is in `tracker_details`.

use super::theme::{rt, segmented};
use super::tracker_charts::{operator_chart, Dot};
use super::tracker_filters::has_role;
use super::tracker_look::*;
use super::tracker_nav::Place;
use super::tracker_page::{hours, part_path, waiting, Pick};
use super::tracker_spans::{order, Sorted};
use super::App;
use crate::model::Player;
use crate::tracker::{self, n};
use eframe::egui::{self, vec2, Align, Layout, Sense, Stroke};
use serde_json::Value;

/// A player's clutches in a row of figures: won, and how many there were.
pub(super) fn clutches(v: &Value) -> (f64, f64) {
    let sum = |end: &str| ["1v1", "1v2", "1v3", "1v4", "1v5", "1vx"].iter().map(|k| n(&v[format!("clutch_{k}_{end}")])).sum::<f64>();
    (sum("wins"), sum("wins") + sum("losses"))
}

/// A share in percent, or nothing where there is nothing to share.
pub(super) fn part_of(some: f64, whole: f64) -> Option<f64> {
    (whole > 0.0).then(|| tracker::share(some, whole))
}

/// Kills to deaths, or nothing where there were neither.
pub(super) fn kd_of(v: &Value) -> Option<f64> {
    let (kills, deaths) = (n(&v["kills"]), n(&v["deaths"]));
    (kills + deaths > 0.0).then(|| tracker::ratio(kills, deaths))
}

pub(super) fn headshots_of(v: &Value) -> Option<f64> {
    part_of(n(&v["headshots"]), n(&v["kills"]))
}

pub(super) fn won_of(v: &Value) -> Option<f64> {
    part_of(n(&v["wins"]), n(&v["wins"]) + n(&v["losses"]))
}

/// The share of rounds an operator was still alive at the end of. A player dies once a round,
/// but for the modes where they come back, which this says nothing about.
pub(super) fn lived_of(v: &Value) -> Option<f64> {
    let (rounds, deaths) = (n(&v["rounds_played"]), n(&v["deaths"]));
    (deaths <= rounds).then(|| part_of(rounds - deaths, rounds)).flatten()
}

/// One column of a table that can be sorted: its heading, its share of the room, its side, and
/// the figure in it that it is sorted by.
pub(super) struct Field<'a> {
    pub name: &'static str,
    pub share: f32,
    pub side: Side,
    pub by: &'a dyn Fn(&Value) -> Option<f64>,
}

/// Puts a table's rows in the order chosen, those that have no figure there last.
pub(super) fn arrange(rows: &mut [&Value], fields: &[Field], sorted: Sorted) {
    if let Some(f) = fields.get(sorted.by) {
        rows.sort_by(|a, b| order((f.by)(a), (f.by)(b), sorted.up));
    }
}

/// The headings of a table that can be sorted: pressing one sorts by it, and pressing it again
/// turns the order round. The first column has names, which begin with A.
pub(super) fn headings(ui: &mut egui::Ui, w: &[Col], sorted: &mut Sorted) {
    if let Some(i) = header(ui, w, Some((sorted.by, sorted.up)), |_| true) {
        sorted.press(i);
        if i == 0 && sorted.up {
            // Once more is back to the order the table came in.
            *sorted = Sorted::default();
        }
    }
}

/// A name's first letters as a figure to sort by, A coming before B when the largest come first.
pub(super) fn by_name(name: &str) -> f64 {
    // Five letters of ten bits each are as many as such a figure tells apart.
    let mut letters = name.chars().flat_map(char::to_lowercase);
    -(0..5).fold(0.0, |sum, _| sum * 1024.0 + letters.next().map_or(0.0, |c| f64::from((c as u32).min(1023))))
}

impl App {
    /// Every operator a player has played a round with: on a chart, by side, and in a table.
    /// On the home the season, the playlist and the map are chosen above already.
    pub(super) fn tracker_operators(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player, home: bool) {
        let all = [Pick::Season(true), Pick::Playlist, Pick::Map, Pick::Side, Pick::Role];
        self.choices(ui, config, profile, if home { &all[3..] } else { &all });
        let filters = self.tracker.here.filters.clone();
        let season = filters.season_of(config, &tracker::seasons_of(config, profile));
        let answer = tracker::get(ctx, &part_path(&who.id, "operators", season.as_deref(), filters.playlist.as_deref(), filters.map.as_deref()));
        if !waiting(ui, &answer) {
            ui.add_space(GAP);
            return;
        }
        let Some(list) = answer.ready().and_then(Value::as_array) else { return };
        let slug = |o: &Value| o["operator"].as_str().unwrap_or("").to_string();
        let side_of = |o: &Value| config.and_then(|c| c["operators"][slug(o).as_str()]["side"].as_str()).unwrap_or("").to_string();
        let wanted = filters.side;
        let played: Vec<&Value> = list.iter().filter(|o| n(&o["rounds_played"]) > 0.0 && filters.role.as_ref().is_none_or(|r| has_role(config, &slug(o), r))).collect();
        if played.is_empty() {
            note(ui, "No rounds that fit these choices.", muted());
            ui.add_space(GAP);
            return;
        }
        let rounds = |o: &Value| n(&o["rounds_played"]);
        let won = |o: &Value| tracker::share(n(&o["wins"]), n(&o["wins"]) + n(&o["losses"]));
        let kd = |o: &Value| tracker::ratio(n(&o["kills"]), n(&o["deaths"]));
        let tint = |o: &Value| tracker::colour(config, "operators", &slug(o)).map_or_else(accent, rgb);
        let total = |of: &[&Value], k: &str| of.iter().map(|o| n(&o[k])).sum::<f64>();
        let name = |o: &Value| tracker::name(config, "operators", &slug(o));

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
        columns(ui, &[1.0, 1.0], 620.0, |ui, i| {
            let (side, title) = [("attacker", "Attack"), ("defender", "Defence")][i];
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

        // How often each is chosen, among the rounds of their own side.
        let both = ["attacker", "defender"].map(|side| list.iter().filter(|o| side_of(o) == side).map(rounds).sum::<f64>());
        let chosen = |o: &Value| part_of(rounds(o), both[usize::from(side_of(o) == "defender")]);
        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut rows: Vec<&Value> = played.iter().copied().filter(|o| match wanted { 1 => side_of(o) == "attacker", 2 => side_of(o) == "defender", _ => true }).collect();
            use Side::{Left, Right};
            // What there is no room for is left out, the least asked for first.
            let room = ui.available_width();
            let (some, all) = (f32::from(u8::from(room >= 750.0)), f32::from(u8::from(room >= 940.0)));
            let g = |k: &'static str| move |o: &Value| Some(n(&o[k]));
            let (kills, deaths) = (g("kills"), g("deaths"));
            let fields = [
                Field { name: "Operator", share: 2.0, side: Left, by: &|o| Some(by_name(&name(o))) },
                Field { name: "Rounds", share: 1.25, side: Left, by: &|o| Some(rounds(o)) },
                Field { name: "Chosen", share: 0.8 * some, side: Right, by: &chosen },
                Field { name: "Rounds won", share: 1.35, side: Left, by: &won_of },
                Field { name: "K/D", share: 0.65, side: Right, by: &kd_of },
                Field { name: "Headshots", share: 0.95, side: Right, by: &headshots_of },
                Field { name: "Kills", share: 0.65, side: Right, by: &kills },
                Field { name: "Deaths", share: 0.75, side: Right, by: &deaths },
                Field { name: "First kills / deaths", share: 1.5 * some, side: Right, by: &|o| Some(n(&o["opening_kills"]) - n(&o["opening_deaths"])) },
                Field { name: "Survived", share: 0.85 * all, side: Right, by: &lived_of },
                Field { name: "Clutches", share: 0.9 * all, side: Right, by: &|o| Some(clutches(o).0) },
            ];
            arrange(&mut rows, &fields, self.tracker.operators);
            let most = played.iter().map(|o| rounds(o)).fold(1.0, f64::max);
            let w = cols(room, &fields.each_ref().map(|f| (f.name, f.share, f.side)));
            headings(ui, &w, &mut self.tracker.operators);
            for o in rows {
                let g = |k: &str| n(&o[k]);
                let (clutch_won, clutch_all) = clutches(o);
                let response = row(ui, &w, 44.0, None, |r| {
                    r.cell(|ui| {
                        operator_icon(ui, &slug(o), 36.0, tint(o));
                        let position = config.and_then(|c| c["operators"][slug(o).as_str()]["position"].as_str()).unwrap_or("");
                        two_lines(ui, bold(plain(name(o))).size(14.0).color(ink()), plain(tracker::name(config, "operator_positions", position)).size(12.0).color(faint()));
                    });
                    r.cell(|ui| metered(ui, num(rounds(o)), rounds(o) / most, tint(o)));
                    r.maybe(chosen(o), |v| format!("{v:.0}%"), |_| muted());
                    r.cell(|ui| match won_of(o) {
                        Some(v) => against_half(ui, v),
                        None => {
                            ui.label(plain("\u{2013}").color(faint()));
                        }
                    });
                    match kd_of(o) {
                        Some(v) => r.strong(format!("{v:.2}"), kd_colour(v)),
                        None => r.text("\u{2013}", faint()),
                    }
                    r.maybe(headshots_of(o), |v| format!("{v:.0}%"), |_| ink());
                    r.text(num(g("kills")), ink());
                    r.text(num(g("deaths")), muted());
                    r.text(format!("{} / {}", num(g("opening_kills")), num(g("opening_deaths"))), ink());
                    r.maybe(lived_of(o), |v| format!("{v:.0}%"), |_| ink());
                    r.text(format!("{} / {}", num(clutch_won), num(clutch_all)), if clutch_won > 0.0 { ink() } else { muted() });
                });
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tracker.next = Some(Place::Operator { who: who.clone(), slug: slug(o) });
                }
            }
        });
        ui.add_space(GAP);
    }

    /// Every map a player has played, in a table, and all of them together.
    pub(super) fn tracker_maps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player, home: bool) {
        if !home {
            self.choices(ui, config, profile, &[Pick::Season(true), Pick::Playlist]);
        }
        let filters = self.tracker.here.filters.clone();
        let season = filters.season_of(config, &tracker::seasons_of(config, profile));
        let answer = tracker::get(ctx, &part_path(&who.id, "maps", season.as_deref(), filters.playlist.as_deref(), None));
        if !waiting(ui, &answer) {
            ui.add_space(GAP);
            return;
        }
        let Some(list) = answer.ready().and_then(Value::as_array) else { return };
        let name = |m: &Value| tracker::name(config, "maps", m["map"].as_str().unwrap_or(""));
        ui.horizontal(|ui| {
            roomy(ui);
            let wide = ui.available_width().min(260.0);
            ui.add(egui::TextEdit::singleline(&mut self.tracker.here.map_query).hint_text(rt("Find a map").color(faint())).desired_width(wide).margin(egui::Margin::symmetric(10.0, 7.0)).char_limit(24));
        });
        ui.add_space(10.0);
        let looked = self.tracker.here.map_query.trim().to_lowercase();
        let only = filters.map.as_deref().filter(|_| home);
        let played: Vec<&Value> = list.iter().filter(|m| n(&m["matches_played"]) > 0.0 && name(m).to_lowercase().contains(&looked) && only.is_none_or(|o| m["map"].as_str() == Some(o))).collect();
        if played.is_empty() {
            note(ui, "No map that fits these choices.", muted());
            ui.add_space(GAP);
            return;
        }
        let rounds_won = |m: &Value| part_of(n(&m["round_wins"]), n(&m["round_wins"]) + n(&m["round_losses"]));
        let lived = |m: &Value| part_of(n(&m["round_survivals"]), n(&m["rounds"]));

        panel().inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 8.0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut rows = played.clone();
            use Side::{Left, Right};
            let room = ui.available_width();
            let (some, all) = (f32::from(u8::from(room >= 750.0)), f32::from(u8::from(room >= 940.0)));
            let g = |k: &'static str| move |m: &Value| Some(n(&m[k]));
            let (matches, wins, clutch, time, aces) = (g("matches_played"), g("wins"), g("clutch_wins"), g("playtime"), g("kills_5k"));
            let fields = [
                Field { name: "Map", share: 2.0, side: Left, by: &|m| Some(by_name(&name(m))) },
                Field { name: "Matches", share: 0.9, side: Right, by: &matches },
                Field { name: "Wins", share: 0.7, side: Right, by: &wins },
                Field { name: "Win rate", share: 0.95, side: Right, by: &won_of },
                Field { name: "Rounds won", share: 1.25 * some, side: Right, by: &rounds_won },
                Field { name: "K/D", share: 0.65, side: Right, by: &kd_of },
                Field { name: "First kills / deaths", share: 1.65, side: Right, by: &|m| Some(n(&m["opening_kills"]) - n(&m["opening_deaths"])) },
                Field { name: "Headshots", share: 1.0, side: Right, by: &headshots_of },
                Field { name: "Survived", share: 0.9 * some, side: Right, by: &lived },
                Field { name: "Clutches", share: 0.95 * some, side: Right, by: &clutch },
                Field { name: "Time played", share: 1.35 * all, side: Right, by: &time },
                Field { name: "Aces", share: 0.6 * all, side: Right, by: &aces },
            ];
            arrange(&mut rows, &fields, self.tracker.maps);
            let w = cols(room, &fields.each_ref().map(|f| (f.name, f.share, f.side)));
            headings(ui, &w, &mut self.tracker.maps);
            for m in rows {
                let g = |k: &str| n(&m[k]);
                let response = row(ui, &w, 46.0, None, |r| {
                    r.cell(|ui| {
                        ui.add(egui::Label::new(din(plain(name(m))).size(17.0).color(ink())).truncate());
                    });
                    r.text(num(g("matches_played")), ink());
                    r.text(num(g("wins")), ink());
                    match won_of(m) {
                        Some(v) => r.strong(format!("{v:.0}%"), rate_colour(v)),
                        None => r.text("\u{2013}", faint()),
                    }
                    r.maybe(rounds_won(m), |v| format!("{v:.0}%"), |_| ink());
                    match kd_of(m) {
                        Some(v) => r.strong(format!("{v:.2}"), kd_colour(v)),
                        None => r.text("\u{2013}", faint()),
                    }
                    let ahead = g("opening_kills") - g("opening_deaths");
                    r.text(format!("{} / {}  ({})", num(g("opening_kills")), num(g("opening_deaths")), signed(ahead)), if ahead == 0.0 { ink() } else { way_colour(ahead) });
                    r.maybe(headshots_of(m), |v| format!("{v:.0}%"), |_| ink());
                    r.maybe(lived(m), |v| format!("{v:.0}%"), |_| ink());
                    r.text(format!("{} / {}", num(g("clutch_wins")), num(g("clutches"))), if g("clutch_wins") > 0.0 { ink() } else { muted() });
                    r.text(hours(g("playtime")), muted());
                    r.text(num(g("kills_5k")), if g("kills_5k") > 0.0 { gold() } else { muted() });
                });
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tracker.next = Some(Place::Map { who: who.clone(), slug: m["map"].as_str().unwrap_or("").to_string() });
                }
            }
        });
        ui.add_space(GAP);

        // Everything together, across the maps listed.
        let sum = |k: &str| played.iter().map(|m| n(&m[k])).sum::<f64>();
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_figure_that_cannot_be_told_is_none() {
        let none = json!({ "wins": 0, "losses": 0, "kills": 0, "deaths": 0, "headshots": 0, "rounds_played": 0 });
        assert_eq!((won_of(&none), kd_of(&none), headshots_of(&none), lived_of(&none)), (None, None, None, None));
        let some = json!({ "wins": 3, "losses": 1, "kills": 4, "deaths": 2, "headshots": 1, "rounds_played": 4 });
        assert_eq!((won_of(&some), kd_of(&some), headshots_of(&some), lived_of(&some)), (Some(75.0), Some(2.0), Some(25.0), Some(50.0)));
        // Dying more often than there were rounds is a mode where players come back.
        assert_eq!(lived_of(&json!({ "rounds_played": 1, "deaths": 9 })), None);
    }

    #[test]
    fn a_table_is_sorted_by_any_column() {
        let list = [json!({ "map": "bank", "kills": 0, "deaths": 0, "wins": 3 }), json!({ "map": "villa", "kills": 4, "deaths": 2, "wins": 1 }), json!({ "map": "Attic", "kills": 2, "deaths": 2, "wins": 2 })];
        let name = |m: &Value| Some(by_name(m["map"].as_str().unwrap()));
        let wins = |m: &Value| Some(n(&m["wins"]));
        let fields = [Field { name: "Map", share: 1.0, side: Side::Left, by: &name }, Field { name: "Wins", share: 1.0, side: Side::Right, by: &wins }, Field { name: "K/D", share: 1.0, side: Side::Right, by: &kd_of }];
        let of = |by: usize, up: bool| {
            let mut rows: Vec<&Value> = list.iter().collect();
            arrange(&mut rows, &fields, Sorted { by, up });
            rows.iter().map(|m| m["map"].as_str().unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(of(0, false), ["Attic", "bank", "villa"]);
        assert_eq!(of(1, false), ["bank", "Attic", "villa"]);
        // The bank has no kills to deaths, so it is last whichever way round.
        assert_eq!((of(2, false), of(2, true)), (vec!["villa", "Attic", "bank"], vec!["Attic", "villa", "bank"]));
        // A shorter name comes before a longer one that begins with it.
        assert!(by_name("Ash") > by_name("Ashe") && by_name("ash") > by_name("Azami"));
    }
}
