//! Rainbow Six Siege's ranks through the years: which ranks a season had, in what order, under
//! which ranking system, and the picture for each. Everything that shows a rank asks here.
//!
//! The pictures are cut from four reference sheets by `examples/extract_ranks.rs` and built
//! into the app, so nothing is fetched to draw a rank. Seasons are a year and a season number,
//! always compared as numbers.

/// A season: its year and its number in the year. The game before its first season is (0, 0).
pub type When = (u8, u8);
/// A day: year, month, day.
pub type Day = (u16, u8, u8);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tier {
    Unranked,
    Copper,
    Bronze,
    Silver,
    Gold,
    Platinum,
    Emerald,
    Diamond,
    Champion,
}

impl Tier {
    pub fn name(self) -> &'static str {
        match self {
            Tier::Unranked => "Unranked",
            Tier::Copper => "Copper",
            Tier::Bronze => "Bronze",
            Tier::Silver => "Silver",
            Tier::Gold => "Gold",
            Tier::Platinum => "Platinum",
            Tier::Emerald => "Emerald",
            Tier::Diamond => "Diamond",
            Tier::Champion => "Champion",
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Tier::Unranked => "unranked",
            Tier::Copper => "copper",
            Tier::Bronze => "bronze",
            Tier::Silver => "silver",
            Tier::Gold => "gold",
            Tier::Platinum => "platinum",
            Tier::Emerald => "emerald",
            Tier::Diamond => "diamond",
            Tier::Champion => "champion",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Generation {
    Ranked1,
    Ranked2,
    Ranked3,
}

/// A rank: its tier and its division, 5 the lowest and 1 the highest. A rank that has no
/// divisions (Unranked, the old single Diamond, the old single Champion) has division 0.
/// A division is never a place on a leaderboard; that is kept apart, with the player's record.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Rank {
    pub tier: Tier,
    pub division: u8,
}

impl Rank {
    pub const UNRANKED: Rank = Rank { tier: Tier::Unranked, division: 0 };

    pub const fn new(tier: Tier, division: u8) -> Rank {
        Rank { tier, division }
    }

    /// Its name in the registry, the same in every season: "gold-4", "diamond", "unranked".
    pub fn id(self) -> String {
        if self.division == 0 { self.tier.slug().to_string() } else { format!("{}-{}", self.tier.slug(), self.division) }
    }

    pub fn roman(self) -> &'static str {
        ["", "I", "II", "III", "IV", "V"].get(self.division as usize).copied().unwrap_or("")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Playlist {
    Ranked,
    RankedSoloDuo,
    RankedFlex,
    /// Its own solo queue for Champions who qualify. Not a rank on the ladder.
    Legend,
}

impl Playlist {
    pub fn name(self) -> &'static str {
        match self {
            Playlist::Ranked => "Ranked",
            Playlist::RankedSoloDuo => "Ranked Solo/Duo",
            Playlist::RankedFlex => "Ranked Flex",
            Playlist::Legend => "Legend Division",
        }
    }
}

/// A stretch of seasons with one ladder. A new stretch is a new line here and nothing else.
pub struct Era {
    pub from: When,
    pub name: &'static str,
    pub generation: Generation,
    /// The reference sheet its pictures were drawn for.
    pub source: &'static str,
    /// The ladder from the bottom up: each tier and its divisions, lowest first.
    ladder: &'static [(Tier, &'static [u8])],
}

const FIVE: &[u8] = &[5, 4, 3, 2, 1];
const FOUR: &[u8] = &[4, 3, 2, 1];
const THREE: &[u8] = &[3, 2, 1];
const ONE: &[u8] = &[0];
const SHEET_1: &str = "R6-Ranked-1.0.jpg";
const SHEET_2: &str = "R6-Ranked-2.0.jpg";
const SHEET_3: &str = "R6-Ranked-3.0-Launch.jpg";
const SHEET_4: &str = "R6-Y11S4-Ranks.jpg";
const RANKED_3: &[(Tier, &[u8])] = &[(Tier::Copper, FIVE), (Tier::Bronze, FIVE), (Tier::Silver, FIVE), (Tier::Gold, FIVE), (Tier::Platinum, FIVE), (Tier::Emerald, FIVE), (Tier::Diamond, FIVE), (Tier::Champion, FIVE)];

