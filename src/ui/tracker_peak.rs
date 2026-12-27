//! The best rank a player ever had, over every season and every ranked queue, and the badge it
//! had when they reached it.
//!
//! Siege has had three ranking systems, and a Gold II of one is drawn differently from a Gold
//! II of another. So a rank is kept with the season it was reached in, and that season says
//! which badge it gets. Everything that says "highest rank" asks here, and only here.

use super::tracker_look::rank_texture;
use crate::ranks::{self, Tier, When};
use crate::tracker::{self, n};
use eframe::egui::{self, vec2, Color32, Rect, Sense};
use serde_json::Value;

const LEGEND: &str = "legend-division";
/// The records stats.cc keeps by season, one for each ranked queue, by the queue's playlist.
const RECORDS: [(&str, &str); 3] = [("ranked", "ranked_season_records"), ("ranked-solo", "ranked_solo_season_records"), (LEGEND, "legend_season_records")];

/// A rank somebody held, and when.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Held {
    /// As the season's own record writes it: "gold-ii" and "v7-gold-ii" are different badges.
    pub slug: String,
    pub name: String,
    pub points: f64,
    /// The season's name, such as "Twin Shells".
    pub season: String,
    /// The season as numbers, or (0, 0) while the list of seasons isn't in.
    pub when: When,
}

/// The badge a rank had in a season. None for a rank that season didn't have: it is never
/// shown with the badge of another ranking system.
pub(super) fn icon_in(slug: &str, year: u8, season: u8) -> Option<&'static str> {
    if slug == LEGEND {
        return ranks::is_legend_division_available(year, season, None).then_some(ranks::LEGEND_ICON);
    }
    ranks::rank_icon(ranks::of_slug(slug)?.0, year, season)
}

/// Where a rank stands among all others of any season: its tier, and then its division with
/// the highest counting most. Legend Division, which only Champions get into, is above them.
/// The scoreboard goes by the same.
fn height(slug: &str, points: f64, when: When) -> Option<u32> {
    let ranked = slug == LEGEND || ranks::of_slug(slug).is_some_and(|r| r.0.tier != Tier::Unranked);
    ranked.then(|| crate::board::known::height(slug, points.max(0.0) as u32, when))
}

impl Held {
    /// What a season's record says the highest was, or with `last` where the season ended or
    /// stands now. None for one that was never ranked, and while ranks are kept to oneself.
    pub(super) fn of(config: Option<&Value>, season: &str, record: &Value, last: bool) -> Option<Held> {
        if super::tracker_look::no_ranks() {
            return None;
        }
        let (rank, points) = if last { ("rank", "rank_points") } else { ("max_rank", "max_rank_points") };
        let slug = record[rank].as_str()?;
        height(slug, 0.0, (0, 0))?;
        let about = config.map(|c| &c["seasons"][season]);
        let number = |key: &str| about.and_then(|s| s[key].as_u64()).and_then(|v| u8::try_from(v).ok()).unwrap_or(0);
        Some(Held { slug: slug.to_string(), name: tracker::name(config, "ranks", slug), points: n(&record[points]), season: tracker::name(config, "seasons", season), when: (number("year"), number("season")) })
    }

    /// The badge it had when it was held.
    pub(super) fn icon(&self) -> Option<&'static str> {
        // Until the list of seasons is in, the way the rank is written tells old from new.
        if self.when == (0, 0) { ranks::icon_for_slug(&self.slug) } else { icon_in(&self.slug, self.when.0, self.when.1) }
    }

    /// The ranking system it was reached in: "Ranked 2.0".
    pub(super) fn system(&self) -> Option<&'static str> {
        (self.when != (0, 0)).then(|| ranks::ranking_system(self.when.0, self.when.1)).flatten().map(|e| e.name)
    }

    /// When it was reached: "Ranked 2.0, Y9S3 Twin Shells".
    pub(super) fn said(&self) -> String {
        match self.system() {
            Some(system) => format!("{system}, {} {}", ranks::season_name(self.when), self.season),
            None => self.season.clone(),
        }
    }

    /// Whether this is a better rank than another: by tier, division and points, and the newer
    /// one of two that are level.
    pub(super) fn beats(&self, other: &Held) -> bool {
        (height(&self.slug, self.points, self.when), self.when) > (height(&other.slug, other.points, other.when), other.when)
    }

    /// The badge, with the rank, its points and when it was reached when pointed at.
    pub(super) fn badge(&self, ui: &mut egui::Ui, size: f32) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        self.paint(ui, rect);
        response.on_hover_text(format!("{}, {}\n{}", self.name, tf!("{} RP", super::tracker_look::num(self.points)), self.said()))
    }

    pub(super) fn paint(&self, ui: &egui::Ui, rect: Rect) {
        if let Some(texture) = self.icon().and_then(|name| rank_texture(ui.ctx(), name, rect.width())) {
            ui.painter().image(texture.id(), rect, super::tracker_look::WHOLE, Color32::WHITE);
        }
    }
}

