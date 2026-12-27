//! What a page of the tracker is narrowed down to: the season, the playlist, the map, the
//! stretch of time and so on, and the lists they are chosen from. A player's pages all go by the
//! same choices, so one made on a tab still stands on the next.

use super::theme::{pal, rt, ts, tx};
use super::tracker_look::*;
use super::tracker_page::playlist_name;
use super::tracker_spans::{date_of, day_at, Span, SPANS};
use crate::lang::meant;
use crate::siege::cfg::{People, Range};
use crate::tracker;
use eframe::egui::{self, vec2, Align2, FontId, Rounding, Sense, Stroke};
use serde_json::Value;

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Filters {
    /// None is the season being played, and an empty name every season together.
    pub season: Option<String>,
    pub playlist: Option<String>,
    pub map: Option<String>,
    /// None leaves it to the page: the home is of the season, a profile of the past week.
    pub span: Option<Span>,
    /// 0 for every match, 1 for those won and 2 for those lost.
    pub outcome: usize,
    /// 0 for both sides, 1 for attackers and 2 for defenders.
    pub side: usize,
    /// What an operator is for, as the game's lists name it.
    pub role: Option<String>,
}

impl Filters {
    /// As the settings have them, before anything was chosen.
    pub fn usual(p: &People) -> Filters {
        let span = match p.range {
            Range::Usual | Range::All => None,
            Range::Season => Some(Span::Season),
            Range::Day => Some(Span::DayBack),
            Range::Week => Some(Span::Days(7)),
            Range::Fortnight => Some(Span::Days(14)),
            Range::Month => Some(Span::Days(30)),
        };
        let playlist = crate::board::known::index(p.playlist, "").map(|n| crate::board::known::PLAYLISTS[n].to_string());
        Filters { season: (p.range == Range::All).then(String::new), playlist, span, ..Default::default() }
    }

    /// The season these are for, of those the player has played: none for every one together.
    pub fn season_of(&self, config: Option<&Value>, played: &[String]) -> Option<String> {
        match &self.season {
            Some(s) if s.is_empty() => None,
            Some(s) if played.contains(s) => Some(s.clone()),
            _ => newest(config, played),
        }
    }

    /// Whether that is the season being played, the only one with recent days in it.
    pub fn current(&self, config: Option<&Value>, played: &[String]) -> bool {
        self.season.as_ref().is_none_or(|s| tracker::current_season(config).as_ref() == Some(s) || !(s.is_empty() || played.contains(s)))
    }
}

/// The season being played when the player has anything in it, and else their newest.
pub(super) fn newest(config: Option<&Value>, played: &[String]) -> Option<String> {
    tracker::current_season(config).filter(|s| played.contains(s)).or_else(|| played.first().cloned())
}

/// The playlists a player has anything in, in the order the game's lists give them.
pub(super) fn playlists_of(config: Option<&Value>, profile: &Value) -> Vec<String> {
    let mut played: Vec<String> = profile["season_mode_records"].as_object().into_iter().flatten().flat_map(|(_, modes)| modes.as_object().into_iter().flatten().map(|m| m.0)).filter_map(|m| config?["modes"][m.as_str()]["playlist"].as_str().map(str::to_string)).collect();
    let order = |p: &String| config.map_or(0.0, |c| tracker::n(&c["playlists"][p.as_str()]["priority"]));
    played.sort_by(|a, b| order(a).total_cmp(&order(b)).then_with(|| a.cmp(b)));
    played.dedup();
    played
}

pub(super) fn season_name(config: Option<&Value>, season: &str) -> String {
    format!("{} {}", season_code(config, season), tracker::name(config, "seasons", season)).trim().to_string()
}

/// A list to choose one thing from, under what it is. Says whether another was chosen.
fn list(ui: &mut egui::Ui, salt: &str, label: &str, width: f32, shown: String, options: &[(Option<String>, String)], chosen: &mut Option<String>) -> bool {
    let before = chosen.clone();
    labelled(ui, label, |ui| {
        egui::ComboBox::from_id_salt(salt).width(width).selected_text(plain(shown)).height(340.0).show_ui(ui, |ui| {
            for (slug, name) in options {
                if ui.selectable_label(chosen == slug, plain(name.as_str())).clicked() {
                    *chosen = slug.clone();
                }
            }
        });
    });
    *chosen != before
}

