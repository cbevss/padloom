//! One operator or one map of a player's, on a page of its own: every figure stats.cc has for
//! it, set against the rest of what they play.

use super::theme::{rt, ts};
use super::tracker_look::*;
use super::tracker_met::older;
use super::tracker_nav::{in_sight, trail, Place};
use super::tracker_page::{hours, part_path, waiting, Part, Pick};
use super::tracker_sums::Listed;
use super::tracker_tables::{clutches, headshots_of, kd_of, lived_of, part_of, won_of};
use super::App;
use super::veil;
use crate::model::Player;
use crate::tracker::{self, n};
use eframe::egui::{self, vec2, Align, Color32, Layout, Sense};
use serde_json::Value;

/// Several operators' figures added together.
pub(super) fn sum_of(of: &[&Value]) -> Value {
    let mut all = serde_json::Map::new();
    for (key, value) in of.iter().filter_map(|o| o.as_object()).flatten().filter(|(_, v)| v.is_number()) {
        let so_far = all.get(key).map_or(0.0, n);
        all.insert(key.clone(), serde_json::json!(so_far + n(value)));
    }
    Value::Object(all)
}

/// A side's operators out of a list of them.
pub(super) fn of_side<'a>(config: Option<&Value>, list: &'a Value, side: &str) -> Vec<&'a Value> {
    list.as_array().into_iter().flatten().filter(|o| n(&o["rounds_played"]) > 0.0 && config.and_then(|c| c["operators"][o["operator"].as_str().unwrap_or("")]["side"].as_str()) == Some(side)).collect()
}

fn dash() -> String {
    "\u{2013}".to_string()
}

/// A figure with what it is set against under it, for a page about one thing among several.
fn beside(label: &'static str, own: Option<f64>, rest: Option<f64>, show: &dyn Fn(f64) -> String, colour: &dyn Fn(f64) -> Color32, against: &str) -> (&'static str, String, String, Color32) {
    let under = rest.filter(|_| own.is_some()).map(|r| format!("{} {against}", show(r))).unwrap_or_default();
    (label, own.map_or_else(dash, show), under, own.map_or_else(ink, colour))
}