fn best(all: impl Iterator<Item = Held>) -> Option<Held> {
    all.reduce(|a, b| if b.beats(&a) { b } else { a })
}

/// The best rank ever, of all the seasons stats.cc has and every ranked queue.
pub(super) fn highest(config: Option<&Value>, profile: &Value) -> Option<Held> {
    best(RECORDS.iter().filter_map(|r| profile[r.1].as_object()).flatten().filter_map(|(season, record)| Held::of(config, season, record, false)))
}

/// The best rank of one season, in one playlist or in every ranked queue it had.
pub(super) fn season_high(config: Option<&Value>, profile: &Value, season: &str, playlist: Option<&str>) -> Option<Held> {
    in_season(config, profile, season, playlist, false)
}

/// Where a season ended, or stands while it is being played.
pub(super) fn season_end(config: Option<&Value>, profile: &Value, season: &str, playlist: Option<&str>) -> Option<Held> {
    in_season(config, profile, season, playlist, true)
}

fn in_season(config: Option<&Value>, profile: &Value, season: &str, playlist: Option<&str>, last: bool) -> Option<Held> {
    best(RECORDS.iter().filter(|r| playlist.is_none_or(|p| p == r.0)).filter_map(|r| Held::of(config, season, &profile[r.1][season], last)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> Value {
        let season = |display: &str, year: u8, season: u8| json!({ "display": display, "year": year, "season": season });
        json!({
            "seasons": { "old": season("Old Dust", 5, 2), "twin": season("Twin Shells", 9, 3), "later": season("Later On", 10, 1), "new": season("New Order", 11, 2), "now": season("Now", 11, 4) },
            "ranks": { "gold-ii": { "display": "Gold II" }, "v7-gold-ii": { "display": "Gold II" }, "champion": { "display": "Champion" } },
        })
    }

    fn record(rank: &str, points: u32) -> Value {
        json!({ "max_rank": rank, "max_rank_points": points })
    }

    fn high(ranked: Value, solo: Value, legend: Value) -> Option<(String, String)> {
        highest(Some(&config()), &json!({ "ranked_season_records": ranked, "ranked_solo_season_records": solo, "legend_season_records": legend })).map(|h| (h.slug, h.season))
    }

    #[test]
    fn the_best_rank_is_looked_for_in_every_season_and_queue() {
        let is = |rank: &str, season: &str| Some((rank.to_string(), season.to_string()));
        // A rank of Ranked 2.0 counts as much as one of today, though it is written differently.
        assert_eq!(high(json!({ "twin": record("emerald-v", 3543), "new": record("v7-gold-ii", 2922) }), json!({ "now": record("v7-gold-iv", 2607) }), json!({})), is("emerald-v", "Twin Shells"));
        // Solo has its own record, and so has the one season of Ranked 1.0 here.
        assert_eq!(high(json!({ "now": record("v7-gold-ii", 2800) }), json!({ "now": record("v7-platinum-v", 3010) }), json!({})), is("v7-platinum-v", "Now"));
        assert_eq!(high(json!({ "old": record("diamond", 4700), "now": record("v7-emerald-i", 3990) }), json!({}), json!({})), is("diamond", "Old Dust"));
        // Tier first, then the division, then the points, then the newer season.
        assert_eq!(high(json!({ "twin": record("gold-i", 2900), "new": record("v7-gold-ii", 2999) }), json!({}), json!({})), is("gold-i", "Twin Shells"));
        assert_eq!(high(json!({ "twin": record("gold-ii", 2850), "new": record("v7-gold-ii", 2840) }), json!({}), json!({})), is("gold-ii", "Twin Shells"));
        assert_eq!(high(json!({ "later": record("gold-ii", 2850), "new": record("v7-gold-ii", 2850), "twin": record("gold-ii", 2850) }), json!({}), json!({})), is("v7-gold-ii", "New Order"));
        // The points of Ranked 1.0 were another count, so of two alike the newer one is shown. And a
        // tier that was one rank only says that it was reached.
        assert_eq!(high(json!({ "old": record("platinum-ii", 3900), "twin": record("platinum-ii", 3350) }), json!({}), json!({})), is("platinum-ii", "Twin Shells"));
        assert_eq!(high(json!({ "old": record("diamond", 4700), "twin": record("diamond-iii", 4220) }), json!({}), json!({})), is("diamond-iii", "Twin Shells"));
        // Never ranked is no rank, not the lowest one.
        assert_eq!(high(json!({ "now": record("v7-unranked", 0), "twin": { "max_rank": null } }), json!({}), json!({})), None);
        assert_eq!(highest(None, &json!({})), None);
    }

    #[test]
    fn a_champion_without_a_division_is_placed_by_points() {
        let is = |rank: &str| Some(rank.to_string());
        let of = |old: u32, new: &str, points: u32| high(json!({ "twin": record("champion", old), "new": record(new, points) }), json!({}), json!({})).map(|h| h.0);
        assert_eq!(of(4650, "v7-champion-v", 4599), is("champion"));
        assert_eq!(of(4650, "v7-champion-iii", 4700), is("v7-champion-iii"));
        assert_eq!(of(5300, "v7-champion-i", 4950), is("champion"));
        assert_eq!(of(4500, "v7-diamond-i", 4499), is("champion"));
        let place = |slug: &str, points: f64| height(slug, points, (0, 0)).unwrap() / 10_000;
        let today = ["v", "iv", "iii", "ii", "i"].map(|d| place(&format!("v7-champion-{d}"), 0.0));
        assert_eq!([4400.0, 4599.0, 4600.0, 4799.0, 4899.0, 6000.0].map(|p| place("champion", p)), [0, 0, 1, 2, 3, 4].map(|n| today[n]));
        // Only Champions play in the Legend Division.
        assert_eq!(high(json!({ "now": record("v7-champion-i", 5000) }), json!({}), json!({ "now": record("legend-division", 100) })).map(|h| h.0), is("legend-division"));
    }

    #[test]
    fn a_badge_is_of_the_system_the_rank_was_reached_in() {
        let held = |season: &str, rank: &str| Held::of(Some(&config()), season, &record(rank, 2850), false).unwrap();
        let (old, twin, new) = (held("old", "gold-ii"), held("twin", "gold-ii"), held("new", "v7-gold-ii"));
        assert_eq!((old.system(), twin.system(), new.system()), (Some("Ranked 1.0"), Some("Ranked 2.0"), Some("Ranked 3.0")));
        assert_eq!((twin.icon(), new.icon()), (ranks::icon_for_slug("gold-ii"), ranks::icon_for_slug("v7-gold-ii")));
        assert!(old.icon().is_some() && twin.icon() != new.icon());
        assert_eq!((twin.said().as_str(), twin.name.as_str()), ("Ranked 2.0, Y9S3 Twin Shells", "Gold II"));
        // A rank its season didn't have gets no badge, least of all another system's.
        assert_eq!((icon_in("emerald-i", 5, 2), icon_in("champion", 11, 2), icon_in("legend-division", 9, 3)), (None, None, None));
        // Without the list of seasons the way it is written still tells old from new.
        let bare = Held::of(None, "twin", &record("gold-ii", 2850), false).unwrap();
        assert_eq!((bare.icon(), bare.system()), (twin.icon(), None));
    }

    #[test]
    fn a_season_has_its_own_highest() {
        let profile = json!({ "ranked_season_records": { "twin": record("emerald-v", 3543), "now": record("v7-gold-iv", 2647) }, "ranked_solo_season_records": { "now": record("v7-gold-iii", 2701) } });
        assert_eq!(season_high(Some(&config()), &profile, "now", None).map(|h| h.slug), Some("v7-gold-iii".to_string()));
        assert_eq!(season_high(Some(&config()), &profile, "new", None), None);
        // One playlist alone is its own record, and where it ended isn't how high it got.
        assert_eq!(season_high(Some(&config()), &profile, "now", Some("ranked")).map(|h| h.points), Some(2647.0));
        assert_eq!(season_high(Some(&config()), &profile, "now", Some("unranked")), None);
        let ended = json!({ "ranked_season_records": { "twin": { "max_rank": "emerald-v", "max_rank_points": 3543, "rank": "gold-ii", "rank_points": 2810 } } });
        assert_eq!(season_end(Some(&config()), &ended, "twin", None).map(|h| (h.slug, h.points)), Some(("gold-ii".to_string(), 2810.0)));
    }
}
