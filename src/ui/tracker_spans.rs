//! Stretches of time over somebody's matches: which matches belong to one, how they went, the
//! stretch of the same length before it, and the evenings and days matches fall into. All of it
//! is worked out here from times alone; the pages only draw it.


use crate::tracker::{self, n};
use serde_json::Value;
use std::ops::Range;

pub(super) const DAY: i64 = 86_400;
const HOUR: i64 = 3600;
/// How long nothing is played for before the next match belongs to another session.
const BREAK: i64 = 2 * HOUR;

/// A stretch of time to look at.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Span {
    /// The latest matches played without a long break between them.
    Session,
    Today,
    Yesterday,
    /// The last 24 hours, back from this moment.
    DayBack,
    /// So many days back from this hour.
    Days(u16),
    #[default]
    Season,
    /// From one day to another, both of them whole; counted in days since 1970.
    Dates(i64, i64),
}

/// What there is to choose from, but for dates of one's own.
pub(super) const SPANS: [Span; 8] = [Span::Session, Span::DayBack, Span::Today, Span::Yesterday, Span::Days(7), Span::Days(14), Span::Days(30), Span::Season];

/// From when until when, in seconds since 1970. The end isn't part of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Reach {
    pub since: i64,
    pub until: i64,
}

impl Reach {
    pub fn holds(&self, at: i64) -> bool {
        at >= self.since && at < self.until
    }

    /// Where the relay adds a player's matches up over this stretch.
    pub fn path(&self, id: &str, playlist: Option<&str>) -> String {
        let only = playlist.map(|p| format!("&playlist={p}")).unwrap_or_default();
        format!("/profile/{id}/summary?end_date={}{only}&start_date={}", stamp(self.until), stamp(self.since))
    }
}

/// A time as the relay takes it.
fn stamp(at: i64) -> String {
    let at = at.max(0);
    format!("{}T{:02}:{:02}:{:02}Z", crate::health::day_of(at as u64), at % DAY / HOUR, at % HOUR / 60, at % 60)
}

/// The day a time falls on for a clock that is `offset` seconds from the world's, counted from 1970.
pub(super) fn day_at(at: i64, offset: i64) -> i64 {
    (at + offset).div_euclid(DAY)
}

/// When a day begins on that clock.
pub(super) fn day_begins(day: i64, offset: i64) -> i64 {
    day * DAY - offset
}

/// A day's date, as 2026-12-23.
pub(super) fn date_of(day: i64) -> String {
    crate::health::day_of((day.max(0) * DAY) as u64)
}

impl Span {
    /// What this covers, now being `now`. The season needs to be told when it began, and the
    /// session when its first match did.
    pub fn reach(self, now: i64, offset: i64, season: Option<i64>, session: Option<i64>) -> Option<Reach> {
        let today = day_at(now, offset);
        let days = |from: i64, to: i64| Reach { since: day_begins(from, offset), until: day_begins(to + 1, offset) };
        // To the full hour, so the same question isn't a new one every second.
        let next = now - now.rem_euclid(HOUR) + HOUR;
        Some(match self {
            Span::Session => Reach { since: session?, until: day_begins(today + 1, offset) },
            Span::Today => days(today, today),
            Span::Yesterday => days(today - 1, today - 1),
            Span::DayBack => Reach { since: next - DAY - HOUR, until: next },
            Span::Days(n) => Reach { since: next - i64::from(n) * DAY, until: next },
            Span::Season => Reach { since: season?, until: day_begins(today + 1, offset) },
            Span::Dates(from, to) => days(from.min(to), from.max(to)),
        })
    }