/// One that can't be chosen from here, with why.
pub(super) fn closed(ui: &mut egui::Ui, label: &str, width: f32, shown: String, why: &str) {
    labelled(ui, label, |ui| shut(ui, why, |ui| {
        egui::ComboBox::from_id_salt(("closed", label)).width(width).selected_text(plain(shown)).show_ui(ui, |_| {});
    }));
}

/// `every` offers all the seasons together as well.
pub(super) fn season(ui: &mut egui::Ui, config: Option<&Value>, played: &[String], filters: &mut Filters, every: bool) -> bool {
    let now = newest(config, played);
    let mut options: Vec<(Option<String>, String)> = if every { vec![(Some(String::new()), ts("Every season"))] } else { Vec::new() };
    options.extend(played.iter().map(|s| (Some(s.clone()), season_name(config, s))));
    let mut chosen = Some(filters.season_of(config, played).unwrap_or_default());
    let shown = options.iter().find(|o| o.0 == chosen).map(|o| o.1.clone()).unwrap_or_default();
    let changed = list(ui, "filter-season", "Season", 178.0, shown, &options, &mut chosen);
    if changed {
        // The one being played stays so when the next begins.
        filters.season = chosen.filter(|s| Some(s) != now.as_ref());
    }
    changed
}

pub(super) fn playlist(ui: &mut egui::Ui, config: Option<&Value>, profile: &Value, chosen: &mut Option<String>) -> bool {
    let mut options = vec![(None, ts("All playlists"))];
    options.extend(playlists_of(config, profile).into_iter().map(|p| (Some(p.clone()), playlist_name(config, &p))));
    let shown = chosen.as_deref().map_or_else(|| ts("All playlists"), |p| playlist_name(config, p));
    list(ui, "filter-playlist", "Playlist", 148.0, shown, &options, chosen)
}

pub(super) fn map(ui: &mut egui::Ui, config: Option<&Value>, chosen: &mut Option<String>) -> bool {
    let mut maps: Vec<(Option<String>, String)> = config.and_then(|c| c["maps"].as_object()).into_iter().flatten().filter(|(_, m)| m["is_filterable"].as_bool() == Some(true)).map(|(slug, _)| (Some(slug.clone()), tracker::name(config, "maps", slug))).collect();
    maps.sort_by(|a, b| a.1.cmp(&b.1));
    maps.insert(0, (None, ts("Every map")));
    let shown = chosen.as_deref().map_or_else(|| ts("Every map"), |m| tracker::name(config, "maps", m));
    list(ui, "filter-map", "Map", 138.0, shown, &maps, chosen)
}

/// What the operators of a side are for: where they play, and what they bring.
pub(super) fn role(ui: &mut egui::Ui, config: Option<&Value>, side: usize, chosen: &mut Option<String>) -> bool {
    let options = roles(config, side);
    if !options.iter().any(|o| o.0 == *chosen) {
        *chosen = None;
    }
    let shown = options.iter().find(|o| o.0 == *chosen).map(|o| o.1.clone()).unwrap_or_default();
    list(ui, "filter-role", "Role", 132.0, shown, &options, chosen)
}

/// The roles there are on a side, or on both, each once by name: both sides have an "Intel".
fn roles(config: Option<&Value>, side: usize) -> Vec<(Option<String>, String)> {
    let mut found: Vec<(Option<String>, String)> = Vec::new();
    for kind in ["operator_positions", "operator_playstyles"] {
        let mut of: Vec<(Option<String>, String)> = config.and_then(|c| c[kind].as_object()).into_iter().flatten()
            .filter(|(slug, r)| r["is_filterable"].as_bool() == Some(true) && match side { 1 => slug.starts_with("attacker"), 2 => slug.starts_with("defender"), _ => true })
            .map(|(slug, _)| tracker::name(config, kind, slug)).map(|name| (Some(name.clone()), name)).collect();
        of.sort();
        of.dedup();
        found.extend(of.into_iter().filter(|o| !found.contains(o)).collect::<Vec<_>>());
    }
    found.insert(0, (None, ts("Every role")));
    found
}

/// Whether an operator has a role, by the role's name.
pub(super) fn has_role(config: Option<&Value>, slug: &str, role: &str) -> bool {
    let Some(o) = config.map(|c| &c["operators"][slug]) else { return false };
    let position = o["position"].as_str().map(|p| tracker::name(config, "operator_positions", p));
    position.as_deref() == Some(role) || o["playstyles"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|p| tracker::name(config, "operator_playstyles", p) == role)
}

