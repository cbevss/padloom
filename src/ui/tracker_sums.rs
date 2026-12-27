//! What a player's pages are worked out from: the matches listed so far, and how the matches of
//! a stretch of time went. The matches at hand say it when they reach back far enough; only
//! otherwise is stats.cc asked to add them up.

use super::tracker_charts::{gained, points_by_queue};
use super::tracker_filters::Filters;
use super::tracker_page::{best_queue, part_path};
use super::tracker_spans::{ended, once, session_began, Reach, Span, Went};
use crate::tracker::{self, n, Answer};
use eframe::egui;
use serde_json::Value;

/// The most matches one answer has.
const PAGE: usize = 20;

/// A player's matches, newest first, as far back as they were asked for.
pub(super) struct Listed {
    pub list: Vec<Value>,
    /// There are no older ones than these.
    pub whole: bool,
    /// The next page of them is on its way, or didn't come.
    pub asking: Option<Answer>,
}

/// Where the relay has a page of a player's matches: the latest, or those before one of them.
pub(super) fn matches_path(id: &str, filters: &Filters, before: Option<&str>) -> String {
    let asked = [("before", before), ("limit", Some("20")), ("map", filters.map.as_deref()), ("playlist", filters.playlist.as_deref()), ("season", filters.season.as_deref())];
    let asked: Vec<String> = asked.into_iter().filter_map(|(k, v)| v.filter(|v| !v.is_empty()).map(|v| format!("{k}={v}"))).collect();
    format!("/profile/{id}/matches?{}", asked.join("&"))
}

/// Where the relay has a season's rank points, match by match.
pub(super) fn sessions_path(id: &str, queue: &str) -> String {
    if queue == "ranked" { format!("/profile/{id}/sessions") } else { format!("/profile/{id}/sessions?playlist={queue}") }
}

/// The ranked queue whose points a playlist moves, if it moves any.
fn queue_of(playlist: &str) -> Option<&'static str> {
    ["ranked", "ranked-solo"].into_iter().find(|q| *q == playlist)
}



impl Listed {
    /// The latest matches, and as many pages of older ones as were asked for.
    pub fn ask(ctx: &egui::Context, id: &str, filters: &Filters, older: usize) -> Listed {
        let mut out = Listed { list: Vec::new(), whole: false, asking: None };
        for page in 0..=older {
            let before = out.list.last().and_then(|m| m["id"].as_str()).map(str::to_string);
            if page > 0 && before.is_none() {
                break;
            }
            let answer = tracker::get(ctx, &matches_path(id, filters, before.as_deref()));
            let Some(l) = answer.ready().and_then(Value::as_array) else {
                out.asking = Some(answer);
                return out;
            };
            out.whole = l.len() < PAGE;
            out.list.extend(l.iter().cloned());
            if out.whole {
                break;
            }
        }
        out.list = once(out.list);
        out
    }

    /// Whether every match of a stretch is among these.
    pub fn covers(&self, reach: &Reach) -> bool {
        self.whole || self.list.last().is_some_and(|m| ended(m) < reach.since)
    }

    pub fn within<'a>(&'a self, reach: &'a Reach) -> impl Iterator<Item = &'a Value> {
        self.list.iter().filter(|m| reach.holds(ended(m)))
    }
}

/// How a stretch went, or why that can't be told.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Told {
    Known(Went),
    Asking,
    /// stats.cc couldn't be asked.
    Problem(String),
    /// stats.cc doesn't add this up.
    Never(&'static str),
}

impl Told {
    pub fn went(&self) -> Option<&Went> {
        if let Told::Known(w) = self { Some(w) } else { None }
    }
}

/// Whose matches, and which of them.
pub(super) struct Scope<'a> {
    pub config: Option<&'a Value>,
    pub profile: &'a Value,
    pub id: &'a str,
    pub filters: &'a Filters,
    pub now: i64,
    pub offset: i64,
}

/// How a player did on one map, from the row their maps have for it.
fn on_map(row: &Value) -> Went {
    let g = |k: &str| n(&row[k]);
    Went { matches: g("matches_played"), won: g("wins"), lost: g("losses"), kills: g("kills"), deaths: g("deaths"), headshots: Some(g("headshots")), rp: None, streak: None }
}