    /// The stretch just as long right before this one. None where there is none to go by: a day
    /// or a session still going on isn't as long as one that is over, and a season is set
    /// against the season before instead.
    pub fn before(self, now: i64, offset: i64) -> Option<Reach> {
        if matches!(self, Span::Session | Span::Today | Span::Season) {
            return None;
        }
        let r = self.reach(now, offset, None, None)?;
        // Days that aren't over yet are no match for whole ones.
        if matches!(self, Span::Dates(..)) && r.until > now {
            return None;
        }
        Some(Reach { since: r.since - (r.until - r.since), until: r.since })
    }

    pub fn name(self) -> String {
        use super::theme::ts;
        match self {
            Span::Session => ts("Latest session"),
            Span::Today => ts("Today"),
            Span::Yesterday => ts("Yesterday"),
            Span::DayBack => ts("Past 24 hours"),
            Span::Days(7) => ts("Past 7 days"),
            Span::Days(30) => ts("Past 30 days"),
            Span::Days(n) => tf!("Past {} days", n),
            Span::Season => ts("Whole season"),
            Span::Dates(a, b) if a == b => short_day(a),
            Span::Dates(a, b) => tf!("{} to {}", short_day(a.min(b)), short_day(a.max(b))),
        }
    }

    /// What it is compared with, in words.
    pub fn against(self) -> String {
        use super::theme::ts;
        match self {
            Span::Yesterday => ts("vs the day before"),
            Span::DayBack => ts("vs the 24 hours before"),
            Span::Days(n) => tf!("vs the {} days before", n),
            Span::Dates(a, b) if a == b => ts("vs the day before"),
            Span::Dates(a, b) => tf!("vs the {} days before", (a - b).abs() + 1),
            Span::Season => ts("vs last season"),
            Span::Session | Span::Today => String::new(),
        }
    }
}

/// How the matches of a stretch of time went.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub(super) struct Went {
    pub matches: f64,
    pub won: f64,
    pub lost: f64,
    pub kills: f64,
    pub deaths: f64,
    /// Not known where stats.cc only gives a stretch's sums.
    pub headshots: Option<f64>,
    /// Rank points gained and lost, where they are known.
    pub rp: Option<f64>,
    /// Wins in a row when above nought, losses when below. Not known for a whole season.
    pub streak: Option<f64>,
}

impl Went {
    /// Added up from the matches themselves, newest first. Rank points are left out: which
    /// queue's they are is for `points_by_queue` to tell.
    pub fn of<'a>(list: impl Iterator<Item = &'a Value>) -> Went {
        let mut w = Went { headshots: Some(0.0), streak: Some(0.0), ..Default::default() };
        let (mut running, mut streak, mut heads) = (true, 0.0, 0.0);
        for m in list {
            let me = &m["player_summary"];
            let outcome = me["outcome"].as_str().unwrap_or("");
            w.matches += 1.0;
            w.kills += n(&me["kills"]);
            w.deaths += n(&me["deaths"]);
            heads += n(&me["headshots"]);

            let way = match outcome {
                "win" => 1.0,
                "loss" | "abandon" => -1.0,
                // A match nobody won neither makes a run nor ends one.
                _ => continue,
            };
            w.won += f64::from(way > 0.0);
            w.lost += f64::from(outcome == "loss");
            running &= streak * way >= 0.0;
            if running {
                streak += way;
            }
        }
        (w.streak, w.headshots) = (Some(streak), Some(heads));
        w
    }

    /// From stats.cc's own sums over a stretch, with the rank points worked out beside it if they are.
    pub fn summed(s: &Value, rp: Option<f64>) -> Went {
        let g = |k: &str| n(&s[k]);
        Went { matches: g("matches"), won: g("wins"), lost: g("losses"), kills: g("kills"), deaths: g("deaths"), headshots: None, rp: rp.or_else(|| s["rank_points_delta"].as_f64()), streak: s["streak"].as_f64() }
    }

    /// From a season's totals.
    pub fn season(t: &tracker::Totals) -> Went {
        Went { matches: t.matches, won: t.wins, lost: t.losses, kills: t.kills, deaths: t.deaths, headshots: Some(t.headshots), rp: None, streak: None }
    }

    /// The share won, the kills to deaths and so on. None with nothing to work them out from.
    pub fn win_rate(&self) -> Option<f64> {
        (self.matches > 0.0).then(|| tracker::share(self.won, self.matches))
    }
    pub fn kd(&self) -> Option<f64> {
        (self.kills + self.deaths > 0.0).then(|| tracker::ratio(self.kills, self.deaths))
    }
    pub fn kills_a_match(&self) -> Option<f64> {
        (self.matches > 0.0).then(|| self.kills / self.matches)
    }
    pub fn headshot_rate(&self) -> Option<f64> {
        self.headshots.filter(|_| self.kills > 0.0).map(|h| tracker::share(h, self.kills))
    }
}