impl App {
    /// One operator of a player's: how it goes with them, beside the rest of that side.
    pub(super) fn tracker_operator(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player, slug: &str) {
        let part = |part| Place::Profile { who: who.clone(), part };
        let name = tracker::name(config, "operators", slug);
        if let Some(to) = trail(ui, &[(veil::called(who), Some(part(Part::Home))), (ts("Operators"), Some(part(Part::Operators))), (name.clone(), None)]) {
            self.tracker.next = Some(to);
        }
        ui.add_space(10.0);
        self.choices(ui, config, profile, &[Pick::Season(true), Pick::Playlist, Pick::Map]);
        let filters = self.tracker.here.filters.clone();
        let season = filters.season_of(config, &tracker::seasons_of(config, profile));
        let answer = tracker::get(ctx, &part_path(&who.id, "operators", season.as_deref(), filters.playlist.as_deref(), filters.map.as_deref()));
        let about = config.map(|c| &c["operators"][slug]);
        let side = about.and_then(|o| o["side"].as_str()).unwrap_or("");
        let tint = tracker::colour(config, "operators", slug).map_or_else(accent, rgb);

        // Who they are.
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        edged(ui.painter(), rect, 10.0, tint, false);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(20.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        operator_icon(&mut c, slug, 68.0, tint);
        c.add_space(8.0);
        let word = |list: &str, slug: &str| tracker::name(config, list, slug);
        let styles = about.and_then(|o| o["playstyles"].as_array()).into_iter().flatten().filter_map(Value::as_str).map(|p| word("operator_playstyles", p));
        let mut says: Vec<String> = vec![match side { "attacker" => ts("Attacker"), "defender" => ts("Defender"), _ => ts("Both sides") }];
        says.extend(about.and_then(|o| o["position"].as_str()).filter(|p| *p != "undefined").map(|p| word("operator_positions", p)).into_iter().chain(styles));
        says.dedup();
        two_lines(&mut c, din(plain(name)).size(26.0).color(ink()), plain(says.join(", ")).size(13.0).color(muted()));
        ui.add_space(GAP);

        if !waiting(ui, &answer) {
            return ui.add_space(GAP);
        }
        let Some(list) = answer.ready() else { return };
        let Some(o) = list.as_array().into_iter().flatten().find(|o| o["operator"].as_str() == Some(slug) && n(&o["rounds_played"]) > 0.0) else {
            note(ui, "No rounds with this operator that fit these choices.", muted());
            return ui.add_space(GAP);
        };
        let g = |k: &str| n(&o[k]);
        let rounds = g("rounds_played");
        // Everyone else of that side, to set these figures against.
        let others: Vec<&Value> = of_side(config, list, side).into_iter().filter(|x| x["operator"].as_str() != Some(slug)).collect();
        let all_rounds = rounds + others.iter().map(|x| n(&x["rounds_played"])).sum::<f64>();
        let rest = sum_of(&others);
        let against = ts("with the others");
        let whole = |v: f64| format!("{v:.0}%");
        let two = |v: f64| format!("{v:.2}");
        let one = |v: f64| format!("{v:.2}");
        let a_round = |v: &Value| (n(&v["rounds_played"]) > 0.0).then(|| n(&v["kills"]) / n(&v["rounds_played"]));
        boxed(ui, "Beside the rest of that side", None, |ui| {
            stats(ui, 6, &[
                ("Rounds", num(rounds), part_of(rounds, all_rounds).map(|v| tf!("{}% of that side", format!("{v:.0}"))).unwrap_or_default(), ink()),
                beside("Rounds won", won_of(o), won_of(&rest), &whole, &rate_colour, &against),
                beside("K/D", kd_of(o), kd_of(&rest), &two, &kd_colour, &against),
                beside("Kills per round", a_round(o), a_round(&rest), &one, &|_| ink(), &against),
                beside("Headshots", headshots_of(o), headshots_of(&rest), &whole, &|_| ink(), &against),
                beside("Rounds survived", lived_of(o), lived_of(&rest), &whole, &|_| ink(), &against),
            ]);
            ui.add_space(8.0);
            split_bar(ui, ui.available_width(), 6.0, &[(g("wins"), win()), (g("losses"), loss())]);
        });
        columns(ui, &[1.0, 1.0], 700.0, |ui, i| {
            if i == 0 {
                boxed(ui, "Kills and deaths", None, |ui| {
                    stats(ui, 4, &[
                        ("Kills", num(g("kills")), String::new(), ink()),
                        ("Deaths", num(g("deaths")), String::new(), ink()),
                        ("Assists", num(g("assists")), String::new(), ink()),
                        ("Trades", num(g("trades")), String::new(), ink()),
                        ("First kills", num(g("opening_kills")), String::new(), ink()),
                        ("First deaths", num(g("opening_deaths")), String::new(), ink()),
                        ("Last kills", num(g("closing_kills")), String::new(), ink()),
                        ("Headshot kills", num(g("headshots")), String::new(), ink()),
                    ]);
                });
            } else {
                boxed(ui, "Big rounds", None, |ui| {
                    let (won, all) = clutches(o);
                    let mut items = vec![("Clutches won", format!("{} / {}", num(won), num(all)), String::new(), ink())];
                    items.extend([("1v1", "1v1"), ("1v2", "1v2"), ("1v3", "1v3")].map(|(label, k)| {
                        let (w, l) = (g(&format!("clutch_{k}_wins")), g(&format!("clutch_{k}_losses")));
                        (label, format!("{} / {}", num(w), num(w + l)), String::new(), ink())
                    }));
                    items.extend([("2 kills", "kills_2k"), ("3 kills", "kills_3k"), ("4 kills", "kills_4k"), ("Aces", "kills_5k")].map(|(label, k)| (label, num(g(k)), String::new(), if k == "kills_5k" && g(k) > 0.0 { gold() } else { ink() })));
                    stats(ui, 4, &items);
                });
            }
        });
        note(ui, "stats.cc adds operators up by season, playlist and map, not by day, so there is no chart over time here. Choose a map above to see how it goes there.", faint());
        ui.add_space(GAP);
    }

    /// One map of a player's: how it goes there on either side, and the latest matches on it.
    pub(super) fn tracker_map(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, profile: &Value, who: &Player, slug: &str) {
        let part = |part| Place::Profile { who: who.clone(), part };
        let name = tracker::name(config, "maps", slug);
        if let Some(to) = trail(ui, &[(veil::called(who), Some(part(Part::Home))), (ts("Maps"), Some(part(Part::Maps))), (name.clone(), None)]) {
            self.tracker.next = Some(to);
        }
        ui.add_space(10.0);
        ui.label(din(plain(name)).size(29.0).color(ink()));
        ui.add_space(8.0);
        self.choices(ui, config, profile, &[Pick::Season(true), Pick::Playlist]);
        let filters = self.tracker.here.filters.clone();
        let season = filters.season_of(config, &tracker::seasons_of(config, profile));
        let answer = tracker::get(ctx, &part_path(&who.id, "maps", season.as_deref(), filters.playlist.as_deref(), None));
        if !waiting(ui, &answer) {
            return ui.add_space(GAP);
        }
        let list = answer.ready().and_then(Value::as_array).map_or(&[] as &[Value], Vec::as_slice);
        let Some(m) = list.iter().find(|m| m["map"].as_str() == Some(slug) && n(&m["matches_played"]) > 0.0) else {
            note(ui, "No matches on this map that fit these choices.", muted());
            return ui.add_space(GAP);
        };
        let g = |k: &str| n(&m[k]);
        let others: Vec<&Value> = list.iter().filter(|x| x["map"].as_str() != Some(slug) && n(&x["matches_played"]) > 0.0).collect();
        let rest = sum_of(&others);
        let against = ts("on the others");
        let rounds_won = |v: &Value| part_of(n(&v["round_wins"]), n(&v["round_wins"]) + n(&v["round_losses"]));
        let lived = |v: &Value| part_of(n(&v["round_survivals"]), n(&v["rounds"]));
        let whole = |v: f64| format!("{v:.0}%");
        let two = |v: f64| format!("{v:.2}");
        boxed(ui, "Beside the other maps", None, |ui| {
            stats(ui, 6, &[
                ("Matches", num(g("matches_played")), format!("{}, {}", tf!("{} won", num(g("wins"))), tf!("{} lost", num(g("losses")))), ink()),
                beside("Win rate", won_of(m), won_of(&rest), &whole, &rate_colour, &against),
                beside("Rounds won", rounds_won(m), rounds_won(&rest), &whole, &|_| ink(), &against),
                beside("K/D", kd_of(m), kd_of(&rest), &two, &kd_colour, &against),
                beside("Headshots", headshots_of(m), headshots_of(&rest), &whole, &|_| ink(), &against),
                beside("Rounds survived", lived(m), lived(&rest), &whole, &|_| ink(), &against),
                ("First kills", num(g("opening_kills")), tf!("first to die in {}", num(g("opening_deaths"))), ink()),
                ("Clutches won", format!("{} / {}", num(g("clutch_wins")), num(g("clutches"))), String::new(), ink()),
                ("Kills", num(g("kills")), String::new(), ink()),
                ("Deaths", num(g("deaths")), String::new(), ink()),
                ("Time played", hours(g("playtime")), String::new(), ink()),
                ("Aces", num(g("kills_5k")), String::new(), if g("kills_5k") > 0.0 { gold() } else { ink() }),
            ]);
        });
        self.map_sides(ui, ctx, config, who, slug, season.as_deref());
        self.map_matches(ui, ctx, config, who, slug);
    }

    /// Attack and defence on a map, added up from the operators played there on each side.
    fn map_sides(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player, slug: &str, season: Option<&str>) {
        let playlist = self.tracker.here.filters.playlist.clone();
        let answer = tracker::get(ctx, &part_path(&who.id, "operators", season, playlist.as_deref(), Some(slug)));
        if !waiting(ui, &answer) {
            return ui.add_space(GAP);
        }
        let Some(list) = answer.ready() else { return };
        let mut to = None;
        columns(ui, &[1.0, 1.0], 700.0, |ui, i| {
            let (side, title) = [("attacker", "Attack"), ("defender", "Defence")][i];
            let mut of = of_side(config, list, side);
            let sum = sum_of(&of);
            boxed(ui, title, Some(tf!("{} rounds", num(n(&sum["rounds_played"])))), |ui| {
                if of.is_empty() {
                    return note(ui, "No rounds on this side.", muted());
                }
                stats(ui, 4, &[
                    ("Rounds won", won_of(&sum).map_or_else(dash, |v| format!("{v:.0}%")), String::new(), won_of(&sum).map_or_else(ink, rate_colour)),
                    ("K/D", kd_of(&sum).map_or_else(dash, |v| format!("{v:.2}")), String::new(), kd_of(&sum).map_or_else(ink, kd_colour)),
                    ("Headshots", headshots_of(&sum).map_or_else(dash, |v| format!("{v:.0}%")), String::new(), ink()),
                    ("First kills", num(n(&sum["opening_kills"])), String::new(), ink()),
                ]);
                ui.add_space(10.0);

                of.sort_by(|a, b| n(&b["rounds_played"]).total_cmp(&n(&a["rounds_played"])));
                let w = cols(ui.available_width(), &[("Played most here", 2.0, Side::Left), ("Rounds", 0.8, Side::Right), ("Rounds won", 1.0, Side::Right), ("K/D", 0.8, Side::Right)]);
                header(ui, &w, None, |_| false);
                for o in of.into_iter().take(5) {
                    let op = o["operator"].as_str().unwrap_or("");
                    let response = row(ui, &w, 36.0, None, |r| {
                        r.cell(|ui| {
                            operator_icon(ui, op, 28.0, tracker::colour(config, "operators", op).map_or_else(muted, rgb));
                            ui.add(egui::Label::new(bold(plain(tracker::name(config, "operators", op))).size(13.5).color(ink())).truncate());
                        });
                        r.text(num(n(&o["rounds_played"])), muted());
                        r.maybe(won_of(o), |v| format!("{v:.0}%"), rate_colour);
                        r.maybe(kd_of(o), |v| format!("{v:.2}"), kd_colour);
                    });
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        to = Some(Place::Operator { who: who.clone(), slug: op.to_string() });
                    }
                }
            });
        });
        self.tracker.next = to.or(self.tracker.next.take());
    }

