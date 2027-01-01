//! A made-up match, for the previews of the scoreboard and for arranging it on screen. Nobody in
//! it exists, and nothing of it ever gets among the matches that were played.

use super::known::{Before, Career, Held, Liked};
use super::{Each, Game, Out, Played, Row, Sheet, Slot, Stage, Team};
use crate::fights::Why;
use crate::tracker::Totals;

/// How far the match is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Stand {
    #[default]
    Regular,
    Point,
    Overtime,
    Final,
    /// Another kind of match: a free for all.
    Alone,
}

/// Who, whom they play, their score line, and what they are like: rank, level, matches, wins,
/// kills and deaths of a season.
type Who = (&'static str, &'static str, [u32; 4], (&'static str, u32), u32, [f64; 4]);

const MATES: [Who; 5] = [
    ("Nordwind", "ASH", [2485, 7, 2, 1], ("v7-diamond-iii", 4218), 214, [188.0, 109.0, 812.0, 640.0]),
    ("Birch", "THERMITE", [1890, 4, 3, 2], ("v7-emerald-i", 3987), 167, [142.0, 76.0, 520.0, 498.0]),
    ("Kestrel", "THATCHER", [1610, 3, 3, 3], ("v7-emerald-iii", 3730), 121, [96.0, 49.0, 341.0, 352.0]),
    ("Rowan", "TWITCH", [1475, 3, 4, 1], ("v7-platinum-i", 3480), 98, [120.0, 58.0, 401.0, 437.0]),
    ("Vesper", "NOMAD", [1130, 2, 4, 2], ("v7-platinum-ii", 3360), 143, [77.0, 40.0, 236.0, 251.0]),
];
const FOES: [Who; 5] = [
    ("Rook1", "SMOKE", [2010, 5, 3, 1], ("v7-diamond-v", 4030), 188, [203.0, 104.0, 795.0, 701.0]),
    ("Pawn2", "JÄGER", [1765, 4, 4, 0], ("v7-emerald-ii", 3840), 156, [131.0, 66.0, 470.0, 455.0]),
    ("Talon", "VALKYRIE", [1420, 3, 4, 2], ("v7-emerald-iv", 3640), 109, [88.0, 41.0, 290.0, 322.0]),
    ("Juniper", "MIRA", [1205, 2, 3, 3], ("v7-platinum-i", 3455), 201, [165.0, 80.0, 498.0, 540.0]),
    ("Marlow", "BANDIT", [980, 2, 5, 1], ("v7-platinum-iii", 3240), 87, [64.0, 29.0, 183.0, 220.0]),
];

fn held(slug: &str, points: u32, season: &str, when: (u8, u8)) -> Held {
    let name = crate::tracker::name(None, "ranks", slug.trim_start_matches("v7-"));
    Held { slug: slug.into(), name, points, season: season.into(), when }
}

fn liked(name: &str, rounds: u32, share: f32) -> Liked {
    Liked { slug: crate::siege::kit::slug(name), name: crate::siege::kit::calm(name), rounds, share, wins: rounds * 11 / 20, losses: rounds - rounds * 11 / 20, kills: rounds * 9 / 10, deaths: rounds * 7 / 10 }
}

fn career(n: usize, who: &Who) -> Career {
    let (slug, points) = who.3;
    let [matches, wins, kills, deaths] = who.5;
    let now = held(slug, points, "Twin Shells", (11, 4));
    let old = held(["champion", "diamond-i", "diamond-iv", "emerald-ii", "platinum-i"][n % 5], [4740, 4460, 4110, 3870, 3420][n % 5], "Deep Freeze", (8, 4));
    let was = held(slug, points + 60, "Collision Point", (11, 3));
    let max = if old.order() > was.order() { old.clone() } else { was.clone() };
    let favourites = [["ASH", "THERMITE"], ["THATCHER", "ACE"], ["TWITCH", "IANA"], ["NOMAD", "BUCK"], ["SLEDGE", "HIBANA"]][n % 5];
    let holds = [["JÄGER", "MUTE"], ["MIRA", "SMOKE"], ["VALKYRIE", "LESION"], ["BANDIT", "KAPKAN"], ["AZAMI", "ROOK"]][n % 5];
    Career {
        platform: "pc".into(),
        level: who.4,
        flex: now.clone(),
        solo: held(["v7-emerald-ii", "v7-platinum-i", "v7-gold-i", "v7-platinum-iii", "v7-gold-ii"][n % 5], 3300 + 40 * n as u32, "Twin Shells", (11, 4)),
        max2: old.clone(),
        max3: was.clone(),
        max,
        seasons: vec![now, was, old],
        liked: [favourites, holds].map(|two| vec![liked(two[0], 96, 0.31), liked(two[1], 61, 0.2)]),
        season: Totals { matches, wins, losses: matches - wins, kills, deaths, assists: kills * 0.3, headshots: kills * 0.47, aimed: kills, ..Default::default() },
        ..Default::default()
    }
}

fn row(n: usize, team: usize, who: &Who, rounds: u32) -> Row {
    let (name, operator, sums, ..) = *who;
    let [_, kills, deaths, _] = sums;
    let each: Vec<Each> = (0..rounds).map(|r| Each { number: r, kills: (kills + rounds - 1 - (r + n as u32) % rounds) / rounds, dealt: 60 + (n as u32 * 37 + r * 53) % 130, died: (r + n as u32) % rounds < deaths, duel: [0; 4] }).collect();
    let earlier = [["HIBANA", "MUTE"], ["ACE", "SMOKE"], ["SLEDGE", "LESION"], ["IANA", "BANDIT"], ["BUCK", "ROOK"]][n];
    let (now, past) = (Played { operator: operator.into(), attack: Some(team == 0), rounds: 1, now: true }, |o: &str, attack: bool, rounds: u32| Played { operator: o.into(), attack: Some(attack), rounds, now: false });
    Row {
        id: format!("sample-{}", name.to_lowercase()),
        name: name.into(),
        you: team == 0 && n == 0,
        operator: operator.into(),
        mark: if team == 0 { n as u32 + 1 } else { 0 },
        ping: Some([22, 31, 18, 47, 26, 35, 88, 29, 41, 24][n + 5 * team]),
        sums,
        rounds,
        kills,
        dealt: each.iter().map(|e| e.dealt).sum(),
        hits: 20,
        heads: 7,
        headshots: kills / 2,
        lived: rounds.saturating_sub(deaths),
        opened: [2, 1, 0, 0, 0][n],
        fell: [0, 1, 0, 1, 0][n],
        clutches: (n == 1) as u32,
        squad: if team == 0 && n < 3 { Some(0) } else if team == 1 && n < 2 { Some(1) } else { None },
        played: vec![past(earlier[0], team == 0, 2), past(earlier[1], team == 1, rounds.saturating_sub(3).max(1)), now],
        each,
        met: match (team, n) {
            (0, 1) => Before { with: 14, together: [9, 5], ..Default::default() },
            (0, 2) => Before { with: 3, against: 1, together: [2, 1], apart: [1, 0], ..Default::default() },
            (1, 0) => Before { against: 2, apart: [1, 1], duel: [3, 2, 410, 365], ..Default::default() },
            _ => Before::default(),
        },
        career: Some(career(n, who)),
        ..Default::default()
    }
}

/// Score, kills, deaths and assists in a free for all, of your team above and then of the others.
const ALONE: [[u32; 4]; 10] = [
    [2640, 17, 12, 3],
    [1985, 13, 14, 2],
    [2975, 21, 11, 4],
    [1180, 8, 16, 1],
    [1720, 11, 13, 5],
    [3390, 24, 9, 2],
    [2480, 16, 15, 1],
    [1690, 11, 14, 2],
    [890, 6, 17, 0],
    [1435, 9, 15, 3],
];

/// A free for all of the same ten.
fn alone() -> Sheet {
    let all = MATES.iter().chain(&FOES).enumerate().zip(ALONE);
    let mut rows: Vec<Row> = all
        .map(|((n, w), sums)| {
            let r = row(n % 5, n / 5, w, 1);
            let played = vec![Played { operator: r.operator.clone(), attack: None, rounds: 0, now: true }];
            Row { sums, mark: 0, squad: r.squad.filter(|s| *s == 0), rounds: 0, each: Vec::new(), played, ..r }
        })
        .collect();
    rows.sort_by_key(super::standing);
    rows.iter_mut().zip(1..).for_each(|(r, n)| r.place = n);
    rows[7].dead = true;
    Sheet {
        id: "00000000-7c2e-4b9a-8d14-0123456789ab".into(),
        map: "Chalet".into(),
        kind: "Deathmatch".into(),
        mode: "Free For All".into(),
        game: Game::Alone,
        teams: [Team::default(), Team { rows, ..Default::default() }],
        live: true,
        stage: Some(Stage::Playing),
        ..Default::default()
    }
}

/// The match, as the scoreboard has it.
pub fn sheet(stand: Stand) -> Sheet {
    if stand == Stand::Alone {
        return alone();
    }
    // Won by you or not, and how.
    use Why::{Goal, Kills, Time};
    let all = [(true, Kills), (false, Goal), (true, Time), (true, Kills), (false, Kills), (false, Time), (true, Goal)];
    let played = match stand {
        Stand::Regular => 3,
        Stand::Point => 5,
        Stand::Overtime => 7,
        Stand::Final => 6,
        Stand::Alone => 0,
    };
    let mut done = all[..played].to_vec();
    if stand == Stand::Final {
        done[5] = (true, Goal);
    }
    let attack = |n: usize| if n < 6 { n >= 3 } else { n % 2 == 0 };
    let sites = ["2F Gym, 2F Bedroom", "B Church, B Arsenal Room", "2F CCTV Room, 2F Cash Room", "1F Bar, 1F Stock Room"];
    let slots = (0..9)
        .map(|n| Slot { attack: (n < 6 || n <= played).then(|| attack(n)), won: done.get(n).map(|d| d.0), why: done.get(n).map(|d| d.1), long: done.get(n).map(|_| 118_000 + 9_000 * n as i64), site: done.get(n).map(|_| sites[n % 4].to_string()).unwrap_or_default(), now: n == played && stand != Stand::Final })
        .collect();
    let won = done.iter().filter(|d| d.0).count() as u32;
    let score = [won, played as u32 - won];
    let team = |t: usize, all: &[Who; 5]| {
        let rows: Vec<Row> = all.iter().enumerate().map(|(n, w)| row(n, t, w, played as u32)).collect();
        let mean = |f: &dyn Fn(&Totals) -> f64| rows.iter().filter_map(|r| r.career.as_ref()).map(|c| f(&c.season)).sum::<f64>() / 5.0;
        Team { score: score[t], average: Some([mean(&|s| s.matches), mean(&Totals::kd), mean(&|s| s.kills / s.matches), mean(&Totals::win_rate)]), counted: 5, rows }
    };
    let mut teams = [team(0, &MATES), team(1, &FOES)];
    if stand != Stand::Final {
        teams[1].rows[1].dead = true;
        teams[0].rows[3].dead = true;
    }
    let out = |names: [&str; 3]| names.map(|n| Out::Banned(n.into(), None)).to_vec();
    Sheet {
        id: "00000000-5a3b-4c1d-9e2f-0123456789ab".into(),
        map: "Clubhouse".into(),
        kind: "Ranked".into(),
        mode: "Bomb".into(),
        teams,
        slots,
        regular: 6,
        half: 3,
        rounds: [6, 3],
        attack: (stand != Stand::Final).then(|| attack(played)),
        bans: Some([out(["MONTAGNE", "BLACKBEARD", "DOKKAEBI"]), out(["FENRIR", "CLASH", "TUBARÃO"])]),
        live: stand != Stand::Final,
        over: stand == Stand::Final,
        result: (stand == Stand::Final).then_some(crate::matches::Outcome::Win),
        stage: Some(if stand == Stand::Final { Stage::Over } else { Stage::Playing }),
        round: played as u32 + (stand != Stand::Final) as u32,
        ..Default::default()
    }
}

/// Those of it who are shown as using Padloom.
pub fn here() -> Vec<String> {
    vec!["sample-nordwind".into(), "sample-kestrel".into()]
}

#[cfg(test)]
mod tests {
    use super::super::rules::{Standing, way};
    use super::*;

    #[test]
    fn the_made_up_match_could_have_been() {
        for (stand, standing) in [(Stand::Regular, Standing::Regular), (Stand::Point, Standing::Point), (Stand::Overtime, Standing::Point), (Stand::Final, Standing::Won)] {
            let s = sheet(stand);
            let won = s.slots.iter().filter(|s| s.won == Some(true)).count() as u32;
            let played = s.slots.iter().filter(|s| s.won.is_some()).count() as u32;
            assert_eq!((s.teams[0].score, s.teams[1].score), (won, played - won));
            assert_eq!(way([won, played - won], s.rounds).standing, standing, "{stand:?}");
            assert!(s.slots.iter().filter(|s| s.now).count() == (stand != Stand::Final) as usize);
            for t in &s.teams {
                assert!(t.rows.len() == 5 && t.rows.iter().all(|r| r.rounds == played && r.career.is_some() && r.id.starts_with("sample-")));
                // Every name of an operator is one there is a picture of.
                for o in t.rows.iter().flat_map(|r| r.played.iter().map(|p| &p.operator)) {
                    assert!(crate::siege::kit::icon(o, 32.0).is_some(), "{o}");
                }
                for l in t.rows.iter().filter_map(|r| r.career.as_ref()).flat_map(|c| c.liked.iter().flatten()) {
                    assert!(crate::siege::kit::icon(&l.slug, 32.0).is_some(), "{}", l.slug);
                }
                for c in t.rows.iter().filter_map(|r| r.career.as_ref()) {
                    assert!([&c.flex, &c.solo, &c.max, &c.max2, &c.max3].iter().all(|h| h.icon().is_some()), "{c:?}");
                }
            }
            for b in s.bans.iter().flatten().flatten() {
                assert!(matches!(b, Out::Banned(o, _) if crate::siege::kit::icon(o, 32.0).is_some()), "{b:?}");
            }
        }
    }
}