/// The damage you did in a round, from the matches Padloom followed on this PC: stats.cc has
/// none. The pages leave the figure out where this is None, as it is for everybody else.
pub(super) fn damage_a_round(id: &str, reach: Option<Reach>, playlist: Option<&str>) -> Option<f64> {
    let reach = reach?;
    crate::board::known::dealt(id, [reach.since, reach.until], playlist).map(|[dealt, rounds]| f64::from(dealt) / f64::from(rounds))
}

/// A day in few words, such as "20 Dec", with the year where it isn't this one.
fn short_day(day: i64) -> String {
    let date = date_of(day);
    let this_year = date.get(..4) == date_of(day_at(now(), tracker::clock_offset())).get(..4);
    tracker::date_as(&date, if this_year { "d MMM" } else { "d MMM yyyy" })
}

/// This moment, in seconds since 1970.
pub(super) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub(super) fn ended(m: &Value) -> i64 {
    tracker::seconds_of(m["ended_at"].as_str().unwrap_or("")).unwrap_or(0)
}

fn started(m: &Value) -> i64 {
    tracker::seconds_of(m["started_at"].as_str().unwrap_or("")).unwrap_or_else(|| ended(m))
}

/// The sessions a list of matches falls into, newest first as the list is: each the matches in
/// a row with no long break between one's end and the next one's start.
pub(super) fn sessions(list: &[Value]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for i in 0..list.len() {
        match out.last_mut() {
            // The one before it in the list came after it.
            Some(r) if started(&list[i - 1]) - ended(&list[i]) < BREAK => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// When the latest session began, if the list has any matches.
pub(super) fn session_began(list: &[Value]) -> Option<i64> {
    sessions(list).first().map(|r| started(&list[r.end - 1]))
}

/// A list of matches, newest first, by the day each ended on: the day and where its matches are.
pub(super) fn days(ends: &[i64], offset: i64) -> Vec<(i64, Range<usize>)> {
    let mut out: Vec<(i64, Range<usize>)> = Vec::new();
    for (i, at) in ends.iter().enumerate() {
        let day = day_at(*at, offset);
        match out.last_mut() {
            Some((d, r)) if *d == day => r.end = i + 1,
            _ => out.push((day, i..i + 1)),
        }
    }
    out
}

/// The matches of a list without the ones that are in it twice, which happens where one page of
/// them ends and a match came in before the next was asked for.
pub(super) fn once(list: Vec<Value>) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter().filter(|m| m["id"].as_str().is_none_or(|id| seen.insert(id.to_string()))).collect()
}

/// Which of two comes first where some have no figure: the larger, or the smaller when `up`,
/// and those without one always last.
pub(super) fn order(a: Option<f64>, b: Option<f64>, up: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match (a, b) {
        (Some(a), Some(b)) => if up { a.total_cmp(&b) } else { b.total_cmp(&a) },
        (Some(_), None) => Less,
        (None, Some(_)) => Greater,
        (None, None) => Equal,
    }
}

/// What a table is sorted by, by the number of its column, and whether from the smallest up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Sorted {
    pub by: usize,
    pub up: bool,
}

/// A table comes sorted by its second column, which says how often something was played.
impl Default for Sorted {
    fn default() -> Self {
        Sorted { by: 1, up: false }
    }
}

impl Sorted {
    /// A heading was pressed: the same one turns the order round.
    pub fn press(&mut self, by: usize) {
        *self = Sorted { by, up: self.by == by && !self.up };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(outcome: &str) -> Value {
        json!({ "player_summary": { "outcome": outcome, "kills": 6, "deaths": 4, "headshots": 3 } })
    }

    /// A match from one time to another, on 23 December 2026 or so many days after it.
    fn played(day: i64, from: &str, to: &str) -> Value {
        let date = date_of(day_at(tracker::seconds_of("2026-12-23T00:00:00Z").unwrap(), 0) + day);
        json!({ "id": format!("{date}{from}"), "started_at": format!("{date}T{from}:00Z"), "ended_at": format!("{date}T{to}:00Z") })
    }

    #[test]
    fn a_stretch_of_matches_adds_up() {
        // Newest first.
        let list = ["win", "cancel", "win", "abandon", "win"].map(m);
        let w = Went::of(list.iter());
        assert_eq!((w.matches, w.won, w.lost, w.rp, w.streak), (5.0, 3.0, 0.0, None, Some(2.0)));
        assert_eq!((w.kd(), w.win_rate(), w.headshot_rate()), (Some(1.5), Some(60.0), Some(50.0)));
        let w = Went::of(list[3..].iter());
        assert_eq!(w.streak, Some(-1.0));
        // With no matches there are no figures, rather than noughts.
        let none = Went::of(std::iter::empty());
        assert_eq!((none.matches, none.kd(), none.win_rate(), none.headshot_rate(), none.kills_a_match()), (0.0, None, None, None, None));
        // stats.cc's sums have no headshots in them, which isn't none of them.
        let summed = Went::summed(&json!({ "matches": 7, "wins": 4, "losses": 1, "kills": 42, "deaths": 24, "streak": -1, "rank_points_delta": 144 }), None);
        assert_eq!((summed.headshot_rate(), summed.kd(), summed.rp), (None, Some(1.75), Some(144.0)));
        assert_eq!(Went::summed(&json!({ "matches": 7 }), Some(20.0)).rp, Some(20.0));
    }

    #[test]
    fn a_stretch_is_set_against_one_as_long() {
        let now = tracker::seconds_of("2026-12-24T12:25:00Z").unwrap();
        for span in [Span::DayBack, Span::Days(7), Span::Days(14), Span::Days(30), Span::Yesterday, Span::Dates(20_000, 20_009)] {
            let (is, was) = (span.reach(now, HOUR, None, None).unwrap(), span.before(now, HOUR).unwrap());
            assert_eq!((was.until, was.until - was.since), (is.since, is.until - is.since), "{span:?}");
            assert!(!span.against().is_empty());
        }
        // One still going on has nothing as long before it, and neither have dates that reach past now.
        let today = day_at(now, HOUR);
        for span in [Span::Session, Span::Today, Span::Season, Span::Dates(today - 3, today)] {
            assert_eq!(span.before(now, HOUR), None, "{span:?}");
        }
    }

    #[test]
    fn days_begin_at_midnight_here() {
        // Twenty past eleven in the evening of the 23rd in London is the 24th in Berlin.
        let now = tracker::seconds_of("2026-12-23T23:20:00Z").unwrap();
        let berlin = Span::Today.reach(now, HOUR, None, None).unwrap();
        assert_eq!(berlin.path("x", Some("ranked")), "/profile/x/summary?end_date=2026-12-24T23:00:00Z&playlist=ranked&start_date=2026-12-23T23:00:00Z");
        assert_eq!(Span::Today.reach(now, 0, None, None).unwrap().path("x", None), "/profile/x/summary?end_date=2026-12-24T00:00:00Z&start_date=2026-12-23T00:00:00Z");
        assert_eq!(Span::Yesterday.reach(now, HOUR, None, None).unwrap().until, berlin.since);
        // Half an hour off the full one, as in India.
        assert!(Span::Today.reach(now, 5 * HOUR + 1800, None, None).unwrap().path("x", None).ends_with("start_date=2026-12-23T18:30:00Z"));
        // Asked once an hour at most, not every second.
        assert_eq!(Span::Days(7).reach(now, 0, None, None), Span::Days(7).reach(now + 600, 0, None, None));
        assert_ne!(Span::Days(7).reach(now, 0, None, None), Span::Days(7).reach(now + HOUR, 0, None, None));
        assert!(Span::DayBack.reach(now, 0, None, None).unwrap().holds(now - DAY));
        // Dates given the wrong way round are the same days.
        assert_eq!(Span::Dates(10, 12).reach(now, 0, None, None), Span::Dates(12, 10).reach(now, 0, None, None));
        assert_eq!((Span::Season.reach(now, 0, None, None), Span::Session.reach(now, 0, None, None)), (None, None));
    }

    #[test]
    fn a_long_break_ends_a_session() {
        // Past midnight is still the same evening; the afternoon before it is not.
        let list = [played(1, "00:10", "00:40"), played(0, "23:05", "23:35"), played(0, "22:20", "22:50"), played(0, "15:00", "15:30"), played(-1, "15:00", "15:30")];
        assert_eq!(sessions(&list), [0..3, 3..4, 4..5]);
        assert_eq!(session_began(&list), tracker::seconds_of("2026-12-23T22:20:00Z"));
        assert!(sessions(&[]).is_empty() && session_began(&[]).is_none());
        // Two hours without a match is the break.
        assert_eq!(sessions(&[played(0, "14:00", "14:30"), played(0, "11:30", "12:00")]).len(), 2);
        assert_eq!(sessions(&[played(0, "13:59", "14:30"), played(0, "11:30", "12:00")]).len(), 1);
    }

    #[test]
    fn matches_are_listed_under_the_day_they_ended_here() {
        let at = |t: &str| tracker::seconds_of(t).unwrap();
        // The first two ended either side of midnight in London, and both on the 24th in Berlin.
        let ends = [at("2026-12-24T00:20:00Z"), at("2026-12-23T23:40:00Z"), at("2026-12-23T20:00:00Z")];
        let of = |offset: i64| days(&ends, offset).into_iter().map(|(d, r)| (date_of(d), r)).collect::<Vec<_>>();
        assert_eq!(of(0), [("2026-12-24".to_string(), 0..1), ("2026-12-23".to_string(), 1..3)]);
        assert_eq!(of(HOUR), [("2026-12-24".to_string(), 0..2), ("2026-12-23".to_string(), 2..3)]);
        assert!(days(&[], 0).is_empty());
    }

    #[test]
    fn a_match_is_listed_once() {
        let list = once(vec![played(1, "10:00", "10:30"), played(0, "10:00", "10:30"), played(0, "10:00", "10:30"), json!({}), json!({})]);
        assert_eq!(list.len(), 4);
    }

    #[test]
    fn what_has_no_figure_comes_last_either_way() {
        let sorted = |up: bool| {
            let mut v = vec![Some(1.0), None, Some(3.0), Some(2.0), None];
            v.sort_by(|a, b| order(*a, *b, up));
            v
        };
        assert_eq!(sorted(false), [Some(3.0), Some(2.0), Some(1.0), None, None]);
        assert_eq!(sorted(true), [Some(1.0), Some(2.0), Some(3.0), None, None]);
        let mut s = Sorted::default();
        s.press(2);
        assert_eq!(s, Sorted { by: 2, up: false });
        s.press(2);
        assert_eq!(s, Sorted { by: 2, up: true });
        s.press(1);
        assert_eq!(s, Sorted { by: 1, up: false });
    }
}