/// The days of one's own being chosen: the month that is open, and the first of the two.
#[derive(Clone, Debug)]
pub(super) struct Dating {
    /// Any day of the month shown, counted from 1970.
    month: i64,
    from: Option<i64>,
}

impl Dating {
    /// Opened at the month a day is in, with neither of the two chosen yet.
    pub fn at(day: i64) -> Dating {
        Dating { month: day, from: None }
    }
}

/// The stretches of time to choose from, with days of one's own at the end. `shown` is the one
/// that is on now. Opens the calendar when that is asked for.
pub(super) fn span(ui: &mut egui::Ui, salt: &str, width: f32, shown: Span, chosen: &mut Option<Span>, dating: &mut Option<Dating>, today: i64) {
    egui::ComboBox::from_id_salt(salt).width(width).selected_text(plain(shown.name())).height(340.0).show_ui(ui, |ui| {
        for s in SPANS {
            if ui.selectable_label(shown == s, plain(s.name())).clicked() {
                (*chosen, *dating) = (Some(s), None);
            }
        }
        if ui.selectable_label(matches!(shown, Span::Dates(..)), rt("Choose dates\u{2026}")).clicked() {
            *dating = Some(Dating::at(if let Span::Dates(_, to) = shown { to } else { today }));
        }
    });
}

/// Which day of the month a day is, and how many days its month has.
fn in_month(day: i64) -> (i64, i64) {
    let of = |day: i64| date_of(day).get(8..).and_then(|d| d.parse::<i64>().ok()).unwrap_or(1);
    let first = day - of(day) + 1;
    // Some day of the month after, whichever lengths the two have.
    let next = first + 31;
    (of(day), next - of(next) + 1 - first)
}

/// A month to choose two days from, the first and the last of a stretch.
pub(super) fn calendar(ui: &mut egui::Ui, dating: &mut Option<Dating>, chosen: &mut Option<Span>, now: i64, offset: i64) {
    let Some(d) = dating else { return };
    let today = day_at(now, offset);
    let (dom, long) = in_month(d.month);
    let first = d.month - dom + 1;
    let mut done = false;
    panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            roomy(ui);
            if ui.add(super::theme::ghost_button("\u{2039}")).on_hover_text(tx("The month before")).clicked() {
                d.month = first - 1;
            }
            let title = tracker::date_as(&date_of(d.month), "MMMM yyyy");
            ui.add_sized(vec2(150.0, 20.0), egui::Label::new(din(plain(title)).size(16.0).color(ink())).selectable(false));
            ui.add_enabled_ui(first + long <= today, |ui| {
                if ui.add(super::theme::ghost_button("\u{203A}")).on_hover_text(tx("The month after")).clicked() {
                    d.month = first + long;
                }
            });
            ui.add_space(8.0);
            let says = match d.from {
                None => ts("Choose the first day"),
                Some(from) => tf!("From {}. Now choose the last day", tracker::day_words(&date_of(from)).1),
            };
            ui.add(egui::Label::new(plain(says).size(12.5).color(muted())).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                done |= ui.add(super::theme::ghost_button("Cancel")).clicked();
            });
        });
        ui.add_space(8.0);
        const W: f32 = 44.0;
        const H: f32 = 28.0;
        // The first of January 1970 was a Thursday; weeks begin on a Monday here.
        let lead = (first + 3).rem_euclid(7);
        let (all, _) = ui.allocate_exact_size(vec2(W * 7.0, 18.0 + H * (((lead + long) as f32) / 7.0).ceil()), Sense::hover());
        for i in 0..7 {
            let name = tracker::date_as(&date_of(4 + i), "ddd");
            ui.painter().text(all.min + vec2(W * (i as f32 + 0.5), 8.0), Align2::CENTER_CENTER, name, FontId::proportional(12.0), faint());
        }
        for n in 0..long {
            let (day, at) = (first + n, lead + n);
            let r = egui::Rect::from_min_size(all.min + vec2(W * (at % 7) as f32, 18.0 + H * (at / 7) as f32), vec2(W - 3.0, H - 3.0));
            let past = day <= today;
            let response = ui.interact(r, ui.id().with(("day", day)), if past { Sense::click() } else { Sense::hover() });
            let on = d.from == Some(day) || matches!((*chosen, d.from), (Some(Span::Dates(a, b)), None) if (a.min(b)..=a.max(b)).contains(&day));
            let hot = past && response.hovered();
            if on || hot {
                ui.painter().rect_filled(r, Rounding::same(6.0), if on { pal().accent_dim } else { pal().card_hi });
            }
            if day == today {
                ui.painter().rect_stroke(r, Rounding::same(6.0), Stroke::new(1.0_f32, line()));
            }
            ring_focus(ui, &response, r, 6.0);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, (n + 1).to_string(), FontId::new(14.0, super::theme::figures()), if !past { faint().gamma_multiply(0.5) } else if on || hot { ink() } else { muted() });
            if past && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                match d.from {
                    None => d.from = Some(day),
                    Some(from) => {
                        *chosen = Some(Span::Dates(from.min(day), from.max(day)));
                        done = true;
                    }
                }
            }
        }
    });
    ui.add_space(GAP);
    if done {
        *dating = None;
    }
}