pub static ERAS: &[Era] = &[
    // December 2015 and Y1S1 to Y4S2: Ranked in beta until Y4S2. Gold IV comes from sheet 2.
    Era { from: (0, 0), name: "Ranked 1.0", generation: Generation::Ranked1, source: SHEET_1, ladder: &[(Tier::Copper, FOUR), (Tier::Bronze, FOUR), (Tier::Silver, FOUR), (Tier::Gold, FOUR), (Tier::Platinum, THREE), (Tier::Diamond, ONE)] },
    // Y4S3 Ember Rise: Champion, and a fifth division of Copper, Bronze and Silver; Gold IV goes.
    Era { from: (4, 3), name: "Ranked 1.0", generation: Generation::Ranked1, source: SHEET_1, ladder: &[(Tier::Copper, FIVE), (Tier::Bronze, FIVE), (Tier::Silver, FIVE), (Tier::Gold, THREE), (Tier::Platinum, THREE), (Tier::Diamond, ONE), (Tier::Champion, ONE)] },
    // Y6S3 Crystal Guard: Diamond in three.
    Era { from: (6, 3), name: "Ranked 1.0", generation: Generation::Ranked1, source: SHEET_1, ladder: &[(Tier::Copper, FIVE), (Tier::Bronze, FIVE), (Tier::Silver, FIVE), (Tier::Gold, THREE), (Tier::Platinum, THREE), (Tier::Diamond, THREE), (Tier::Champion, ONE)] },
    // Y7S4 Solar Raid: Ranked 2.0. Emerald, and five divisions of everything below Champion.
    Era { from: (7, 4), name: "Ranked 2.0", generation: Generation::Ranked2, source: SHEET_2, ladder: &[(Tier::Copper, FIVE), (Tier::Bronze, FIVE), (Tier::Silver, FIVE), (Tier::Gold, FIVE), (Tier::Platinum, FIVE), (Tier::Emerald, FIVE), (Tier::Diamond, FIVE), (Tier::Champion, ONE)] },
    // Y11S2 System Override: Ranked 3.0. New pictures, Champion in five.
    Era { from: (11, 2), name: "Ranked 3.0", generation: Generation::Ranked3, source: SHEET_3, ladder: RANKED_3 },
    // Y11S3 Split Fire: the same ladder; Legend Division opens part-way through.
    Era { from: (11, 3), name: "Ranked 3.0", generation: Generation::Ranked3, source: SHEET_4, ladder: RANKED_3 },
];

/// The season Legend Division opened in, and the day of the mid-season update that opened it.
pub const LEGEND_SEASON: When = (11, 3);
pub const LEGEND_DAY: Day = (2026, 10, 15);
/// The season Ranked split into Solo/Duo and Flex.
pub const SPLIT_SEASON: When = (11, 4);

/// Whether this is a season at all: the game before Y1S1, or a year with seasons 1 to 4.
pub fn is_season(year: u8, season: u8) -> bool {
    (year, season) == (0, 0) || (year >= 1 && (1..=4).contains(&season))
}

/// The ladder a season was played on.
pub fn ranking_system(year: u8, season: u8) -> Option<&'static Era> {
    if !is_season(year, season) {
        return None;
    }
    ERAS.iter().rev().find(|e| e.from <= (year, season))
}

fn ladder_of(era: &Era) -> Vec<Rank> {
    std::iter::once(Rank::UNRANKED).chain(era.ladder.iter().flat_map(|(tier, divisions)| divisions.iter().map(move |d| Rank::new(*tier, *d)))).collect()
}