impl Scope<'_> {
    fn played(&self) -> Vec<String> {
        tracker::seasons_of(self.config, self.profile)
    }

    /// The season these are of; none is every one together.
    pub fn season(&self) -> Option<String> {
        self.filters.season_of(self.config, &self.played())
    }

    /// Whether days can be chosen: the last so many days are all of the season being played.
    pub fn current(&self) -> bool {
        self.filters.current(self.config, &self.played())
    }

    /// The stretch that is on: the one chosen, or the page's own. Another season is always whole.
    pub fn span(&self, usual: Span) -> Span {
        if self.current() { self.filters.span.unwrap_or(usual) } else { Span::Season }
    }

    /// The ranked queue the rank points are of: the playlist's own, and with every playlist
    /// together the one they stand highest in, so that points gained and points held are of the
    /// same rank.
    pub fn queue(&self) -> Option<&'static str> {
        if let Some(playlist) = &self.filters.playlist {
            return queue_of(playlist);
        }
        let season = self.season().or_else(|| self.played().first().cloned())?;
        best_queue(self.profile, &season).and_then(|b| queue_of(b.1)).or(Some("ranked"))
    }

    fn season_began(&self, season: &str) -> Option<i64> {
        self.config.and_then(|c| c["seasons"][season]["started_at"].as_str()).and_then(tracker::seconds_of)
    }

    pub fn reach(&self, span: Span, listed: &Listed) -> Option<Reach> {
        span.reach(self.now, self.offset, self.season().and_then(|s| self.season_began(&s)), session_began(&listed.list))
    }

    /// How the matches of a stretch went.
    pub fn over(&self, ctx: &egui::Context, span: Span, listed: &Listed) -> Told {
        if span == Span::Season {
            return self.over_season(ctx);
        }
        if listed.list.is_empty() && listed.asking.is_some() {
            return Told::Asking;
        }
        // Without a match there is no session either.
        self.reach(span, listed).map_or(Told::Known(Went::default()), |reach| self.over_reach(ctx, &reach, listed))
    }

    fn over_season(&self, ctx: &egui::Context) -> Told {
        let season = self.season();
        let playlist = self.filters.playlist.as_deref();
        let mut went = match &self.filters.map {
            Some(map) => match tracker::get(ctx, &part_path(self.id, "maps", season.as_deref(), playlist, None)) {
                Answer::Loading => return Told::Asking,
                Answer::Problem(why) => return Told::Problem(why),
                Answer::Ready(list) => list.as_array().into_iter().flatten().find(|m| m["map"].as_str() == Some(map)).map(on_map).unwrap_or_default(),
            },
            None => {
                let seasons = season.map_or_else(|| self.played(), |s| vec![s]);
                let t = seasons.iter().fold(tracker::Totals::default(), |sum, s| sum.and(&tracker::totals(self.config, self.profile, s, playlist)));
                Went::season(&t)
            }
        };
        if self.current() && self.filters.map.is_none() {
            went.rp = self.points(ctx, None).ok().flatten();
        }
        Told::Known(went)
    }

    /// The rank points of the season's own list: it tells a gain from the match that placed the
    /// player and so "gave" every point they start with. None when they aren't known, and an
    /// error while they are on their way.
    fn points(&self, ctx: &egui::Context, reach: Option<&Reach>) -> Result<Option<f64>, ()> {
        let Some(queue) = self.queue() else { return Ok(None) };
        let at = |s: &Value| tracker::seconds_of(s["created_at"].as_str().unwrap_or(""));
        match tracker::get(ctx, &sessions_path(self.id, queue)) {
            Answer::Loading => Err(()),
            Answer::Problem(_) => Ok(None),
            Answer::Ready(list) => Ok(list.as_array().map(|l| l.iter().filter(|s| reach.is_none_or(|r| at(s).is_some_and(|at| r.holds(at)))).filter_map(gained).sum())),
        }
    }

    fn over_reach(&self, ctx: &egui::Context, reach: &Reach, listed: &Listed) -> Told {
        if listed.covers(reach) {
            let given = points_by_queue(&listed.within(reach).collect::<Vec<_>>());
            let rp = self.queue().map(|q| given.iter().find(|g| g.0 == q).map_or(0.0, |g| g.1));
            return Told::Known(Went { rp, ..Went::of(listed.within(reach)) });
        }
        if self.filters.map.is_some() {
            return Told::Never("stats.cc doesn't add up one map over days. Load older matches to have them counted here.");
        }
        let points = self.points(ctx, Some(reach));
        match (tracker::get(ctx, &reach.path(self.id, self.filters.playlist.as_deref())), points) {
            (Answer::Problem(why), _) => Told::Problem(why),
            (Answer::Ready(sum), Ok(points)) => Told::Known(Went::summed(&sum, points)),
            _ => Told::Asking,
        }
    }

    /// How the stretch before went, when there is one to set this against: the days before, or
    /// the season before.
    pub fn before(&self, ctx: &egui::Context, span: Span, listed: &Listed) -> Option<Went> {
        if span == Span::Season {
            if self.filters.map.is_some() {
                return None;
            }
            let played = self.played();
            let season = self.season()?;
            let last = played.get(played.iter().position(|s| *s == season)? + 1)?;
            return Some(Went::season(&tracker::totals(self.config, self.profile, last, self.filters.playlist.as_deref()))).filter(|w| w.matches > 0.0);
        }
        let reach = span.before(self.now, self.offset)?;
        // Days that reach back over the start of a season are another season's too, with another
        // set of ranks. They aren't set against this one's.
        if self.season().and_then(|s| self.season_began(&s)).is_some_and(|began| reach.since < began) {
            return None;
        }
        self.over_reach(ctx, &reach, listed).went().copied().filter(|w| w.matches > 0.0)
    }

    /// Whether counts can be set side by side too, and not only rates: a season still going on
    /// is shorter than the one before.
    pub fn as_long(&self, span: Span) -> bool {
        span != Span::Season || !self.current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(t: &str) -> i64 {
        tracker::seconds_of(t).unwrap()
    }

    fn game(id: usize, ended: &str, outcome: &str) -> Value {
        json!({ "id": format!("m{id}"), "started_at": ended, "ended_at": ended, "player_summary": { "outcome": outcome, "kills": 4, "deaths": 2, "headshots": 1 } })
    }

    fn setting() -> (Value, Value) {
        let config = json!({
            "playlists": { "ranked": { "leaderboard_season": "now" } }, "modes": { "ranked-bomb": { "playlist": "ranked" } },
            "seasons": { "now": { "started_at": "2026-12-01T00:00:00Z" }, "then": { "started_at": "2026-09-01T00:00:00Z", "ended_at": "2026-12-01T00:00:00Z" } },
        });
        let totals = |matches: u32, wins: u32| json!({ "ranked-bomb": { "matches": matches, "wins": wins, "losses": matches - wins, "kills": matches * 5, "deaths": matches * 4, "headshots": matches } });
        let profile = json!({ "id": "p", "season_mode_records": { "now": totals(20, 11), "then": totals(40, 20) } });
        (config, profile)
    }

    #[test]
    fn matches_are_asked_for_the_same_way_each_time() {
        let mut f = Filters::default();
        assert_eq!(matches_path("p", &f, None), "/profile/p/matches?limit=20");
        (f.playlist, f.map) = (Some("ranked".into()), Some("villa".into()));
        assert_eq!(matches_path("p", &f, Some("m9")), "/profile/p/matches?before=m9&limit=20&map=villa&playlist=ranked");
        // Every season together is asked for without one.
        f.season = Some(String::new());
        assert_eq!(matches_path("p", &f, None), "/profile/p/matches?limit=20&map=villa&playlist=ranked");
        assert_eq!(["ranked", "ranked-solo", "unranked"].map(queue_of), [Some("ranked"), Some("ranked-solo"), None]);
    }

    #[test]
    fn rank_points_are_of_one_queue() {
        let ctx = egui::Context::default();
        let (config, mut profile) = setting();
        profile["ranked_season_records"] = json!({ "now": { "rank": "v7-gold-v", "rank_points": 2510 } });
        profile["ranked_solo_season_records"] = json!({ "now": { "rank": "v7-gold-iv", "rank_points": 2600 } });
        let ranked = |key: &str, delta: i32| {
            let mut m = game(delta.unsigned_abs() as usize, "2026-12-24T10:00:00Z", "win");
            m[key] = json!({ "rank_points_delta": delta, "rank_points": 2550 });
            m
        };
        let listed = Listed { list: vec![ranked("ranked_session", 40), ranked("ranked_solo_session", -25), ranked("ranked_solo_session", 30)], whole: true, asking: None };
        let of = |playlist: Option<&str>| {
            let filters = Filters { playlist: playlist.map(str::to_string), ..Default::default() };
            let scope = Scope { config: Some(&config), profile: &profile, id: "p", filters: &filters, now: at("2026-12-24T12:30:00Z"), offset: 0 };
            (scope.queue(), scope.over(&ctx, Span::Days(7), &listed).went().and_then(|w| w.rp))
        };
        // With every playlist it is the queue they stand highest in, and never both added up.
        assert_eq!((of(None), of(Some("ranked"))), ((Some("ranked-solo"), Some(5.0)), (Some("ranked"), Some(40.0))));
        // A playlist without a rank has no points, which is not none gained.
        assert_eq!(of(Some("unranked")), (None, None));
    }

    #[test]
    fn older_pages_follow_one_another() {
        let ctx = egui::Context::default();
        let f = Filters::default();
        let page = |from: usize, long: usize| Value::Array((from..from + long).map(|i| game(i, "2026-12-20T10:00:00Z", "win")).collect());
        tracker::pretend("/profile/older/matches?limit=20", page(0, 20));
        // One match that came in meanwhile has pushed the last of the first page onto the second.
        tracker::pretend("/profile/older/matches?before=m19&limit=20", page(19, 8));
        let one = Listed::ask(&ctx, "older", &f, 0);
        assert_eq!((one.list.len(), one.whole), (20, false));
        let all = Listed::ask(&ctx, "older", &f, 5);
        assert_eq!((all.list.len(), all.whole, all.asking.is_none()), (27, true, true));
    }

    #[test]
    fn the_matches_at_hand_answer_when_they_reach_back_far_enough() {
        let ctx = egui::Context::default();
        let (config, profile) = setting();
        let filters = Filters::default();
        let scope = Scope { config: Some(&config), profile: &profile, id: "p", filters: &filters, now: at("2026-12-24T12:30:00Z"), offset: 0 };
        let list = vec![game(1, "2026-12-24T10:00:00Z", "win"), game(2, "2026-12-20T10:00:00Z", "loss"), game(3, "2026-12-14T10:00:00Z", "win"), game(4, "2026-12-05T10:00:00Z", "win")];
        let listed = Listed { list, whole: false, asking: None };
        let week = scope.over(&ctx, Span::Days(7), &listed);
        assert_eq!(week.went().map(|w| (w.matches, w.won, w.lost, w.kd())), Some((2.0, 1.0, 1.0, Some(2.0))));
        assert_eq!(scope.before(&ctx, Span::Days(7), &listed).map(|w| w.matches), Some(1.0));
        assert_eq!(scope.over(&ctx, Span::Today, &listed).went().map(|w| w.matches), Some(1.0));
        assert_eq!(scope.over(&ctx, Span::Yesterday, &listed).went().map(|w| (w.matches, w.kd())), Some((0.0, None)));
        // The thirty days before reach back into the season before.
        assert_eq!(scope.before(&ctx, Span::Days(30), &listed), None);
    }

    #[test]
    fn a_season_is_set_against_the_one_before_by_its_rates() {
        let ctx = egui::Context::default();
        let (config, profile) = setting();
        let of = |season: Option<&str>| Filters { season: season.map(str::to_string), playlist: Some("unranked".into()), ..Default::default() };
        let all = Filters { season: Some(String::new()), ..Default::default() };
        let listed = Listed { list: Vec::new(), whole: true, asking: None };
        let scope = |filters| Scope { config: Some(&config), profile: &profile, id: "p", filters, now: at("2026-12-24T12:30:00Z"), offset: 0 };
        // Nothing in that playlist is no matches, and nothing to compare.
        let f = of(None);
        assert_eq!(scope(&f).over(&ctx, Span::Season, &listed).went().map(|w| (w.matches, w.win_rate())), Some((0.0, None)));
        assert_eq!(scope(&f).before(&ctx, Span::Season, &listed), None);
        // Every season together is both of them, and has none before it.
        let whole = scope(&all).over(&ctx, Span::Season, &listed);
        assert_eq!((whole.went().map(|w| w.matches), scope(&all).before(&ctx, Span::Season, &listed)), (Some(60.0), None));
        assert!(scope(&all).as_long(Span::Season) && !scope(&f).as_long(Span::Season) && scope(&f).as_long(Span::Days(7)));
        // A season that is over has no days to choose from.
        let then = Filters { season: Some("then".into()), span: Some(Span::Today), ..Default::default() };
        assert_eq!((scope(&then).span(Span::Days(7)), scope(&f).span(Span::Days(7))), (Span::Season, Span::Days(7)));
        assert_eq!(scope(&then).over(&ctx, Span::Season, &listed).went().map(|w| w.matches), Some(40.0));
    }

    #[test]
    fn one_map_comes_from_the_maps() {
        let ctx = egui::Context::default();
        let (config, profile) = setting();
        tracker::pretend("/profile/mapped/maps?season=now", json!([{ "map": "villa", "matches_played": 9, "wins": 6, "losses": 3, "kills": 40, "deaths": 20, "headshots": 10 }]));
        let of = |map: &str| Filters { map: Some(map.into()), ..Default::default() };
        let listed = Listed { list: vec![game(1, "2026-12-24T10:00:00Z", "win")], whole: false, asking: None };
        let told = |f: &Filters, span| Scope { config: Some(&config), profile: &profile, id: "mapped", filters: f, now: at("2026-12-24T12:30:00Z"), offset: 0 }.over(&ctx, span, &listed);
        assert_eq!(told(&of("villa"), Span::Season).went().map(|w| (w.matches, w.kd(), w.headshot_rate())), Some((9.0, Some(2.0), Some(25.0))));
        assert_eq!(told(&of("bank"), Span::Season).went().map(|w| w.matches), Some(0.0));
        // Days on one map are only known from the matches themselves.
        assert!(matches!(told(&of("villa"), Span::Days(7)), Told::Never(_)));
    }
}
