//! Made-up rounds, to show on the settings page what a change does to a panel. Nobody in them
//! exists and nothing of them ever gets among the rounds that were played: they are only handed
//! to `preview`.

use super::body::Zone;
use crate::fights::{Did, Hit, How, Kill, Report, Someone, Why};

/// The one who is always shown as using Padloom besides you.
const WITH_PADLOOM: [usize; 2] = [0, 2];

fn players() -> Vec<Someone> {
    let one = |name: &str, operator: &str, mate: bool, left: Option<u32>, guns: &[&str]| Someone {
        id: format!("sample-{}", name.to_lowercase()),
        name: name.into(),
        operator: operator.into(),
        you: name == "Nordwind",
        mate,
        guns: guns.iter().map(|g| (g.to_string(), "Red Dot A, Flash Hider, Vertical Grip".to_string())).collect(),
        left,
    };
    vec![
        one("Nordwind", "ASH", true, None, &["R4-C", "5.7 USG"]),
        one("Birch", "THERMITE", true, None, &["556XI"]),
        one("Kestrel", "THATCHER", true, Some(110), &["AR33"]),
        one("Rowan", "TWITCH", true, Some(47), &["F2"]),
        one("Vesper", "NOMAD", true, Some(110), &["AK-74M"]),
        one("Rook1", "SMOKE", false, None, &["FMG-9"]),
        one("Pawn2", "JÄGER", false, None, &["416-C CARBINE"]),
        one("Talon", "VALKYRIE", false, None, &["MPX"]),
        one("Juniper", "MIRA", false, None, &["VECTOR .45 ACP"]),
        one("Marlow", "BANDIT", false, None, &["MP7"]),
    ]
}

/// One hit: who, whom, what it cost and left, when, where, with what, and how far away.
fn hit(by: usize, of: usize, [lost, left]: [u32; 2], when: i64, zone: Zone, with: &str, far: f32) -> Hit {
    let rooms = if when < 90_000 { ["Garage", "Workshop"] } else { ["Main Stairs", "Archive"] };
    let floors = if when < 90_000 { ["1F", "1F"] } else { ["1F", "2F"] };
    Hit {
        by: Some(by),
        of,
        lost,
        left,
        when,
        clock: Some(180_000 - when),
        zone: Some(zone),
        with: with.into(),
        how: How::Shot,
        far: Some(far),
        higher: Some(if when < 90_000 { 0.0 } else { 3.2 }),
        rooms: rooms.map(String::from),
        floors: floors.map(String::from),
        ..Default::default()
    }
}

fn kill(by: usize, of: usize, when: i64, headshot: bool, assists: &[usize]) -> Kill {
    Kill { by: Some(by), of, headshot, when, clock: Some(180_000 - when), assists: assists.to_vec() }
}

/// A round with something of everything in it: fights won and lost, one paid back, a grenade,
/// and one who got away with little left.
fn round(number: u32) -> Report {
    let blast = Hit { zone: None, how: How::Blast, with: "Frag Grenade".into(), ..hit(0, 8, [48, 77], 131_900, Zone::Chest, "", 6.5) };
    Report {
        id: "sample".into(),
        number,
        players: players(),
        hits: vec![
            hit(6, 0, [34, 66], 38_200, Zone::LeftUpperArm, "416-C CARBINE", 14.2),
            hit(0, 6, [41, 69], 38_900, Zone::Chest, "R4-C", 14.0),
            hit(0, 6, [38, 31], 39_100, Zone::Belly, "R4-C", 13.9),
            hit(0, 6, [31, 0], 39_300, Zone::Head, "R4-C", 13.9),
            hit(7, 1, [46, 64], 61_000, Zone::Chest, "MPX", 8.1),
            hit(7, 1, [64, 0], 61_300, Zone::Neck, "MPX", 8.0),
            hit(2, 7, [52, 58], 66_400, Zone::Chest, "AR33", 11.6),
            hit(2, 7, [58, 0], 66_700, Zone::Head, "AR33", 11.5),
            hit(0, 5, [29, 81], 84_000, Zone::RightThigh, "R4-C", 21.3),
            hit(5, 0, [27, 39], 84_600, Zone::Chest, "FMG-9", 21.0),
            hit(4, 5, [81, 0], 96_500, Zone::Chest, "AK-74M", 9.4),
            hit(9, 0, [22, 17], 118_000, Zone::LeftForearm, "MP7", 7.2),
            hit(0, 9, [44, 56], 118_400, Zone::Chest, "R4-C", 7.0),
            hit(0, 9, [56, 0], 118_500, Zone::Head, "R4-C", 7.0),
            hit(8, 3, [63, 47], 131_000, Zone::Belly, "VECTOR .45 ACP", 12.8),
            blast,
            hit(8, 0, [17, 0], 140_200, Zone::Chest, "VECTOR .45 ACP", 10.3),
            hit(4, 8, [77, 0], 146_000, Zone::Head, "AK-74M", 15.7),
        ],
        kills: vec![
            kill(0, 6, 39_300, true, &[]),
            kill(7, 1, 61_300, false, &[]),
            kill(2, 7, 66_700, true, &[]),
            kill(4, 5, 96_500, false, &[0]),
            kill(0, 9, 118_500, true, &[]),
            kill(8, 0, 140_200, false, &[]),
            kill(4, 8, 146_000, true, &[0]),
        ],
        exact: true,
        map: "Clubhouse".into(),
        long: Some(146_000),
        attack: Some(true),
        won: Some(true),
        why: Some(Why::Kills),
        planted: Some(Did { by: Some(2), of: None, when: 125_000, clock: Some(55_000) }),
        ..Default::default()
    }
}

/// Three rounds of one match, the last of them the one to show.
pub fn rounds() -> Vec<Report> {
    (0..3).map(round).collect()
}

/// The profiles of those who are using Padloom in the samples.
pub fn here(r: &Report) -> Vec<String> {
    WITH_PADLOOM.iter().filter_map(|&n| r.players.get(n)).map(|p| p.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the settings are tried out on has to be a round that could have been.
    #[test]
    fn the_sample_adds_up() {
        for r in rounds() {
            let mut health: Vec<Option<u32>> = vec![None; r.players.len()];
            for h in &r.hits {
                assert!(h.by.is_none_or(|b| b < r.players.len()) && h.of < r.players.len());
                // Everybody has as much before a hit as the last one left them.
                assert!(health[h.of].is_none_or(|v| v == h.before()), "{} at {}", r.players[h.of].name, h.when);
                assert!((100..=125).contains(&h.before()) || health[h.of].is_some());
                health[h.of] = Some(h.left);
            }
            for (n, p) in r.players.iter().enumerate() {
                let dead = r.kills.iter().any(|k| k.of == n);
                assert_eq!(dead, p.left.is_none(), "{}", p.name);
                assert_eq!(dead, health[n] == Some(0), "{}", p.name);
            }
            assert!(r.hits.windows(2).all(|w| w[0].when <= w[1].when));
            assert_eq!((r.me(), r.fights().len()), (Some(0), 4));
        }
    }
}