/// A season's ranks, Unranked first and then from the lowest up. Legend Division is not among
/// them: it is a playlist. The day changes nothing here; no rank has come or gone mid-season.
pub fn available_ranks(year: u8, season: u8, _day: Option<Day>) -> Vec<Rank> {
    ranking_system(year, season).map(ladder_of).unwrap_or_default()
}

pub fn is_rank_available(rank: Rank, year: u8, season: u8, day: Option<Day>) -> bool {
    available_ranks(year, season, day).contains(&rank)
}

/// Where a rank stands in its season: 0 for Unranked, then counting up the ladder.
pub fn rank_order(rank: Rank, year: u8, season: u8) -> Option<usize> {
    available_ranks(year, season, None).iter().position(|r| *r == rank)
}

/// "Gold IV", "Diamond", "Unranked". None for a rank its season didn't have.
pub fn rank_display_name(rank: Rank, year: u8, season: u8) -> Option<String> {
    is_rank_available(rank, year, season, None).then(|| if rank.division == 0 { rank.tier.name().to_string() } else { format!("{} {}", rank.tier.name(), rank.roman()) })
}

/// Legend Division: from the mid-season update of Y11S3. Without a day, the whole of that
/// season counts, since a season is all that is known.
pub fn is_legend_division_available(year: u8, season: u8, day: Option<Day>) -> bool {
    if !is_season(year, season) {
        return false;
    }
    match (year, season).cmp(&LEGEND_SEASON) {
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => day.is_none_or(|d| d >= LEGEND_DAY),
        std::cmp::Ordering::Greater => true,
    }
}

/// The playlists that keep a rank in a season. Each keeps its own record of a player.
pub fn available_playlists(year: u8, season: u8, day: Option<Day>) -> Vec<Playlist> {
    if !is_season(year, season) {
        return Vec::new();
    }
    let mut out = if (year, season) >= SPLIT_SEASON { vec![Playlist::RankedSoloDuo, Playlist::RankedFlex] } else { vec![Playlist::Ranked] };
    if is_legend_division_available(year, season, day) {
        out.push(Playlist::Legend);
    }
    out
}

/// The picture for a rank in a season, as the name of a built-in picture. None for a rank the
/// season didn't have: an old rank is never shown as a newer one.
pub fn rank_icon(rank: Rank, year: u8, season: u8) -> Option<&'static str> {
    let era = ranking_system(year, season)?;
    if !ladder_of(era).contains(&rank) {
        return None;
    }
    let family = if era.generation == Generation::Ranked3 { "ranked-3" } else { "legacy" };
    // The single Diamond of the early seasons wears the Diamond I badge.
    let file = if rank == Rank::new(Tier::Diamond, 0) { "diamond-1".to_string() } else { rank.id() };
    let name = format!("{family}/{file}");
    ART.iter().find(|a| a.0 == name).map(|a| a.0)
}

/// Legend Division's emblem.
pub const LEGEND_ICON: &str = "legend/legend";

/// Everything about a rank as it stood in a season. Not every part is shown by the app today.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Meta {
    pub id: String,
    pub name: String,
    pub tier: Tier,
    pub division: u8,
    pub roman: &'static str,
    pub generation: Generation,
    pub system: &'static str,
    pub icon: Option<&'static str>,
    /// The sheet the season's pictures were drawn for.
    pub source: &'static str,
    pub order: usize,
    /// Every stretch of seasons the rank was on the ladder: first season, and the last if it ended.
    pub ranges: Vec<(When, Option<When>)>,
    pub introduced: When,
    /// The first season without it, if it ever left; and the season it came back, if it did.
    pub removed: Option<When>,
    pub reintroduced: Option<When>,
    pub playlists: Vec<Playlist>,
    /// Whether a picture for it was supplied. Kept apart from whether the rank existed.
    pub has_art: bool,
}

fn before(when: When) -> When {
    match when {
        (1, 1) => (0, 0),
        (y, 1) => (y - 1, 4),
        (y, s) => (y, s - 1),
    }
}