    /// The latest matches on a map. They are asked for once they are scrolled to.
    fn map_matches(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, config: Option<&Value>, who: &Player, slug: &str) {
        ui.label(din(rt("Latest matches here")).size(super::theme::SECTION).color(ink()));
        ui.add_space(8.0);
        let filters = super::tracker_filters::Filters { map: Some(slug.to_string()), span: None, ..self.tracker.here.filters.clone() };
        let path = super::tracker_sums::matches_path(&who.id, &filters, None);
        if !in_sight(ui, 200.0) && tracker::kept(&path).is_none() {
            ui.add_space(200.0);
            return;
        }
        let listed = Listed::ask(ctx, &who.id, &filters, self.tracker.here.older);
        self.match_days(ui, config, who, &listed.list.iter().collect::<Vec<_>>());
        if listed.whole && listed.list.is_empty() {
            note(ui, "stats.cc has no matches here that fit these choices.", muted());
        }
        older(ui, &listed, &mut self.tracker.here.older);
        ui.add_space(GAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_side_is_the_sum_of_its_operators() {
        let config = json!({ "operators": { "ash": { "side": "attacker" }, "iana": { "side": "attacker" }, "doc": { "side": "defender" } } });
        let list = json!([{ "operator": "ash", "rounds_played": 4, "wins": 3, "losses": 1, "kills": 5, "deaths": 2 }, { "operator": "iana", "rounds_played": 2, "wins": 1, "losses": 1, "kills": 1, "deaths": 2 }, { "operator": "doc", "rounds_played": 6, "wins": 2, "losses": 4, "kills": 9, "deaths": 3 }, { "operator": "ash", "rounds_played": 0 }]);
        let attack = sum_of(&of_side(Some(&config), &list, "attacker"));
        assert_eq!((n(&attack["rounds_played"]), won_of(&attack).map(|v| v.round()), kd_of(&attack)), (6.0, Some(67.0), Some(1.5)));
        assert!(of_side(Some(&config), &list, "both").is_empty() && won_of(&sum_of(&[])).is_none());
    }

    #[test]
    fn a_figure_is_set_against_the_rest_only_when_both_are_there() {
        let whole = |v: f64| format!("{v:.0}%");
        let of = |own, rest| beside("Win rate", own, rest, &whole, &|_| Color32::WHITE, "on the others");
        assert_eq!((of(Some(60.0), Some(48.0)).1, of(Some(60.0), Some(48.0)).2), ("60%".to_string(), "48% on the others".to_string()));
        assert_eq!((of(None, Some(48.0)).1, of(None, Some(48.0)).2, of(Some(60.0), None).2), (dash(), String::new(), String::new()));
    }
}