/// Won, lost or either.
pub(super) fn outcome(ui: &mut egui::Ui, chosen: &mut usize) {
    labelled(ui, "Result", |ui| {
        super::theme::segmented(ui, chosen, &[(0, "All"), (1, meant("Won", "Wins")), (2, meant("Lost", "Matches lost"))]);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> Value {
        json!({
            "playlists": { "ranked": { "leaderboard_season": "now" } },
            "operator_positions": { "attacker-core": { "display": "Core", "is_filterable": true }, "defender-anchor": { "display": "Anchor", "is_filterable": true }, "undefined": { "display": "Undefined", "is_filterable": false } },
            "operator_playstyles": { "attacker-intel-provider": { "display": "Intel", "is_filterable": true }, "defender-intel-provider": { "display": "Intel", "is_filterable": true } },
            "operators": { "one": { "position": "attacker-core", "playstyles": ["attacker-intel-provider"] } },
        })
    }

    #[test]
    fn the_season_is_the_one_being_played_unless_another_is_chosen() {
        let (config, played) = (config(), vec!["now".to_string(), "then".to_string()]);
        let f = |season: Option<&str>| Filters { season: season.map(str::to_string), ..Default::default() };
        let of = |season| f(season).season_of(Some(&config), &played);
        assert_eq!((of(None).as_deref(), of(Some("then")).as_deref(), of(Some("")), of(Some("never")).as_deref()), (Some("now"), Some("then"), None, Some("now")));
        assert_eq!([None, Some("now"), Some("then"), Some("")].map(|s| f(s).current(Some(&config), &played)), [true, true, false, false]);
        // Someone who hasn't played this season starts from the last one they did.
        assert_eq!(f(None).season_of(Some(&config), &played[1..]).as_deref(), Some("then"));
    }

    #[test]
    fn roles_are_offered_once_by_name() {
        crate::lang::set(crate::lang::Lang::English);
        let config = config();
        let names = |side: usize| roles(Some(&config), side).into_iter().map(|r| r.1).collect::<Vec<_>>();
        assert_eq!(names(0), ["Every role", "Anchor", "Core", "Intel"]);
        assert_eq!(names(1), ["Every role", "Core", "Intel"]);
        assert!(has_role(Some(&config), "one", "Core") && has_role(Some(&config), "one", "Intel") && !has_role(Some(&config), "one", "Anchor") && !has_role(Some(&config), "two", "Core"));
    }

    #[test]
    fn a_page_begins_with_what_the_settings_say() {
        use crate::siege::cfg::Playlist;
        let mut p = People::default();
        // As it comes, every page has what suits it.
        assert_eq!(Filters::usual(&p), Filters::default());
        p.playlist = Playlist::Solo;
        let spans: Vec<_> = Range::ALL.iter().map(|r| {
            p.range = *r;
            let f = Filters::usual(&p);
            assert_eq!(f.playlist.as_deref(), Some("ranked-solo"));
            (f.span, f.season)
        }).collect();
        let all = Some(String::new());
        assert_eq!(spans, [(None, None), (Some(Span::Season), None), (Some(Span::DayBack), None), (Some(Span::Days(7)), None), (Some(Span::Days(14)), None), (Some(Span::Days(30)), None), (None, all)]);
    }

    #[test]
    fn a_month_is_as_long_as_it_is() {
        let day = |date: &str| tracker::seconds_of(&format!("{date}T00:00:00Z")).unwrap() / 86_400;
        for (date, is) in [("2026-12-23", (23, 31)), ("2026-02-01", (1, 28)), ("2024-02-29", (29, 29)), ("2026-04-30", (30, 30)), ("2027-01-31", (31, 31))] {
            assert_eq!(in_month(day(date)), is, "{date}");
        }
    }
}