/// The stretches of seasons a rank was on the ladder.
pub fn rank_ranges(rank: Rank) -> Vec<(When, Option<When>)> {
    let mut out: Vec<(When, Option<When>)> = Vec::new();
    let mut open = false;
    for era in ERAS {
        let has = ladder_of(era).contains(&rank);
        if has && !open {
            out.push((era.from, None));
        } else if !has && open {
            if let Some(last) = out.last_mut() {
                last.1 = Some(before(era.from));
            }
        }
        open = has;
    }
    out
}

pub fn historical_rank_metadata(rank: Rank, year: u8, season: u8) -> Option<Meta> {
    let era = ranking_system(year, season)?;
    let order = rank_order(rank, year, season)?;
    let ranges = rank_ranges(rank);
    let after = |w: When| if w.1 == 4 { (w.0 + 1, 1) } else if w == (0, 0) { (1, 1) } else { (w.0, w.1 + 1) };
    let icon = rank_icon(rank, year, season);
    Some(Meta {
        id: rank.id(),
        name: rank_display_name(rank, year, season)?,
        tier: rank.tier,
        division: rank.division,
        roman: rank.roman(),
        generation: era.generation,
        system: era.name,
        icon,
        source: era.source,
        order,
        introduced: ranges.first()?.0,
        removed: ranges.first()?.1.map(after),
        reintroduced: ranges.get(1).map(|r| r.0),
        ranges,
        playlists: available_playlists(year, season, None).into_iter().filter(|p| *p != Playlist::Legend).collect(),
        has_art: icon.is_some(),
    })
}

/// The rank stats.cc means by a name, and whether it is one of Ranked 3.0.
pub fn of_slug(slug: &str) -> Option<(Rank, bool)> {
    let (new, rest) = match slug.strip_prefix("v7-") {
        Some(rest) => (true, rest),
        None => (false, slug),
    };
    let (tier, division) = match rest.rsplit_once('-') {
        Some((tier, roman)) => (tier, ["i", "ii", "iii", "iv", "v"].iter().position(|r| *r == roman)? as u8 + 1),
        None => (rest, 0),
    };
    let tier = [Tier::Unranked, Tier::Copper, Tier::Bronze, Tier::Silver, Tier::Gold, Tier::Platinum, Tier::Emerald, Tier::Diamond, Tier::Champion].into_iter().find(|t| t.slug() == tier)?;
    Some((Rank::new(tier, division), new))
}

/// The picture a rank had in the season somebody was in it, by the name stats.cc has for it.
pub fn icon_in(slug: &str, year: u8, season: u8) -> Option<&'static str> {
    of_slug(slug).filter(|(_, new)| ranking_system(year, season).is_some_and(|e| (e.generation == Generation::Ranked3) == *new)).and_then(|(rank, _)| rank_icon(rank, year, season)).or_else(|| icon_for_slug(slug))
}

/// The picture for a rank as stats.cc names it: "gold-iv" and "champion" are the old badges,
/// "v7-gold-iv" the Ranked 3.0 ones, "legend-division" the Legend emblem.
pub fn icon_for_slug(slug: &str) -> Option<&'static str> {
    if slug == "legend-division" {
        return Some(LEGEND_ICON);
    }
    // Its picture is the one it had in the newest season of its kind that had it.
    let (rank, new) = of_slug(slug)?;
    ERAS.iter().rev().filter(|e| (e.generation == Generation::Ranked3) == new).find_map(|e| rank_icon(rank, e.from.0, e.from.1))
}

/// A season as it is written: "Y7S4"; the game before its first season is "2015".
pub fn season_name(when: When) -> String {
    if when == (0, 0) { "2015".to_string() } else { format!("Y{}S{}", when.0, when.1) }
}

/// A built-in picture's PNG.
pub fn art(name: &str) -> Option<&'static [u8]> {
    ART.iter().find(|a| a.0 == name).map(|a| a.1)
}

macro_rules! art {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/ranks/", $name, ".png")) as &[u8])),*]
    };
}

/// Every picture, by name: 37 old badges, 41 Ranked 3.0 badges and the Legend emblem.
pub static ART: &[(&str, &[u8])] = art![
    "legacy/bronze-1",
    "legacy/bronze-2",
    "legacy/bronze-3",
    "legacy/bronze-4",
    "legacy/bronze-5",
    "legacy/champion",
    "legacy/copper-1",
    "legacy/copper-2",
    "legacy/copper-3",
    "legacy/copper-4",
    "legacy/copper-5",
    "legacy/diamond-1",
    "legacy/diamond-2",
    "legacy/diamond-3",
    "legacy/diamond-4",
    "legacy/diamond-5",
    "legacy/emerald-1",
    "legacy/emerald-2",
    "legacy/emerald-3",
    "legacy/emerald-4",
    "legacy/emerald-5",
    "legacy/gold-1",
    "legacy/gold-2",
    "legacy/gold-3",
    "legacy/gold-4",
    "legacy/gold-5",
    "legacy/platinum-1",
    "legacy/platinum-2",
    "legacy/platinum-3",
    "legacy/platinum-4",
    "legacy/platinum-5",
    "legacy/silver-1",
    "legacy/silver-2",
    "legacy/silver-3",
    "legacy/silver-4",
    "legacy/silver-5",
    "legacy/unranked",
    "ranked-3/bronze-1",
    "ranked-3/bronze-2",
    "ranked-3/bronze-3",
    "ranked-3/bronze-4",
    "ranked-3/bronze-5",
    "ranked-3/champion-1",
    "ranked-3/champion-2",
    "ranked-3/champion-3",
    "ranked-3/champion-4",
    "ranked-3/champion-5",
    "ranked-3/copper-1",
    "ranked-3/copper-2",
    "ranked-3/copper-3",
    "ranked-3/copper-4",
    "ranked-3/copper-5",
    "ranked-3/diamond-1",
    "ranked-3/diamond-2",
    "ranked-3/diamond-3",
    "ranked-3/diamond-4",
    "ranked-3/diamond-5",
    "ranked-3/emerald-1",
    "ranked-3/emerald-2",
    "ranked-3/emerald-3",
    "ranked-3/emerald-4",
    "ranked-3/emerald-5",
    "ranked-3/gold-1",
    "ranked-3/gold-2",
    "ranked-3/gold-3",
    "ranked-3/gold-4",
    "ranked-3/gold-5",
    "ranked-3/platinum-1",
    "ranked-3/platinum-2",
    "ranked-3/platinum-3",
    "ranked-3/platinum-4",
    "ranked-3/platinum-5",
    "ranked-3/silver-1",
    "ranked-3/silver-2",
    "ranked-3/silver-3",
    "ranked-3/silver-4",
    "ranked-3/silver-5",
    "ranked-3/unranked",
    "legend/legend",
];

#[cfg(test)]
mod tests {
    use super::*;
    use Tier::*;

    fn has(y: u8, s: u8, tier: Tier, division: u8) -> bool {
        is_rank_available(Rank::new(tier, division), y, s, None)
    }

    /// Ranked places in a season, Unranked aside.
    fn places(y: u8, s: u8) -> usize {
        available_ranks(y, s, None).len() - 1
    }

    fn icon(y: u8, s: u8, tier: Tier, division: u8) -> &'static str {
        rank_icon(Rank::new(tier, division), y, s).unwrap()
    }

    #[test]
    fn before_ember_rise_there_is_gold_four_and_no_champion() {
        assert!(has(4, 2, Gold, 4) && !has(4, 2, Champion, 0) && !has(4, 2, Emerald, 3));
        assert!(!has(4, 2, Copper, 5) && has(4, 2, Diamond, 0) && places(4, 2) == 20);
        // The game before its first season has the same ladder, and no later rank.
        assert_eq!(available_ranks(0, 0, None), available_ranks(1, 1, None));
    }

    #[test]
    fn ember_rise_brings_champion_and_a_fifth_division_and_drops_gold_four() {
        assert!(has(4, 3, Champion, 0) && !has(4, 3, Gold, 4));
        assert!(has(4, 3, Copper, 5) && has(4, 3, Bronze, 5) && has(4, 3, Silver, 5));
        assert_eq!(places(4, 3), 23);
    }

    #[test]
    fn diamond_is_one_rank_until_crystal_guard() {
        assert!(has(6, 2, Diamond, 0) && !has(6, 2, Diamond, 1) && !has(6, 2, Diamond, 3));
        assert_eq!(rank_display_name(Rank::new(Diamond, 0), 6, 2).as_deref(), Some("Diamond"));
        // It wears the Diamond I badge, under its own name.
        assert_eq!(icon(6, 2, Diamond, 0), "legacy/diamond-1");
        assert!(has(6, 3, Diamond, 3) && has(6, 3, Diamond, 2) && has(6, 3, Diamond, 1) && !has(6, 3, Diamond, 0));
        assert_eq!(rank_display_name(Rank::new(Diamond, 1), 6, 3).as_deref(), Some("Diamond I"));
    }

    #[test]
    fn the_last_season_of_ranked_one() {
        let era = ranking_system(7, 3).unwrap();
        assert_eq!((places(7, 3), era.generation, era.source), (25, Generation::Ranked1, "R6-Ranked-1.0.jpg"));
        assert!(!has(7, 3, Emerald, 1) && has(7, 3, Champion, 0) && !has(7, 3, Champion, 1));
        assert!(available_ranks(7, 3, None).iter().all(|r| rank_icon(*r, 7, 3).is_some_and(|i| i.starts_with("legacy/"))));
    }

    #[test]
    fn ranked_two() {
        let era = ranking_system(7, 4).unwrap();
        assert_eq!((places(7, 4), era.generation, era.source), (36, Generation::Ranked2, "R6-Ranked-2.0.jpg"));
        assert!(has(7, 4, Emerald, 5) && has(7, 4, Gold, 4) && has(7, 4, Gold, 5) && has(7, 4, Platinum, 4) && has(7, 4, Platinum, 5) && has(7, 4, Diamond, 4) && has(7, 4, Diamond, 5));
        assert!(has(7, 4, Champion, 0) && !has(7, 4, Champion, 5));
        // Its last season: still the old pictures, one Champion, no Legend Division.
        assert_eq!(ranking_system(11, 1).unwrap().generation, Generation::Ranked2);
        assert_eq!(icon(11, 1, Champion, 0), "legacy/champion");
        assert!(has(11, 1, Champion, 0) && !is_legend_division_available(11, 1, None));
    }

    #[test]
    fn ranked_three() {
        let era = ranking_system(11, 2).unwrap();
        assert_eq!((places(11, 2), era.generation, era.source), (40, Generation::Ranked3, "R6-Ranked-3.0-Launch.jpg"));
        assert!((1..=5).all(|d| has(11, 2, Champion, d)) && !has(11, 2, Champion, 0));
        assert!(!is_legend_division_available(11, 2, None) && !is_legend_division_available(11, 2, Some((2026, 12, 1))));
        // The old Champion badge is never shown in Ranked 3.0.
        assert_eq!(rank_icon(Rank::new(Champion, 0), 11, 2), None);
        assert_eq!(icon(11, 2, Champion, 1), "ranked-3/champion-1");
        assert!(available_ranks(11, 2, None).iter().all(|r| rank_icon(*r, 11, 2).is_some_and(|i| i.starts_with("ranked-3/"))));
    }

    #[test]
    fn legend_division_opens_mid_season_and_is_not_a_rank() {
        assert!(!is_legend_division_available(11, 3, Some((2026, 10, 14))));
        assert!(is_legend_division_available(11, 3, Some((2026, 10, 15))));
        assert!(is_legend_division_available(11, 3, None));
        // All five Champion divisions stay, and the ladder is still forty places.
        assert!((1..=5).all(|d| has(11, 3, Champion, d)) && places(11, 3) == 40);
        assert!(available_playlists(11, 3, Some((2026, 10, 15))).contains(&Playlist::Legend));
        assert!(!available_playlists(11, 3, Some((2026, 9, 20))).contains(&Playlist::Legend));
        assert!(art(LEGEND_ICON).is_some());
        assert_eq!(ranking_system(11, 3).unwrap().source, "R6-Y11S4-Ranks.jpg");
    }

    #[test]
    fn the_current_season_has_three_playlists_each_its_own() {
        assert_eq!(available_playlists(11, 4, None), vec![Playlist::RankedSoloDuo, Playlist::RankedFlex, Playlist::Legend]);
        assert_eq!(available_playlists(11, 1, None), vec![Playlist::Ranked]);
        assert_eq!(ranking_system(11, 4).unwrap().source, "R6-Y11S4-Ranks.jpg");
        assert_eq!(places(11, 4), 40);
        // A season yet to come keeps the newest ladder until a line is added for it.
        assert_eq!(places(12, 1), 40);
    }

    #[test]
    fn seasons_are_compared_as_numbers() {
        // "Y10S4" sorts before "Y9S1" as text; as numbers it is later, and is Ranked 2.0.
        assert_eq!(ranking_system(10, 4).unwrap().generation, Generation::Ranked2);
        assert_eq!(ranking_system(9, 1).unwrap().generation, Generation::Ranked2);
        assert_eq!(ranking_system(11, 2).unwrap().generation, Generation::Ranked3);
        assert!(ranking_system(5, 0).is_none() && ranking_system(5, 5).is_none() && available_ranks(3, 9, None).is_empty());
    }

    #[test]
    fn ranks_run_from_the_lowest_up_with_no_name_twice() {
        for (y, s) in [(0, 0), (1, 1), (4, 2), (4, 3), (6, 2), (6, 3), (7, 3), (7, 4), (11, 1), (11, 2), (11, 3), (11, 4)] {
            let ranks = available_ranks(y, s, None);
            assert_eq!(ranks[0], Rank::UNRANKED);
            let ids: std::collections::HashSet<String> = ranks.iter().map(|r| r.id()).collect();
            assert_eq!(ids.len(), ranks.len(), "Y{y}S{s}");
            // Tiers climb, and within a tier the division number falls.
            for pair in ranks[1..].windows(2) {
                let up = (pair[1].tier as u8, std::cmp::Reverse(pair[1].division)) > (pair[0].tier as u8, std::cmp::Reverse(pair[0].division));
                assert!(up, "Y{y}S{s}: {:?} then {:?}", pair[0], pair[1]);
            }
            for (n, r) in ranks.iter().enumerate() {
                assert_eq!(rank_order(*r, y, s), Some(n));
                // Every rank of every season has a picture and a name.
                assert!(rank_icon(*r, y, s).is_some_and(|i| art(i).is_some()), "Y{y}S{s} {r:?}");
                assert!(rank_display_name(*r, y, s).is_some());
            }
        }
        assert_eq!(rank_display_name(Rank::new(Gold, 4), 5, 1), None);
        assert_eq!(rank_order(Rank::new(Emerald, 1), 7, 3), None);
    }

    #[test]
    fn gold_four_left_and_came_back() {
        let meta = historical_rank_metadata(Rank::new(Gold, 4), 8, 1).unwrap();
        assert_eq!(meta.ranges, vec![((0, 0), Some((4, 2))), ((7, 4), None)]);
        assert_eq!((meta.introduced, meta.removed, meta.reintroduced), ((0, 0), Some((4, 3)), Some((7, 4))));
        assert_eq!((meta.name.as_str(), meta.roman, meta.icon, meta.has_art), ("Gold IV", "IV", Some("legacy/gold-4"), true));
        assert_eq!(historical_rank_metadata(Rank::new(Gold, 4), 5, 1), None);
        // The single Diamond, the single Champion, Emerald and the five Champions.
        assert_eq!(rank_ranges(Rank::new(Diamond, 0)), vec![((0, 0), Some((6, 2)))]);
        assert_eq!(rank_ranges(Rank::new(Champion, 0)), vec![((4, 3), Some((11, 1)))]);
        assert_eq!(rank_ranges(Rank::new(Emerald, 2)), vec![((7, 4), None)]);
        assert_eq!(rank_ranges(Rank::new(Champion, 3)), vec![((11, 2), None)]);
        let now = historical_rank_metadata(Rank::new(Champion, 1), 11, 4).unwrap();
        assert_eq!((now.order, now.playlists.clone(), now.system), (40, vec![Playlist::RankedSoloDuo, Playlist::RankedFlex], "Ranked 3.0"));
    }

    #[test]
    fn every_picture_is_there_is_a_clear_png_and_is_used() {
        assert_eq!(ART.len(), 79);
        let names: std::collections::HashSet<&str> = ART.iter().map(|a| a.0).collect();
        assert_eq!(names.len(), 79);
        let manifest: serde_json::Value = serde_json::from_str(include_str!("../assets/ranks/manifest.json")).unwrap();
        let listed: std::collections::HashSet<&str> = manifest["icons"].as_array().unwrap().iter().filter_map(|i| i["id"].as_str()).collect();
        assert_eq!(listed, names);
        for (name, bytes) in ART {
            let img = image::load_from_memory(bytes).unwrap_or_else(|e| panic!("{name}: {e}")).to_rgba8();
            let (w, h) = img.dimensions();
            assert!(w == h && w >= 150, "{name} is {w}x{h}");
            // The corners are clear, the middle is solid, and nothing solid touches the rim
            // (a clipped badge or a strip of the sheet would).
            assert!([(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].iter().all(|(x, y)| img.get_pixel(*x, *y).0[3] == 0), "{name}: a corner isn't clear");
            let rim = (0..w).flat_map(|i| [(i, 0), (i, h - 1), (0, i), (w - 1, i)]).filter(|(x, y)| img.get_pixel(*x, *y).0[3] > 200).count();
            assert_eq!(rim, 0, "{name}: solid at the rim");
            let solid = img.pixels().filter(|p| p.0[3] > 200).count() as f32 / (w * h) as f32;
            assert!(solid > 0.15, "{name}: only {solid:.2} of it is solid");
            let middle = (w * 2 / 5..w * 3 / 5).flat_map(|x| (h * 2 / 5..h * 3 / 5).map(move |y| (x, y))).filter(|(x, y)| img.get_pixel(*x, *y).0[3] > 200).count() as f32 / ((w / 5) * (h / 5)) as f32;
            assert!(middle > 0.9, "{name}: its middle is {middle:.2} solid");
        }
        // Each is the picture of some rank in some season, or the Legend emblem.
        let mut used: std::collections::HashSet<&str> = std::iter::once(LEGEND_ICON).collect();
        for era in ERAS {
            used.extend(ladder_of(era).iter().filter_map(|r| rank_icon(*r, era.from.0, era.from.1)));
        }
        assert_eq!(used, names);
    }

    #[test]
    fn the_names_stats_cc_uses_find_their_pictures() {
        assert_eq!(icon_for_slug("gold-iv"), Some("legacy/gold-4"));
        assert_eq!(icon_for_slug("v7-gold-iv"), Some("ranked-3/gold-4"));
        assert_eq!(icon_for_slug("champion"), Some("legacy/champion"));
        assert_eq!(icon_for_slug("v7-champion-i"), Some("ranked-3/champion-1"));
        assert_eq!(icon_for_slug("unranked"), Some("legacy/unranked"));
        assert_eq!(icon_for_slug("v7-unranked"), Some("ranked-3/unranked"));
        assert_eq!(icon_for_slug("legend-division"), Some("legend/legend"));
        assert_eq!(icon_for_slug("v7-champion"), None);
        assert_eq!(icon_for_slug("diamond-v"), Some("legacy/diamond-5"));
        assert_eq!((season_name((7, 4)), season_name((0, 0))), ("Y7S4".to_string(), "2015".to_string()));
        assert_eq!(icon_for_slug("gold-vi"), None);
        assert_eq!(icon_for_slug(""), None);
    }
}
