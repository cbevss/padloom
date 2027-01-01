use super::known::{Met, career, note_match, playlist_of, squads};
use super::live::Table;
use super::*;
use crate::siege::cfg::Cfg;
use serde_json::{Value, json};

fn id(n: u64) -> String {
    format!("{n:08}-0000-4000-8000-000000000000")
}

/// A match just begun, two against two: you (1) and Birch (2), Rook1 (3) and Pawn2 (4).
fn table() -> Table {
    let mut t = Table::default();
    let role = |i: usize, team: usize| [["attacker", "defender"], ["defender", "attacker"], ["invalid"; 2]][(i / 3).min(2)][team];
    let round = |i: usize| json!({"index": i, "segmentSize": if i < 6 { 3 } else { 1 }, "team0": {"role": role(i, 0), "state": 0}, "team1": {"role": role(i, 1), "state": 0}});
    t.take("match_started", &json!({"matchId": "made-up", "gameMode": "BOMB", "gameType": {"value": "RANKED FLEX"}, "map": {"name": {"value": ""}}, "currentRoundIndex": 0, "rounds": (0..9).map(round).collect::<Vec<_>>()}));
    t.take("map_changed", &json!({"map": {"name": {"value": "CLUB HOUSE"}}}));
    for (n, name, team) in [(1, "Nordwind", 1), (2, "Birch", 1), (3, "Rook1", 0), (4, "Pawn2", 0)] {
        joins(&mut t, n, n, name, team);
    }
    t
}

fn joins(t: &mut Table, key: u64, who: u64, name: &str, team: u64) {
    t.take("player_joined", &json!({"playerId": key, "username": name, "profileId": id(who), "isLocalPlayer": who == 1, "isPrivacyUsername": who == 4, "side": if team == 0 { "attacker" } else { "defender" }, "team": team, "pingId": if team == 1 { who } else { 0 },
        "matchStats": {"kills": 0, "deaths": 0, "assists": 0, "score": 0}, "lifeState": "dead", "ping": 20 + who}));
}

fn phase(t: &mut Table, p: &str) {
    t.take("phase_changed", &json!({"phase": p}));
}

fn stats(t: &mut Table, key: u64, [score, kills, deaths, assists]: [u32; 4]) {
    t.take("player_stats_changed", &json!({"playerId": key, "matchStats": {"kills": kills, "deaths": deaths, "assists": assists, "score": score}}));
}

fn dies(t: &mut Table, of: u64, by: u64) {
    t.take("player_died", &json!({"playerId": of, "instigatorPlayerId": by}));
    t.take("player_life_state_changed", &json!({"playerId": of, "lifeState": "dead"}));
}

fn bans(t: &mut Table, team: u64, index: u32, side: &str, operator: Option<&str>) {
    t.take("operator_banned", &json!({"team": team, "index": index, "side": side, "operatorName": {"value": operator}}));
}

/// How a round went: its number, who won it and who attacked, and the damage done.
fn ends(t: &mut Table, number: u32, won: usize, attack: usize, hits: &[(u64, u64, u32)]) {
    let team = |n: usize| json!({"role": if n == attack { "attacker" } else { "defender" }, "state": if n == won { 4 } else { 2 }});
    let hits: Vec<Value> = hits.iter().map(|(by, of, lost)| json!({"instigatorPlayerId": by, "receiverPlayerId": of, "damageAmount": lost})).collect();
    let players: Vec<Value> = [(1, "ASH"), (2, "THERMITE"), (3, "SMOKE"), (4, "MUTE")].map(|(n, o)| json!({"playerId": n, "operatorName": {"value": o}, "finalLifeState": "normal"})).into();
    t.take("round_ended", &json!({"roundData": {"index": number, "team0": team(0), "team1": team(1)}, "players": players, "damageEvents": hits}));
    phase(t, "results");
}

#[test]
fn a_match_is_followed_as_it_is_played() {
    let mut t = table();
    phase(&mut t, "intro");
    t.take("operator_ban_voting_started", &json!({"team": 1, "index": 0, "side": "attacker"}));
    phase(&mut t, "planning");
    let now = t.news().unwrap();
    assert_eq!((now.map.as_str(), now.kind.as_str(), now.mode.as_str(), now.rounds, now.stage), ("Club House", "Ranked Flex", "Bomb", [6, 3], Stage::Planning));
    assert_eq!(now.bans, [Place { attacker: true, place: 0, by: Some(1), operator: None }]);
    assert!(t.news().is_none());
    bans(&mut t, 1, 0, "attacker", Some("ACE"));
    bans(&mut t, 0, 0, "defender", Some("MIRA"));
    // A vote nobody won, and one that was taken back.
    bans(&mut t, 0, 1, "defender", None);
    bans(&mut t, 0, 2, "defender", Some("DOC"));
    t.take("operator_ban_cleared", &json!({"team": 0, "index": 2}));
    // Nobody is dead before the round, whatever is left from the one before.
    assert!(t.news().unwrap().seats.iter().all(|s| !s.dead));
    for n in 1..5 {
        t.take("player_life_state_changed", &json!({"playerId": n, "lifeState": "normal"}));
    }
    phase(&mut t, "prep");
    phase(&mut t, "action");
    t.take("player_operator_changed", &json!({"playerId": 1, "operatorName": {"value": "ASH"}}));
    // Birch falls first; then you are alone against two, and win.
    dies(&mut t, 2, 3);
    stats(&mut t, 3, [100, 1, 0, 0]);
    dies(&mut t, 3, 1);
    t.take("player_kills_changed", &json!({"playerId": 1, "kills": 1}));
    let now = t.news().unwrap();
    let seat = |n: &Now, name: &str| n.seats.iter().find(|s| s.name == name).cloned().unwrap();
    assert_eq!((seat(&now, "Birch").dead, seat(&now, "Nordwind").dead, seat(&now, "Nordwind").sums, seat(&now, "Nordwind").mark), (true, false, [0, 1, 0, 0], 1));
    // Who Rook1 plays isn't known until the game shows it, and Pawn2's name isn't their own.
    assert_eq!((seat(&now, "Rook1").operator.as_str(), seat(&now, "Pawn2").hidden, seat(&now, "Rook1").hidden), ("", true, false));
    dies(&mut t, 4, 1);
    stats(&mut t, 1, [900, 2, 0, 0]);
    stats(&mut t, 2, [50, 0, 1, 0]);
    ends(&mut t, 0, 1, 0, &[(1, 3, 110), (1, 2, 30), (1, 4, 100), (3, 2, 100)]);
    let past = t.ended();
    assert_eq!((past.len(), past[0].won, past[0].attack, past[0].live), (1, Some(1), Some(0), true));
    let line = |n: usize| &past[0].lines[n];
    // Damage to a team mate doesn't count.
    assert_eq!((line(0).kills, line(0).dealt, line(0).died, line(0).opened, line(0).clutch), (2, 210, false, false, true));
    assert_eq!((line(1).died, line(1).fell, line(1).clutch, line(2).opened, line(2).operator.as_str()), (true, true, false, true, "SMOKE"));
    assert_eq!(past[0].bans, [Ban { attacker: true, operator: "ACE".into(), by: Some(1) }, Ban { attacker: false, operator: "MIRA".into(), by: Some(0) }]);
    // The next round: its number goes up once, and kills are counted from there.
    let round = |t: &mut Table| t.news().unwrap().round;
    assert_eq!(round(&mut t), 0);
    phase(&mut t, "intro");
    phase(&mut t, "planning");
    phase(&mut t, "prep");
    assert_eq!(round(&mut t), 1);
    let mut other = Table::default();
    other.take("match_started", &json!({"matchId": "b", "gameType": {"value": "RANKED SOLO/DUO"}, "rounds": []}));
    assert_eq!(other.news().unwrap().kind, "Ranked Solo/Duo");
    // Rook1 comes back under another number.
    t.take("player_left", &json!({"playerId": 3}));
    joins(&mut t, 9, 3, "Rook1", 0);
    stats(&mut t, 1, [1000, 3, 0, 0]);
    let now = t.news().unwrap();
    assert_eq!((now.seats.len(), now.seats.iter().filter(|s| s.gone).count()), (4, 0));
    ends(&mut t, 1, 0, 0, &[]);
    assert_eq!((t.ended()[0].lines[0].kills, t.news().unwrap().plan[..3].to_vec()), (1, vec![(Some(0), Some(1)), (Some(0), Some(0)), (Some(0), None)]));
}

/// Which operator somebody has, or none.
fn plays(t: &mut Table, key: u64, operator: &str) {
    t.take("player_operator_changed", &json!({"playerId": key, "operatorName": {"value": operator}}));
}

fn pings(t: &mut Table, key: u64) {
    t.take("player_ping_updated", &json!({"playerId": key, "ping": 30 + key}));
}

/// Who is gone: whether with rounds still to be played, and the round they were in.
fn gone(t: &mut Table) -> Vec<(String, bool, Option<u32>)> {
    t.news().unwrap().seats.into_iter().filter(|s| s.gone).map(|s| (s.name, s.quit, s.part)).collect()
}

#[test]
fn who_loses_their_connection_is_gone_at_once_until_they_are_back() {
    let mut t = table();
    phase(&mut t, "planning");
    [(1, "ASH"), (2, "THERMITE"), (4, "MUTE")].iter().for_each(|p| plays(&mut t, p.0, p.1));
    phase(&mut t, "action");
    // Taken back from one of them alone. Nothing is said before the next ping has come.
    plays(&mut t, 2, "");
    assert_eq!(gone(&mut t), []);
    pings(&mut t, 1);
    assert_eq!(gone(&mut t), [("Birch".to_string(), true, Some(0))]);
    // What they played stays known, and they were in this round but not in the next.
    let mut s = Store::default();
    let sheet = |s: &mut Store, t: &mut Table| {
        t.ended().into_iter().for_each(|p| assert!(s.take(p, Some(Duration::ZERO))));
        t.take("player_side_changed", &json!({"playerId": 1, "side": "defender"}));
        s.live(t.news().unwrap(), Duration::ZERO);
        s.sheet().unwrap()
    };
    let birch = |b: &Sheet| b.teams[0].rows.iter().find(|r| r.name == "Birch").map(|r| (r.gone, r.rounds, r.played.iter().map(|p| (p.operator.clone(), p.rounds, p.now)).collect::<Vec<_>>())).unwrap();
    assert_eq!(birch(&sheet(&mut s, &mut t)), (true, 0, vec![("THERMITE".into(), 1, false)]));
    ends(&mut t, 0, 1, 1, &[]);
    assert_eq!(birch(&sheet(&mut s, &mut t)), (true, 1, vec![("THERMITE".into(), 1, false)]));
    phase(&mut t, "planning");
    (1..5).for_each(|n| plays(&mut t, n, ""));
    pings(&mut t, 3);
    phase(&mut t, "action");
    ends(&mut t, 1, 1, 1, &[]);
    let b = sheet(&mut s, &mut t);
    assert_eq!((birch(&b), s.rounds[1].lines.len(), b.teams[0].rows.last().unwrap().name.as_str()), ((true, 1, vec![("THERMITE".into(), 1, false)]), 3, "Birch"));
    assert_eq!(b.teams[0].rows.iter().map(|r| r.ping).collect::<Vec<_>>(), [Some(31), None]);
    // Back again, as their ping shows.
    pings(&mut t, 2);
    assert_eq!(gone(&mut t), []);
    // Between two rounds everybody's operator is taken back, some of them after a ping.
    (1..4).for_each(|n| plays(&mut t, n, ""));
    pings(&mut t, 1);
    plays(&mut t, 4, "");
    (1..5).for_each(|n| pings(&mut t, n));
    assert_eq!(gone(&mut t), []);
}

#[test]
fn the_end_of_a_match_is_nobody_leaving_it() {
    let mut t = table();
    phase(&mut t, "planning");
    phase(&mut t, "action");
    // One goes in the middle of the last round, and one once that is over.
    t.take("player_left", &json!({"playerId": 2}));
    ends(&mut t, 0, 1, 0, &[]);
    t.take("player_left", &json!({"playerId": 4}));
    assert_eq!(gone(&mut t), [("Birch".to_string(), true, Some(0)), ("Pawn2".to_string(), false, None)]);
    phase(&mut t, "invalid");
    for n in 1..5 {
        t.take("player_left", &json!({"playerId": n}));
    }
    t.take("match_ended", &json!({}));
    let mut s = Store::default();
    t.ended().into_iter().for_each(|p| assert!(s.take(p, Some(Duration::ZERO))));
    s.live(t.news().unwrap(), Duration::ZERO);
    let b = s.sheet().unwrap();
    assert_eq!(b.teams.iter().flat_map(|t| &t.rows).filter(|r| r.gone).map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Birch"]);
    // Left in the middle of a round by yourself, the others haven't gone.
    let mut t = table();
    phase(&mut t, "action");
    phase(&mut t, "invalid");
    for n in (1..5).rev() {
        t.take("player_left", &json!({"playerId": n}));
    }
    assert!(gone(&mut t).iter().all(|g| !g.1 && g.2.is_none()));
}

#[test]
fn replays_alone_keep_who_left() {
    let without = |number: u32, who: &[u64]| {
        let mut p = past("a", number, 1, [0, number + 1]);
        p.lines.retain(|l| who.iter().all(|n| l.id != id(*n)));
        p
    };
    let of = |s: &Store| s.sheet().unwrap().teams.each_ref().map(|t| t.rows.iter().map(|r| (r.name.clone(), r.gone, r.played.len())).collect::<Vec<_>>());
    let row = |name: &str, gone: bool| (name.to_string(), gone, 1);
    let mut s = Store::default();
    s.take(without(0, &[]), Some(Duration::ZERO));
    s.take(without(1, &[2, 4]), Some(Duration::ZERO));
    // They go below the others, with what they played.
    assert_eq!(of(&s), [vec![row("P1", false), row("P2", true)], vec![row("P3", false), row("P4", true)]]);
    // One of them is back.
    s.take(without(2, &[4]), Some(Duration::ZERO));
    assert_eq!(of(&s), [vec![row("P2", false), row("P1", false)], vec![row("P3", false), row("P4", true)]]);
    // The other came back while the next one was played, too late to be in it. With nobody picked
    // yet, they are among the others by their score, with what they played before.
    let mut late = Store::default();
    late.take(without(0, &[]), Some(Duration::ZERO));
    late.take(without(1, &[2, 4]), Some(Duration::ZERO));
    late.take(Past { back: vec![id(4)], ..without(2, &[2, 4]) }, Some(Duration::ZERO));
    assert_eq!(of(&late), [vec![row("P1", false), row("P2", true)], vec![row("P4", false), row("P3", false)]]);
    let p4 = late.sheet().unwrap().teams[1].rows[0].clone();
    assert_eq!((p4.operator.as_str(), p4.rounds, p4.sums), ("", 1, late.rounds[0].lines[3].sums));
    // Gone again in the round after it.
    late.take(without(3, &[2, 4]), Some(Duration::ZERO));
    assert!(late.sheet().unwrap().teams[1].rows[1].gone);
    // With five others there somebody has taken their place.
    let mut full = without(3, &[4]);
    full.lines.extend((11..15).map(|n| Line { id: id(n), name: format!("P{n}"), team: 0, operator: "ASH".into(), ..Default::default() }));
    s.take(full, Some(Duration::ZERO));
    assert!(s.sheet().unwrap().teams[1].rows.iter().all(|r| !r.gone && r.name != "P4"));
    // The log knows who was in a round when they left; its replay leaves them out.
    let mut s = Store::default();
    s.take(without(0, &[2]), Some(Duration::ZERO));
    s.take(Past { live: true, score: None, ..without(0, &[]) }, Some(Duration::ZERO));
    assert_eq!(s.rounds[0].lines.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["P1", "P3", "P4", "P2"]);
}

#[test]
fn reverse_friendly_fire_stays_until_a_replay_says_otherwise() {
    // Who has it after a round: 1 on this PC, 3 on the other team.
    let with = |number: u32, who: &[u64]| {
        let mut p = past("a", number, 1, [0, number + 1]);
        p.lines.iter_mut().for_each(|l| l.reversed = Some([who.iter().any(|n| l.id == id(*n)); 2]));
        p
    };
    let of = |s: &Store| {
        let mut all: Vec<String> = s.sheet().unwrap().teams.iter().flat_map(|t| t.rows.iter().filter(|r| r.reversed.shows()).map(|r| r.name.clone())).collect();
        all.sort();
        all
    };
    let mut s = Store::default();
    s.take(with(0, &[]), Some(Duration::ZERO));
    assert!(of(&s).is_empty());
    s.take(with(1, &[1, 3]), Some(Duration::ZERO));
    assert_eq!(of(&s), ["P1", "P3"]);
    // The log is there first and says nothing of it, before its replay and after.
    let log = || Past { live: true, score: None, ..past("a", 2, 1, [0, 0]) };
    s.take(log(), Some(Duration::ZERO));
    assert_eq!(of(&s), ["P1", "P3"]);
    s.take(with(2, &[3]), Some(Duration::ZERO));
    assert_eq!(of(&s), ["P3"]);
    s.take(log(), Some(Duration::ZERO));
    assert_eq!(of(&s), ["P3"]);
}

#[test]
fn a_punishment_goes_on_from_one_match_to_the_next() {
    // A round by who has reverse friendly fire as it begins and as it ends.
    let round = |number: u32, who: &[(u64, [u8; 2])]| Past { number, lines: who.iter().map(|(n, [a, b])| Line { id: id(*n), reversed: Some([*a == 1, *b == 1]), ..Default::default() }).collect(), ..Default::default() };
    let names = |n: &[u64]| Some(n.iter().map(|n| id(*n)).collect::<Vec<_>>());
    // 1 came with it; 2 earned it in the first round, 3 in the second; 4 came with it and it ended.
    let first = round(0, &[(1, [1, 1]), (2, [0, 1]), (3, [0, 0]), (4, [1, 1])]);
    assert_eq!(known::punished(std::slice::from_ref(&first)), names(&[1, 4]));
    let second = round(1, &[(1, [1, 1]), (2, [1, 1]), (3, [0, 1]), (4, [1, 0])]);
    assert_eq!(known::punished(&[first.clone(), second.clone()]), names(&[1]));
    // 5 comes later, and has it too: from outside if the round before was without them.
    let third = round(2, &[(1, [1, 1]), (5, [1, 1])]);
    assert_eq!(known::punished(&[first.clone(), second, third.clone()]), names(&[1, 5]));
    assert_eq!(known::punished(&[first, third.clone()]), names(&[1, 4]));
    // How they came in is said by the first round alone, and only by its replay.
    assert_eq!(known::punished(&[third]), None);
    assert_eq!(known::punished(&[Past { lines: vec![Line { id: id(1), ..Default::default() }], ..Default::default() }]), None);

    // It is the last match of theirs that counts, of those that say anything, and not for ever.
    const DAY: u64 = 86400;
    let met = |name: &str, when: u64, who: &[u64], has: Option<&[u64]>| Met { id: name.into(), when, sides: [who.iter().map(|n| id(*n)).collect(), Vec::new()], punished: has.and_then(names), ..Default::default() };
    let now = 100 * DAY;
    let mut all = vec![met("a", now - 2 * DAY, &[1, 2], Some(&[1]))];
    let has = |all: &[Met], n: u64| known::goes_on(all, "now", &id(n), now);
    assert_eq!([1, 2, 3].map(|n| has(&all, n)), [true, false, false]);
    assert!(!known::goes_on(&all, "a", &id(1), now) && !known::goes_on(&all, "now", &id(1), now + 6 * DAY));
    // A match without them, and one that says nothing, change nothing; one without it does.
    all.push(met("b", now - DAY, &[2], Some(&[])));
    all.push(met("c", now - DAY, &[1], None));
    assert!(has(&all, 1));
    all.push(met("d", now - DAY / 2, &[1], Some(&[])));
    assert!(!has(&all, 1));
}

#[test]
fn who_is_punished_has_the_sign_from_the_moment_they_join() {
    // Of the last match, just now: 3101 came into it with reverse friendly fire, 3102 earned it.
    let line = |n: u64, r: Option<[bool; 2]>| Line { id: id(n), name: format!("P{n}"), team: (n > 3104) as usize, you: n == 3100, reversed: r, ..Default::default() };
    let last = |m: &str, r: [bool; 2]| Past { id: m.into(), lines: vec![line(3100, Some([false; 2])), line(3101, Some(r)), line(3102, Some([false, true])), line(3105, Some(r))], ..Default::default() };
    known::remember(&[last("p1", [true; 2])], Some(Duration::from_secs(60)));
    let of = |live: bool, hidden: bool, said: Reversed| {
        let row = |n: u64| Row { id: id(n), name: format!("P{n}"), you: n == 3100, hidden: hidden && n == 3105, reversed: said, ..Default::default() };
        let mut s = Sheet { id: "p2".into(), live, ..Default::default() };
        (s.teams[0].rows, s.teams[1].rows) = (vec![row(3100), row(3101), row(3102)], vec![row(3105)]);
        known::fill(&mut s, None);
        s.teams.iter().flat_map(|t| &t.rows).map(|r| r.reversed).collect::<Vec<_>>()
    };
    use Reversed::*;
    // On both teams, but not told of who hides their name.
    assert_eq!(of(true, false, Unsaid), [Unsaid, GoesOn, Unsaid, GoesOn]);
    assert_eq!(of(true, true, Unsaid), [Unsaid, GoesOn, Unsaid, Unsaid]);
    // What this match says itself goes first, and a match looked back on has only that.
    assert_eq!((of(true, false, Off), of(true, false, On), of(false, false, Unsaid)), (vec![Off; 4], vec![On; 4], vec![Unsaid; 4]));
    // Another match without it, and it is over.
    known::remember(&[last("p3", [false; 2])], Some(Duration::from_secs(30)));
    assert_eq!(of(true, false, Unsaid), [Unsaid; 4]);
}

/// Dev aid: who came into the real matches of a folder of replays punished, by PADLOOM_REPLAYS; and
/// with PADLOOM_LOGS, _MATCH and _PICTURE, a match of the log as its first round is being played.
#[test]
#[ignore = "reads real replays"]
fn who_was_punished_in_the_real_matches() {
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    let folder = std::path::PathBuf::from(of("PADLOOM_REPLAYS"));
    for (id, rounds) in crate::replay::penalties(&folder, Duration::from_secs(60 * 86400)) {
        let began = Instant::now();
        let who = known::punished(&rounds());
        println!("{} {who:?} {} ms", &id[..8], began.elapsed().as_millis());
    }
    if of("PADLOOM_MATCH").is_empty() {
        return;
    }
    // As if that match wasn't there yet.
    known::remember_all(crate::replay::line_ups(&folder).into_iter().filter(|m| !m.id.starts_with(&of("PADLOOM_MATCH"))).collect());
    known::catch_up_now(&folder);
    ON.store(true, Ordering::Relaxed);
    for (now, _) in crate::hitlog::stages(std::path::Path::new(&of("PADLOOM_LOGS")), &of("PADLOOM_MATCH"), 0, true) {
        with(|s| s.live(now, Duration::ZERO));
    }
    println!("{}", state::save("", 1080.0, std::path::Path::new(&of("PADLOOM_PICTURE"))));
}

fn ban(attacker: bool, operator: &str) -> Ban {
    Ban { attacker, operator: operator.into(), by: None }
}

/// A round read off a replay: your team, 1, attacks from the fourth on; and each half has a ban
/// more every round.
fn past(match_id: &str, number: u32, won: usize, score: [u32; 2]) -> Past {
    let line = |n: u64, team: usize| Line { id: id(n), name: format!("P{n}"), team, you: n == 1, operator: "ASH".into(), sums: [100 * n as u32, number + 1, number, 0], kills: 1, dealt: 50 * n as u32, died: n > 2, ..Default::default() };
    let half = if number < 3 { ["ACE", "BLITZ", "AMARU"] } else { ["IQ", "ZERO", "NOKK"] };
    let mut bans: Vec<Ban> = half[..(number % 3 + 1) as usize].iter().map(|o| ban(true, o)).collect();
    bans.push(ban(false, if number < 3 { "MIRA" } else { "DOC" }));
    Past { id: match_id.into(), number, map: "Villa".into(), kind: "Ranked".into(), mode: "Bomb".into(), rounds: [6, 3], score: Some(score), won: Some(won), attack: Some((number / 3) as usize % 2), lines: vec![line(1, 1), line(2, 1), line(3, 0), line(4, 0)], bans, live: false, ..Default::default() }
}

fn banned(s: &Sheet) -> [Vec<&str>; 2] {
    s.bans.as_ref().unwrap().each_ref().map(|side| {
        side.iter()
            .map(|b| match b {
                Out::Banned(o, _) => o.as_str(),
                Out::Voting => "voting",
                Out::Unknown => "?",
            })
            .collect()
    })
}

#[test]
fn a_rounds_site_comes_from_its_replay_whichever_was_there_first() {
    let site = "2F Gym, 2F Bedroom";
    let log = |n| Past { live: true, score: None, long: Some(150), ..past("a", n, 1, [0, 0]) };
    let replay = |n| Past { site: site.into(), ..past("a", n, 1, [0, n + 1]) };
    let mut s = Store::default();
    s.take(log(0), Some(Duration::ZERO));
    s.take(replay(0), Some(Duration::ZERO));
    s.take(replay(1), Some(Duration::ZERO));
    s.take(log(1), Some(Duration::ZERO));
    s.take(log(2), Some(Duration::ZERO));
    let sheet = s.sheet().unwrap();
    let said: Vec<_> = sheet.slots.iter().take(3).map(|s| (s.site.as_str(), s.long)).collect();
    assert_eq!(said, [(site, Some(150)), (site, Some(150)), ("", Some(150))]);
}

#[test]
fn replays_alone_tell_the_match_up_to_the_last_round() {
    let mut s = Store::default();
    assert!(s.sheet().is_none());
    s.take(past("a", 1, 1, [1, 1]), Some(Duration::ZERO));
    s.take(past("a", 0, 0, [1, 0]), None);
    let b = s.sheet().unwrap();
    assert_eq!((b.live, b.over, b.round, b.attack, b.half, b.regular), (false, false, 2, Some(false), 3, 6));
    // Your team first, whichever number it has, and the best of a team on top.
    assert_eq!((b.teams[0].score, b.teams[1].score, b.teams[0].rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()), (1, 1, vec!["P2", "P1"]));
    let you = &b.teams[0].rows[1];
    assert_eq!((you.you, you.rounds, you.kills, you.dealt, you.lived, you.per_round(you.dealt)), (true, 2, 2, 100, 2, Some(50.0)));
    assert_eq!(b.slots.iter().map(|s| (s.attack, s.won, s.now)).collect::<Vec<_>>()[..4], [(Some(false), Some(false), false), (Some(false), Some(true), false), (Some(false), None, true), (Some(true), None, false)]);
    // The bans so far hold, and the one of the round being played isn't known yet.
    assert_eq!(banned(&b), [vec!["ACE", "BLITZ", "?"], vec!["MIRA", "?"]]);
    // Once the sides change they are made anew.
    s.take(past("a", 2, 1, [1, 2]), Some(Duration::ZERO));
    let b = s.sheet().unwrap();
    assert_eq!((b.attack, banned(&b)), (Some(true), [vec!["?"], vec!["?"]]));
    // A match that is won is over: the last round's bans, and no round being played.
    s.take(past("a", 3, 1, [1, 3]), Some(Duration::ZERO));
    s.take(past("a", 4, 1, [1, 4]), Some(Duration::ZERO));
    let b = s.sheet().unwrap();
    assert_eq!((b.over, b.round, b.attack, banned(&b)[0].clone(), b.slots.iter().any(|s| s.now)), (true, 5, None, vec!["IQ", "ZERO"], false));
}

#[test]
fn overtime_brings_back_the_bans_of_the_half_on_the_same_side() {
    let mut s = Store::default();
    for (n, won, score) in [(0, 0, [1, 0]), (1, 1, [1, 1]), (2, 1, [1, 2]), (3, 0, [2, 2]), (4, 0, [3, 2]), (5, 1, [3, 3])] {
        s.take(past("a", n, won, score), Some(Duration::ZERO));
    }
    // Before the first of it nobody knows who attacks, but that the bans come back is said.
    let b = s.sheet().unwrap();
    assert_eq!((b.over, b.attack, b.same_side, b.slots.len()), (false, None, true, 9));
    // Then the other team attacks, as in the first half; and after that yours, as in the second.
    let extra = Past { bans: Vec::new(), attack: Some(0), live: true, ..past("a", 6, 1, [3, 4]) };
    s.take(extra, Some(Duration::ZERO));
    let b = s.sheet().unwrap();
    assert_eq!((b.attack, b.same_side, banned(&b)), (Some(true), false, [vec!["IQ", "ZERO", "NOKK"], vec!["DOC"]]));
    // Followed live, the sides are known as it begins; what is still said of the bans is old.
    let mut plan = vec![(Some(0), None); 9];
    plan[7] = (Some(0), None);
    let seats = vec![Seat { id: id(1), team: 1, you: true, ..Default::default() }];
    s.live(Now { id: "a".into(), rounds: [6, 3], plan, round: 7, stage: Stage::Planning, seats, bans: vec![Place { attacker: true, place: 0, by: None, operator: Some("IQ".into()) }], ..Default::default() }, Duration::ZERO);
    let b = s.sheet().unwrap();
    assert_eq!((b.attack, b.live, b.round, banned(&b)), (Some(false), true, 8, [vec!["ACE", "BLITZ", "AMARU"], vec!["MIRA"]]));
}

#[test]
fn the_bans_stay_when_the_match_is_over() {
    // The game takes them back at the end; followed live alone, they are those of the last round.
    let mut s = Store::default();
    for n in 0..4 {
        s.take(Past { live: true, score: None, ..past("a", n, 1, [0, 0]) }, Some(Duration::ZERO));
    }
    // Everybody has left by then, but only one of them before the last round.
    let seats = [1, 2, 9].map(|n| Seat { id: id(n), team: 1, you: n == 1, dead: true, gone: true, ..Default::default() }).into();
    s.live(Now { id: "a".into(), rounds: [6, 3], round: 3, stage: Stage::Over, seats, bans: Vec::new(), ..Default::default() }, Duration::ZERO);
    let b = s.sheet().unwrap();
    assert_eq!(b.teams[0].rows.iter().map(|r| (r.dead, r.gone)).collect::<Vec<_>>(), [(false, false), (false, false), (false, true)]);
    assert_eq!((b.over, b.teams[0].score, banned(&b)), (true, 4, [vec!["IQ"], vec!["DOC"]]));
}

#[test]
fn a_match_without_bans_has_none_to_show() {
    let mut s = Store::default();
    s.take(Past { bans: Vec::new(), kind: "Quick Match".into(), ..past("q", 0, 1, [0, 1]) }, Some(Duration::ZERO));
    assert_eq!(s.sheet().unwrap().bans, None);
}

#[test]
fn old_matches_dont_come_back() {
    let mut s = Store::default();
    let now = |id: &str, round: u32, stage| Now { id: id.into(), round, stage, seats: vec![Seat { you: true, ..Default::default() }], ..Default::default() };
    // Yesterday's match is what there is until another is heard of.
    s.take(past("old", 5, 1, [2, 4]), Some(Duration::from_secs(9000)));
    s.live(now("new", 0, Stage::Playing), Duration::ZERO);
    assert_eq!(s.id(), Some("new"));
    for n in 0..3 {
        s.take(past("old", 5, 1, [2, 4]), Some(Duration::from_secs(9000 + n)));
    }
    s.take(past("older", 0, 1, [0, 1]), Some(Duration::from_secs(90_000)));
    s.take(past("older", 0, 1, [0, 1]), None);
    assert_eq!((s.id(), s.rounds.len(), s.sheet().unwrap().live), (Some("new"), 0, true));
    // What follows the match stops while the match goes on: the replays carry on alone.
    s.heard = Instant::now().checked_sub(Duration::from_secs(300));
    s.take(past("new", 0, 1, [0, 1]), Some(Duration::ZERO));
    s.take(past("new", 1, 1, [0, 2]), Some(Duration::ZERO));
    let b = s.sheet().unwrap();
    assert_eq!((b.live, b.teams[0].score, b.round), (false, 2, 2));
    // And so does the next match.
    s.take(past("next", 0, 0, [1, 0]), Some(Duration::from_secs(10)));
    assert_eq!((s.id(), s.rounds.len()), (Some("next"), 1));
}

#[test]
fn a_match_that_was_left_makes_way_and_can_be_come_back_to() {
    let mut s = Store::default();
    s.take(past("left", 0, 1, [0, 1]), Some(Duration::from_secs(200)));
    // A round of another one begins: nothing of the one before is shown for it, though its
    // replay is still the newest there is.
    s.pass();
    s.take(past("left", 0, 1, [0, 1]), Some(Duration::from_secs(201)));
    s.take(past("left", 0, 1, [0, 1]), None);
    assert!(s.sheet().is_none());
    s.take(past("next", 0, 1, [0, 1]), Some(Duration::ZERO));
    assert_eq!(s.id(), Some("next"));
    // Or the player came back to the same match: then a round of it is over after that.
    s.pass();
    std::thread::sleep(Duration::from_millis(2));
    s.take(past("next", 1, 1, [0, 2]), Some(Duration::ZERO));
    assert_eq!((s.id(), s.rounds.len()), (Some("next"), 1));
    s.take(past("next", 0, 1, [0, 1]), None);
    assert_eq!(s.rounds.len(), 2);
}

#[test]
fn a_match_is_news_once_when_it_is_found_and_once_when_it_is_over() {
    let mut s = Store::default();
    // One that was played this morning is no news.
    s.take(past("old", 5, 1, [2, 4]), Some(Duration::from_secs(9000)));
    assert_eq!(s.news(), None);
    s.take(past("new", 0, 1, [0, 1]), Some(Duration::ZERO));
    assert_eq!(s.news(), Some((About::Found, "Padloom follows your match".into(), "Villa, Ranked".into())));
    for n in 1..4 {
        s.take(past("new", n, 1, [0, n + 1]), Some(Duration::ZERO));
        // The game tells of the same round again and again.
        s.take(past("new", n, 1, [0, n + 1]), Some(Duration::ZERO));
        assert_eq!(s.news(), (n == 3).then(|| (About::Done, "Victory, 4 to 0".into(), "Villa, Ranked".into())), "{n}");
        assert_eq!(s.news(), None);
    }
    s.take(past("next", 0, 0, [1, 0]), Some(Duration::ZERO));
    assert_eq!(s.news().map(|n| n.0), Some(About::Found));
}

#[test]
fn a_round_known_from_both_places_keeps_the_best_of_each() {
    let mut s = Store::default();
    let live = |dealt: u32| {
        let mut p = Past { live: true, score: None, ..past("a", 0, 1, [0, 1]) };
        p.lines.truncate(2);
        p.lines.iter_mut().for_each(|l| l.dealt = dealt);
        p
    };
    // Whichever comes first, the replay has everybody and the log every hit.
    for order in [[true, false], [false, true]] {
        s = Store::default();
        for first in order {
            s.take(if first { live(77) } else { past("a", 0, 1, [0, 1]) }, Some(Duration::ZERO));
        }
        let r = &s.rounds[0];
        assert_eq!((r.live, r.score, r.lines.iter().map(|l| l.dealt).collect::<Vec<_>>()), (false, Some([0, 1]), vec![77, 77, 150, 200]));
    }
    // The other team gave up: the replay was cut short, and has neither its winner nor the point.
    s.take(Past { won: None, ..past("a", 1, 1, [0, 1]) }, Some(Duration::ZERO));
    s.take(Past { live: true, score: None, ..past("a", 1, 1, [0, 2]) }, Some(Duration::ZERO));
    assert_eq!((s.rounds[1].won, s.rounds[1].score, s.sheet().unwrap().teams[0].score), (Some(1), Some([0, 2]), 2));
    let turn = s.turn;
    s.take(past("a", 0, 1, [0, 1]), Some(Duration::ZERO));
    s.take(past("", 1, 1, [0, 2]), Some(Duration::ZERO));
    assert_eq!(s.turn, turn);
}

#[test]
fn sides_follow_from_the_rounds_there_were() {
    let of = |n: u32, attack: usize| Past { attack: Some(attack), ..past("a", n, 0, [0, 0]) };
    assert_eq!((0..6).map(|n| sides(&[of(1, 1)], [6, 3], n)).collect::<Vec<_>>(), [Some(1), Some(1), Some(1), Some(0), Some(0), Some(0)]);
    assert_eq!((sides(&[of(1, 1)], [6, 3], 6), sides(&[of(1, 1), of(6, 0)], [6, 3], 7), sides(&[], [6, 3], 0)), (None, Some(1), None));
    // A custom match that changes sides every round isn't guessed at.
    assert_eq!((sides(&[of(0, 0), of(1, 1)], [6, 3], 2), sides(&[of(0, 0)], [15, 3], 1)), (None, None));
}

#[test]
fn those_who_play_together_are_told_apart_from_strangers() {
    let m = |id: &str, yours: [&str; 3], theirs: [&str; 3]| Met { id: id.into(), sides: [yours.map(String::from).into(), theirs.map(String::from).into()], ..Default::default() };
    let mut all = Vec::new();
    assert!(note_match(&mut all, m("1", ["me", "a", "x"], ["p", "q", "r"])));
    assert!(!note_match(&mut all, m("1", ["me", "a", "x"], ["p", "q", "r"])));
    assert!(note_match(&mut all, m("1", ["me", "a", "late"], ["p", "q", "r"])) && all[0].sides[0].len() == 4);
    note_match(&mut all, m("2", ["me", "a", "y"], ["p", "q", "s"]));
    note_match(&mut all, m("3", ["me", "a", "z"], ["t", "u", "v"]));
    // Three matches with a team mate count; two of the other side who came together before do.
    assert_eq!(squads(&all, "now", &["me", "x", "a", "b"], true, 0), [Some(0), None, Some(0), None]);
    assert_eq!(squads(&all, "now", &["w", "q", "t", "p"], false, 1), [None, Some(1), None, Some(1)]);
    // The match itself says nothing about who came together to it.
    assert_eq!(squads(&all, "1", &["me", "a"], true, 0), [None, None]);
}

#[test]
fn your_party_is_who_the_game_says_it_is() {
    // You have been in three matches with 912, and never saw 913 before.
    let line = |n: u64| Line { id: id(n), name: format!("P{n}"), team: 1, you: n == 911, ..Default::default() };
    for m in ["g1", "g2", "g3"] {
        known::remember(&[Past { id: m.into(), lines: vec![line(911), line(912)], ..Default::default() }], None);
    }
    let marked = |party: Option<&[u64]>| {
        let row = |n: u64| Row { id: id(n), name: format!("P{n}"), you: n == 911, party: party.map(|p| p.contains(&n)), ..Default::default() };
        let mut s = Sheet { id: "now".into(), ..Default::default() };
        s.teams[0].rows = vec![row(911), row(912), row(913)];
        known::fill(&mut s, None);
        s.teams[0].rows.iter().map(|r| r.squad.is_some()).collect::<Vec<_>>()
    };
    assert_eq!(marked(Some(&[911, 913])), [true, false, true]);
    // Alone nobody is, whoever happens to be in the team.
    assert_eq!(marked(Some(&[])), [false, false, false]);
    // By the replays alone it is told from who keeps coming along.
    assert_eq!(marked(None), [true, true, false]);
}

#[test]
fn everybody_who_came_together_is_marked_on_both_teams() {
    // By the order of the rows: who the game says is in your party, and the group each came in.
    let marked = |ours: [(Option<bool>, Option<usize>); 5], theirs: [Option<usize>; 5]| {
        let row = |n: usize, party, came| Row { id: id(940 + n as u64), name: format!("P{n}"), you: n == 0, party, came, ..Default::default() };
        let mut s = Sheet { id: "now".into(), ..Default::default() };
        s.teams[0].rows = ours.into_iter().enumerate().map(|(n, (party, came))| row(n, party, came)).collect();
        s.teams[1].rows = theirs.into_iter().enumerate().map(|(n, came)| row(n + 5, Some(false), came)).collect();
        known::fill(&mut s, None);
        s.teams.map(|t| t.rows.iter().map(|r| r.squad).collect::<Vec<_>>())
    };
    let (yes, no) = (Some(true), Some(false));
    let (a, b, c, d) = (Some(0), Some(1), Some(2), Some(3));
    // Three with you, the other two together; three of theirs, and two.
    let [ours, theirs] = marked([(yes, Some(1)), (no, Some(2)), (yes, Some(1)), (no, Some(2)), (yes, Some(1))], [Some(4), Some(3), Some(4), Some(3), Some(3)]);
    assert_eq!((ours, theirs), (vec![a, b, a, b, a], vec![d, c, d, c, c]));
    // The game knows of one more of yours, or of one fewer: they are all your party.
    let [ours, theirs] = marked([(yes, Some(1)), (yes, Some(1)), (yes, Some(0)), (no, Some(0)), (no, Some(0))], [Some(0); 5]);
    assert_eq!((ours, theirs), (vec![a, a, a, None, None], vec![None; 5]));
    let [ours, _] = marked([(no, Some(1)), (no, Some(0)), (no, Some(1)), (no, Some(2)), (no, Some(2))], [Some(0); 5]);
    assert_eq!(ours, [a, None, a, b, b]);
    // Alone, with two others who aren't; and one whose friend is gone is alone as well.
    let [ours, theirs] = marked([(no, Some(0)), (no, Some(2)), (no, Some(2)), (no, Some(0)), (no, Some(0))], [Some(1), Some(0), Some(0), Some(0), Some(0)]);
    assert_eq!((ours, theirs), (vec![None, a, a, None, None], vec![None; 5]));
    // Only the game's own word: that is about nobody but your party.
    let [ours, theirs] = marked([(yes, None), (no, None), (yes, None), (no, None), (no, None)], [None; 5]);
    assert_eq!((ours, theirs), (vec![a, None, a, None, None], vec![None; 5]));
}

#[test]
fn whom_the_list_leaves_out_is_with_those_they_keep_playing_with() {
    // Five on the other side, by their ids from `base` on, and the group the list has each in.
    let sheet = |base: u64, kind: &str, came: [usize; 5]| {
        let row = |n: usize, came| Row { id: id(base + n as u64), name: format!("P{n}"), party: Some(false), came: Some(came), ..Default::default() };
        let mut s = Sheet { id: "now".into(), kind: kind.into(), ..Default::default() };
        s.teams[0].rows = vec![Row { you: true, party: Some(false), came: Some(0), id: id(base + 90), ..Default::default() }, Row { party: Some(true), came: Some(0), id: id(base + 91), ..Default::default() }, row(92, 0)];
        s.teams[1].rows = came.into_iter().enumerate().map(|(n, c)| row(n, c)).collect();
        s
    };
    let marked = |s: &mut Sheet| {
        known::fill(s, None);
        s.teams[1].rows.iter().map(|r| r.squad).collect::<Vec<_>>()
    };
    let met = |all: &[(u64, u32)]| Value::Array(all.iter().map(|(n, count)| json!({"count": count, "profile": {"id": id(*n)}})).collect());
    let (a, b) = (Some(1), Some(2));

    // Four of them, and one the list has alone. Only that one is asked about: in your own party is
    // whoever the game says is, and beside it there is no other group to belong to.
    let mut s = sheet(2000, "Ranked", [1, 1, 0, 1, 1]);
    assert_eq!(known::left_out(&s), [id(2002)]);
    assert_eq!(marked(&mut s), [a, a, None, a, a]);
    // They keep playing with two of the four: five of them.
    known::plays_with(&id(2002), &met(&[(2000, 4), (2003, 3), (7777, 3)]));
    assert_eq!(marked(&mut s), [a; 5]);
    // Whoever hides their name is neither asked about nor told by whom they play with.
    s.teams[1].rows[2].hidden = true;
    assert!(known::left_out(&s).is_empty());
    assert_eq!(marked(&mut s), [a, a, None, a, a]);

    // Others play with people who aren't here, or too seldom, and stay alone.
    let mut s = sheet(2100, "Ranked", [3, 0, 3, 0, 0]);
    assert_eq!(known::left_out(&s), [id(2101), id(2103), id(2104)]);
    known::plays_with(&id(2101), &met(&[(7777, 50)]));
    known::plays_with(&id(2103), &met(&[(2100, 2)]));
    assert_eq!(marked(&mut s), [a, None, a, None, None]);
    // Two who only know each other are a group of their own, and one brings the other along.
    known::plays_with(&id(2104), &met(&[(2103, 9)]));
    assert_eq!(marked(&mut s), [a, None, a, b, b]);
    known::plays_with(&id(2103), &met(&[(2100, 3), (2104, 9)]));
    assert_eq!(marked(&mut s), [a, None, a, a, a]);

    // Where nobody came together nobody is asked about, nor where parties are of two at most.
    assert!(known::left_out(&sheet(2200, "Ranked", [0; 5])).is_empty());
    assert!(known::left_out(&sheet(2200, "Ranked Solo/Duo", [1, 1, 0, 0, 0])).is_empty());

    // Who meets the same few all the time has strangers in a full list: only who stands out counts.
    let full = |mate: u32| met(&(0..39).map(|n| (8000 + n, 3 + n as u32 % 4)).chain([(2300, mate)]).collect::<Vec<_>>());
    let mut s = sheet(2300, "Ranked", [1, 1, 0, 1, 1]);
    known::plays_with(&id(2302), &full(5));
    assert_eq!(marked(&mut s), [a, a, None, a, a]);
    known::plays_with(&id(2302), &full(6));
    assert_eq!(marked(&mut s), [a; 5]);
}

#[test]
fn the_log_says_who_came_together() {
    let mut t = table();
    let came = |t: &mut Table| t.news().map(|n| [1, 2, 3, 4].map(|k| n.seats.iter().find(|s| s.id == id(k)).unwrap().came));
    assert_eq!(came(&mut t), Some([None; 4]));
    let groups = vec![vec![id(3), id(4)], vec![id(1), id(77)]];
    t.groups(groups.clone());
    assert_eq!(came(&mut t), Some([Some(2), Some(0), Some(1), Some(1)]));
    // Said again it is no news. Who comes later or comes back is in their group as well.
    t.groups(groups);
    assert!(t.news().is_none());
    joins(&mut t, 9, 77, "Marlow", 1);
    assert_eq!(t.news().unwrap().seats.iter().find(|s| s.id == id(77)).unwrap().came, Some(2));
    // It is in the rounds that ended, for when the match is over, and stays with that match.
    ends(&mut t, 0, 0, 0, &[]);
    assert_eq!(t.ended()[0].lines.iter().filter(|l| l.came == Some(1)).count(), 2);
    t.take("match_started", &json!({"matchId": "another", "rounds": []}));
    joins(&mut t, 1, 3, "Rook1", 0);
    assert_eq!(t.news().unwrap().seats[0].came, None);
}

#[test]
fn the_log_says_who_is_in_the_party() {
    let mut t = table();
    let joins = |t: &mut Table, key: u64, party: bool, enemy: bool| {
        t.take("player_joined", &json!({"playerId": key, "username": format!("P{key}"), "profileId": id(key + 700), "isLocalPlayer": false, "platform": "playstation", "isSquadMember": party, "isEnemy": enemy, "team": enemy as u32, "matchStats": {}, "lifeState": "normal"}));
    };
    joins(&mut t, 21, true, false);
    joins(&mut t, 22, false, false);
    // In some modes the other side counts as a party as well: not as yours.
    joins(&mut t, 23, true, true);
    let now = t.news().unwrap();
    assert_eq!([21, 22, 23].map(|n| now.seats.iter().find(|s| s.id == id(n + 700)).unwrap().party), [Some(true), Some(false), Some(false)]);
    ends(&mut t, 0, 0, 0, &[]);
    assert_eq!(t.ended()[0].lines.iter().filter(|l| l.party == Some(true)).count(), 1);
}

#[test]
fn who_hides_their_name_stays_unknown() {
    // Three matches side by side, one of them with a hidden name by now.
    let line = |n: u64| Line { id: id(n), name: format!("P{n}"), team: 1, you: n == 901, ..Default::default() };
    for m in ["h1", "h2", "h3"] {
        known::remember(&[Past { id: m.into(), lines: vec![line(901), line(902), line(903)], ..Default::default() }], None);
    }
    known::set_note(&id(902), "P902", "  Holds   the stairs ");
    known::set_note(&id(903), "P903", "Roams");
    let row = |n: u64, hidden: bool| Row { id: id(n), name: format!("P{n}"), you: n == 901, hidden, ..Default::default() };
    let mut s = Sheet { id: "now".into(), ..Default::default() };
    s.teams[0].rows = vec![row(901, true), row(902, false), row(903, true)];
    known::fill(&mut s, None);
    let told = |r: &Row| (r.met.matches(), r.note.clone(), r.squad.is_some());
    assert_eq!(s.teams[0].rows.iter().map(told).collect::<Vec<_>>(), [(0, String::new(), true), (3, "Holds the stairs".into(), true), (0, String::new(), false)]);
    // A note emptied is gone.
    known::set_note(&id(902), "P902", " ");
    assert!(known::note(&id(902)).is_none() && known::note(&id(903)).is_some());
}

fn config() -> Value {
    json!({"playlists": {"ranked": {"leaderboard_season": "now"}}, "modes": {"r": {"playlist": "ranked"}, "s": {"playlist": "ranked-solo"}, "u": {"playlist": "unranked"}},
        "seasons": {"now": {"display": "Now", "year": 11, "season": 3}, "before": {"display": "Before", "year": 11, "season": 2}, "long-ago": {"display": "Long Ago", "year": 9, "season": 1}, "ancient": {"display": "Ancient", "year": 6, "season": 1}},
        "ranks": {"v7-gold-ii": {"display": "Gold II"}, "v7-silver-i": {"display": "Silver I"}, "emerald-v": {"display": "Emerald V"}, "champion": {"display": "Champion"}},
        "operators": {"ash": {"display": "Ash", "side": "attacker"}, "ace": {"display": "Ace", "side": "attacker"}, "iq": {"display": "IQ", "side": "attacker"}, "doc": {"display": "Doc", "side": "defender"}}})
}

#[test]
fn a_career_is_the_season_of_one_playlist_and_the_best_rank_of_each_system() {
    let config = config();
    let profile = json!({"level": 141, "ranked_season_records": {"now": {"rank": "v7-silver-i", "rank_points": 2390, "max_rank": "v7-silver-i", "max_rank_points": 2400}, "before": {"max_rank": "v7-gold-ii", "max_rank_points": 2800}, "long-ago": {"max_rank": "emerald-v", "max_rank_points": 3300}, "ancient": {"max_rank": "champion", "max_rank_points": 5000}},
        "ranked_solo_season_records": {"now": {"rank": "v7-unranked", "max_rank": "v7-unranked", "max_rank_points": 0}},
        "season_mode_records": {"now": {"r": {"matches": 10, "wins": 6, "losses": 4, "kills": 40, "deaths": 20, "headshots": 10}, "s": {"matches": 4, "wins": 1, "losses": 3, "kills": 10, "deaths": 20, "headshots": null, "hs": 40.0}, "u": {"matches": 5, "wins": 5, "kills": 5, "deaths": 10, "headshots": null, "hs": null}}}});
    let c = career(Some(&config), &profile, None, Some(0));
    assert_eq!((c.level, c.flex.slug.as_str(), c.flex.points, c.solo.there(), c.season.matches, c.season.kd(), c.season.win_rate()), (141, "v7-silver-i", 2390, false, 10.0, 2.0, 60.0));
    // The best of each way of ranking; what came before both is in neither.
    assert_eq!((c.max3.slug.as_str(), c.max2.slug.as_str()), ("v7-gold-ii", "emerald-v"));
    let row = |playlist| Row { career: Some(career(Some(&config), &profile, None, playlist)), ..Default::default() };
    // Where the headshots aren't said the share of them is; and where that isn't either, nobody knows.
    let hs = |p| columns::value(crate::siege::cfg::Col::Hs, &row(p));
    assert_eq!((hs(Some(0)), hs(Some(1)), hs(Some(3))), (Some(25.0), Some(40.0), None));
    assert_eq!((row(None).career.unwrap().season.matches, hs(None)), (19.0, Some(28.0)));
    assert_eq!(["RANKED FLEX", "Ranked Solo/Duo", "Ranked", "Unranked", "Quick Match", "Custom Game"].map(playlist_of), [Some(0), Some(1), Some(0), Some(3), Some(4), None]);
    // The operators played most come from a list of their own, each side by the rounds.
    let of = |o: &str, rounds: u32| json!({"operator": o, "rounds_played": rounds, "wins": 1, "losses": 1, "kills": 3, "deaths": 2});
    let c = career(Some(&config), &profile, Some(&json!([of("ash", 4), of("ace", 9), of("iq", 0), of("doc", 2)])), Some(0));
    assert_eq!(c.liked.map(|l| l.iter().map(|o| (o.name.clone(), o.rounds)).collect::<Vec<_>>()), [vec![("Ace".to_string(), 9), ("Ash".to_string(), 4)], vec![("Doc".to_string(), 2)]]);
}

#[test]
fn news_of_a_rank_goes_by_the_rank_and_not_by_its_points() {
    let config = config();
    let profile = |now: &str, points: u32, max: &str| json!({"ranked_season_records": {"now": {"rank": now, "rank_points": points, "max_rank": max, "max_rank_points": 2800}}, "ranked_solo_season_records": {"now": {"rank": "v7-unranked", "max_rank": "v7-unranked"}}});
    let of = |p: &Value| known::ranks(Some(&config), p);
    let (now, peak) = of(&profile("v7-silver-i", 2390, "v7-gold-ii"));
    assert_eq!((now.clone().unwrap().name, peak.clone().unwrap().name), ("Silver I".to_string(), "Gold II".to_string()));
    assert_eq!(of(&profile("v7-silver-i", 2310, "v7-gold-ii")), (now.clone(), peak.clone()));
    assert!(of(&profile("v7-gold-ii", 2720, "v7-gold-ii")).0.unwrap().high > now.unwrap().high);
    // Nobody is told of a rank whose name isn't known, and those without one have none.
    assert_eq!(known::ranks(None, &profile("v7-silver-i", 2390, "v7-gold-ii")), (None, None));
    assert_eq!(of(&json!({})), (None, None));
}

#[test]
fn ranks_stand_in_their_true_order() {
    let ladder = ["unranked", "v7-copper-v", "copper-i", "bronze-v", "silver-iv", "v7-silver-i", "gold-v", "v7-gold-ii", "platinum-iii", "emerald-v", "emerald-i", "diamond-v", "diamond-i", "champion-v", "champion-i", "legend-division"];
    let of = |slug: &str, points: u32| known::Held { slug: slug.into(), points, ..Default::default() }.order();
    assert!(ladder.windows(2).all(|w| of(w[0], 99) < of(w[1], 0)), "{:?}", ladder.map(|l| of(l, 0)));
    assert!(of("gold-ii", 2700) < of("gold-ii", 2750));
}

#[test]
fn the_highest_rank_is_of_any_ranked_and_wears_the_badge_of_its_own() {
    let mut config = config();
    config["seasons"]["old"] = json!({"display": "Old", "year": 6, "season": 4});
    for (slug, name) in [("diamond-i", "Diamond I"), ("v7-champion-v", "Champion V"), ("v7-champion-iii", "Champion III"), ("v7-gold-i", "Gold I"), ("gold-i", "Gold I")] {
        config["ranks"][slug] = json!({"display": name});
    }
    let best = |records: &[(&str, &str, u32)]| {
        let all: serde_json::Map<String, Value> = records.iter().map(|(when, rank, points)| (when.to_string(), json!({"max_rank": rank, "max_rank_points": points}))).collect();
        let c = career(Some(&config), &json!({"ranked_season_records": all}), None, Some(0));
        (c.max.name.clone(), c.max.system().unwrap_or(""), c.max.icon().unwrap_or(""))
    };
    // Higher in 2.0 than ever since, and the other way round.
    assert_eq!(best(&[("now", "v7-gold-ii", 2850), ("long-ago", "emerald-v", 3512)]), ("Emerald V".into(), "Ranked 2.0", "legacy/emerald-5"));
    assert_eq!(best(&[("before", "v7-champion-v", 4510), ("long-ago", "emerald-v", 3512)]), ("Champion V".into(), "Ranked 3.0", "ranked-3/champion-5"));
    // From the first Ranked, whose points went by another count.
    assert_eq!(best(&[("now", "v7-gold-ii", 2850), ("old", "diamond-i", 4800)]), ("Diamond I".into(), "Ranked 1.0", "legacy/diamond-1"));
    assert_eq!(best(&[("now", "v7-gold-i", 2910), ("old", "gold-i", 3100)]), ("Gold I".into(), "Ranked 3.0", "ranked-3/gold-1"));
    // The one Champion of 2.0 stands among the five of 3.0 by its points.
    assert_eq!(best(&[("now", "v7-champion-iii", 4720), ("long-ago", "champion", 4550)]).2, "ranked-3/champion-3");
    assert_eq!(best(&[("now", "v7-champion-iii", 4720), ("long-ago", "champion", 4950)]).2, "legacy/champion");
    assert_eq!(best(&[]), (String::new(), "", ""));
}

#[test]
fn the_rank_of_the_season_is_that_of_the_playlist_being_played() {
    use crate::siege::cfg::{Cfg, Col};
    use known::{Career, Held};
    let held = |slug: &str, points: u32| Held { slug: slug.into(), points, ..Default::default() };
    let of = |flex: &Held, solo: &Held, kind: &str| {
        let mut c = Career { flex: flex.clone(), solo: solo.clone(), max: held("v7-champion-v", 4500), ..Default::default() };
        c.stands(known::playlist_of(kind));
        (c.now, c.current().slug.clone())
    };
    let (gold, silver, none) = (held("v7-gold-ii", 2720), held("v7-silver-i", 2390), Held::default());
    // In a ranked match the one of its playlist, be it the lower one.
    assert_eq!(of(&gold, &silver, "RANKED SOLO/DUO"), (1, "v7-silver-i".into()));
    assert_eq!(of(&silver, &gold, "RANKED FLEX"), (0, "v7-silver-i".into()));
    // Elsewhere, or with none in it, the higher one.
    assert_eq!(of(&silver, &gold, "QUICK MATCH"), (1, "v7-gold-ii".into()));
    assert_eq!(of(&gold, &silver, ""), (0, "v7-gold-ii".into()));
    assert_eq!(of(&gold, &none, "RANKED SOLO/DUO"), (0, "v7-gold-ii".into()));
    // The highest they ever had is never taken for it.
    assert_eq!(of(&none, &none, "RANKED FLEX"), (0, String::new()));
    let row = Row { career: Some(Career { max: held("v7-champion-v", 4500), ..Default::default() }), ..Default::default() };
    let (cfg, mut hidden) = (Cfg::default(), Cfg::default());
    assert_eq!(columns::figure(&cfg, Col::Rank, &row), columns::Figure::Unranked("v7-unranked"));
    assert_eq!(columns::value(Col::Rank, &row), None);
    assert_eq!(columns::figure(&cfg, Col::Rank, &Row::default()), columns::Figure::Unknown);
    let row = Row { career: Some(Career { flex: gold.clone(), ..Default::default() }), ..Default::default() };
    assert_eq!(columns::figure(&cfg, Col::Rank, &row), columns::Figure::Rank(&gold));
    // Kept to oneself along with every other rank.
    (hidden.hide.streamer, hidden.hide.ranks) = (true, true);
    assert_eq!(columns::figure(&hidden, Col::Rank, &row), columns::Figure::Unknown);
}

#[test]
fn operators_are_counted_once_a_round_and_never_guessed() {
    let mut s = Store::default();
    let round = |n: u32, attack: usize, operator: &str| {
        let mut p = Past { attack: Some(attack), ..past("a", n, 1, [0, n + 1]) };
        p.lines[0].operator = operator.into();
        p.lines[2].operator = if n == 1 { String::new() } else { "SMOKE".into() };
        p
    };
    for (n, attack, o) in [(0, 1, "ASH"), (1, 1, "Ash"), (2, 1, "ACE"), (3, 0, "DOC")] {
        s.take(round(n, attack, o), Some(Duration::ZERO));
        // The same round heard again, from the log and the replay both, is still one round.
        s.take(round(n, attack, o), Some(Duration::ZERO));
        s.take(Past { live: true, score: None, ..round(n, attack, o) }, None);
    }
    let b = s.sheet().unwrap();
    let played = |b: &Sheet, team: usize, name: &str| b.teams[team].rows.iter().find(|r| r.name == name).unwrap().played.iter().map(|p| (p.operator.to_uppercase(), p.attack, p.rounds, p.now)).collect::<Vec<_>>();
    assert_eq!(played(&b, 0, "P1"), [("ASH".to_string(), Some(true), 2, false), ("ACE".to_string(), Some(true), 1, false), ("DOC".to_string(), Some(false), 1, false)]);
    // The round nobody saw their operator in is in no list.
    assert_eq!(played(&b, 1, "P3"), [("SMOKE".to_string(), Some(false), 2, false), ("SMOKE".to_string(), Some(true), 1, false)]);
    // Followed live: what is chosen before the round begins doesn't count, what is played does,
    // without another round to its name; and an opponent the game hasn't shown is left out.
    let now = |stage, operator: &str| Now { id: "a".into(), rounds: [6, 3], plan: vec![(Some(0), None); 9], round: 4, stage, seats: vec![Seat { id: id(1), name: "P1".into(), team: 1, you: true, operator: operator.into(), ..Default::default() }, Seat { id: id(3), name: "P3".into(), ..Default::default() }], ..Default::default() };
    s.live(now(Stage::Planning, "MUTE"), Duration::ZERO);
    assert_eq!(played(&s.sheet().unwrap(), 0, "P1").len(), 3);
    s.live(now(Stage::Playing, "MUTE"), Duration::ZERO);
    let b = s.sheet().unwrap();
    assert_eq!((played(&b, 0, "P1")[3].clone(), played(&b, 1, "P3").len()), (("MUTE".to_string(), Some(false), 0, true), 2));
    // Changed for another before the end, only the one it ended with is counted.
    s.take(round(4, 0, "DOC"), Some(Duration::ZERO));
    s.live(now(Stage::Between, "DOC"), Duration::ZERO);
    assert_eq!(played(&s.sheet().unwrap(), 0, "P1")[2..], [("DOC".to_string(), Some(false), 2, false)]);
}

#[test]
fn averages_over_rounds_are_of_those_somebody_played() {
    let mut s = Store::default();
    for n in 0..3 {
        let mut p = past("a", n, 1, [0, n + 1]);
        // P2 came for the last round only.
        if n < 2 {
            p.lines.remove(1);
        }
        s.take(p, Some(Duration::ZERO));
    }
    use crate::siege::cfg::Col;
    let b = s.sheet().unwrap();
    let row = |n: &str| b.teams[0].rows.iter().find(|r| r.name == n).unwrap();
    assert_eq!((row("P2").rounds, row("P2").per_round(row("P2").dealt), row("P1").rounds, row("P1").per_round(row("P1").dealt)), (1, Some(100.0), 3, Some(50.0)));
    // Assists as well: of the rounds that are known, not of the whole match.
    let one = Row { rounds: 2, assists: 3, sums: [0, 0, 9, 9], ..Default::default() };
    assert_eq!(columns::value(Col::Apr, &one), Some(1.5));
    // Nobody who hasn't played a round yet has anything a round.
    let none = Row::default();
    assert!([Col::Kpr, Col::Dpr, Col::Srv, Col::Entries, Col::Apr, Col::Dea, Col::Ping, Col::Kd, Col::Level].iter().all(|c| columns::value(*c, &none).is_none()));
    assert_eq!(columns::value(Col::PlayKd, &Row { sums: [0, 7, 0, 0], ..Default::default() }), Some(7.0));
}

#[test]
fn what_went_before_leaves_out_the_match_itself() {
    let m = |id: &str, with: bool, when: u64, won: Option<bool>, duel: Option<[u32; 4]>| {
        let mut sides = [vec!["me".to_string()], vec!["x".to_string()]];
        sides[!with as usize].push("a".into());
        Met { id: id.into(), sides, when, won, map: format!("Map {id}"), duels: duel.into_iter().map(|d| ("a".to_string(), d)).collect(), ..Default::default() }
    };
    let all = [m("1", true, 100, Some(true), None), m("2", false, 300, Some(false), Some([1, 2, 50, 180])), m("3", false, 200, None, Some([2, 0, 200, 10])), m("now", false, 400, Some(true), Some([9, 9, 9, 9]))];
    let b = known::before(&all, "now", "a");
    assert_eq!((b.with, b.against, b.together, b.apart, b.duel, b.matches()), (1, 2, [1, 0], [0, 1], [3, 2, 250, 190], 3));
    assert_eq!(b.last, Some((300, "Map 2".into(), false)));
    assert_eq!(known::before(&all, "now", "stranger"), known::Before::default());
    // stats.cc may know of more than this PC does.
    assert_eq!(known::Before { with: 1, all: 5, ..Default::default() }.matches(), 5);
}

#[test]
fn what_two_shared_and_what_you_dealt_is_added_up_from_matches_that_say_so() {
    let m = |id: &str, you: &str, other_with: bool, when: u64, kind: &str, rounds: u32, dealt: u32| {
        let mut sides = [vec!["me".to_string()], vec!["x".to_string()]];
        sides[!other_with as usize].push("a".into());
        Met { id: id.into(), sides, when, you: you.into(), kind: kind.into(), rounds, dealt, duels: [("a".to_string(), [1, 2, 30, 40])].into(), ..Default::default() }
    };
    let all = [m("1", "me", true, 100, "Ranked", 5, 500), m("2", "me", false, 200, "Quick Match", 3, 90), m("3", "alt", false, 300, "Ranked", 9, 9000), m("4", "me", false, 400, "Ranked", 0, 0)];
    // What went on between two is only told from where one of them is you.
    let s = known::shared_in(&all, "me", "a");
    assert_eq!((s.matches.iter().map(|(id, with)| (id.as_str(), *with)).collect::<Vec<_>>(), s.duel), (vec![("1", true), ("2", false), ("3", false), ("4", false)], Some([3, 6, 90, 120])));
    assert_eq!(known::shared_in(&all, "x", "a").duel, None);
    assert_eq!(known::shared_in(&all, "me", "stranger"), known::Shared::default());

    let of = |id: &str, since: i64, until: i64, playlist: Option<&str>| known::dealt_in(&all, id, [since, until], playlist);
    assert_eq!((of("me", 0, 1000, None), of("me", 0, 200, None), of("me", 0, 1000, Some("ranked"))), (Some([590, 8]), Some([500, 5]), Some([500, 5])));
    // A match without a round of figures says nothing, and neither does somebody else's.
    assert_eq!((of("me", 300, 1000, None), of("x", 0, 1000, None), of("me", 0, 1000, Some("unranked"))), (None, None, None));
}

#[test]
fn rows_are_put_in_order_by_what_is_known_of_them() {
    use crate::siege::cfg::Col;
    let row = |name: &str, score: u32, ping: Option<u32>, slug: &str| Row {
        name: name.into(),
        you: name == "me",
        sums: [score, score / 100, 1, 0],
        ping,
        career: Some(known::Career { max3: known::Held { slug: slug.into(), ..Default::default() }, ..Default::default() }),
        ..Default::default()
    };
    let rows = [row("Birch", 300, Some(40), "v7-gold-ii"), row("me", 100, None, ""), row("ash", 300, Some(9), "v7-champion-v"), row("Cole", 200, Some(80), "v7-gold-i")];
    let by = |what: Option<(Col, bool)>, top: bool| {
        let mut r = rows.to_vec();
        columns::sort(&mut r, what, top);
        r.iter().map(|r| r.name.clone()).collect::<Vec<_>>().join(" ")
    };
    // Level ones stay as they were, both ways.
    assert_eq!((by(Some((Col::Score, true)), false), by(Some((Col::Score, false)), false)), ("Birch ash Cole me".into(), "me Cole Birch ash".into()));
    // Who has no ping or rank is last whichever way it goes.
    assert_eq!((by(Some((Col::Ping, false)), false), by(Some((Col::Ping, true)), false)), ("ash Birch Cole me".into(), "Cole Birch ash me".into()));
    assert_eq!((by(Some((Col::Max3, true)), false), by(Some((Col::Max3, false)), false)), ("ash Cole Birch me".into(), "Birch Cole ash me".into()));
    assert_eq!((by(Some((Col::Name, false)), false), by(Some((Col::Score, true)), true), by(None, false)), ("ash Birch Cole me".into(), "me Birch ash Cole".into(), "Birch me ash Cole".into()));
    assert!(columns::falls(Col::Score) && !columns::falls(Col::Name) && !columns::falls(Col::Ping));
}

#[test]
fn columns_fill_the_board_and_never_overlap() {
    use crate::siege::cfg::{Cfg, Col};
    let mut cfg = Cfg::default();
    let fits = |cfg: &Cfg, career: bool, wide: f32| {
        let p = columns::places(cfg, career, wide, false);
        assert!(p.windows(2).all(|w| w[0].r <= w[1].l + 0.01) && p.iter().all(|c| c.l >= 0.0 && c.r <= wide + 0.01 && c.r > c.l), "{p:?}");
        p.iter().map(|c| c.what).collect::<Vec<_>>()
    };
    use Col::*;
    assert_eq!(fits(&cfg, true, 1076.0), [Name, Flex, Solo, Level, Matches, Wr, Kd, Kpm, Hs, Atk, Def, Max2, Max3]);
    assert_eq!(fits(&cfg, false, 1076.0), [Name, Score, Kda, Entries, Kpr, Dpr, Srv, Clutch, Rank, Max, Ping]);
    // Each on its own instead of three in one, and everything there is at once.
    (cfg.columns.kda_one, cfg.columns.entries_one) = (false, false);
    let apart = fits(&cfg, false, 1076.0);
    assert!([Kills, Deaths, Assists, Opened, Fell].iter().all(|c| apart.contains(c)) && !apart.contains(&Kda) && !apart.contains(&Entries), "{apart:?}");
    cfg.columns.play.iter_mut().chain(&mut cfg.columns.career).for_each(|c| c.on = true);
    fits(&cfg, false, 1076.0);
    fits(&cfg, true, 760.0);
    cfg.columns.play.iter_mut().for_each(|c| c.on = false);
    assert!(fits(&cfg, false, 1076.0).len() <= 1);
}

#[test]
fn nobody_keeps_the_operator_of_the_round_before() {
    let mut t = table();
    phase(&mut t, "prep");
    phase(&mut t, "action");
    t.take("player_operator_changed", &json!({"playerId": 1, "operatorName": {"value": "ASH"}}));
    stats(&mut t, 1, [100, 1, 0, 2]);
    ends(&mut t, 0, 1, 0, &[]);
    let operator = |t: &mut Table| t.news().unwrap().seats.iter().find(|s| s.name == "Nordwind").unwrap().operator.clone();
    // It stays through the round's end, and what they helped with was in that round.
    assert_eq!(operator(&mut t), "ASH");
    assert_eq!(t.ended()[0].lines[0].assists, 2);
    phase(&mut t, "planning");
    assert_eq!(operator(&mut t), "");
    t.take("player_operator_changed", &json!({"playerId": 1, "operatorName": {"value": "IANA"}}));
    phase(&mut t, "prep");
    assert_eq!(operator(&mut t), "IANA");
}

#[test]
fn another_match_clears_the_board_before_its_first_round_is_there() {
    let mut s = Store::default();
    s.take(past("a", 3, 1, [0, 4]), Some(Duration::ZERO));
    assert!(s.sheet().is_some());
    s.pass();
    // Its last round is still offered for some minutes.
    s.take(past("a", 3, 1, [0, 4]), Some(Duration::ZERO));
    assert!(s.sheet().is_none());
    s.take(past("b", 0, 1, [0, 1]), Some(Duration::ZERO));
    assert_eq!(s.sheet().unwrap().id, "b");
}

#[test]
fn nobody_is_crossed_out_before_the_first_round_or_into_the_next() {
    let mut t = table();
    // The game counts everybody as dead until the first round begins.
    let mut down = |kinds: &[&str]| {
        kinds.iter().for_each(|k| if *k == "dies" { dies(&mut t, 2, 3) } else { phase(&mut t, k) });
        t.take("player_ping_updated", &json!({"playerId": 1, "ping": 30}));
        t.news().unwrap().seats.iter().filter(|s| s.dead).map(|s| s.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(down(&[]).len(), 0);
    assert_eq!(down(&["intro", "planning"]).len(), 0);
    let mut u = table();
    phase(&mut u, "intro");
    (1..5).for_each(|n| { u.take("player_life_state_changed", &json!({"playerId": n, "lifeState": "normal"})); });
    phase(&mut u, "prep");
    dies(&mut u, 2, 3);
    let dead = |t: &mut Table| t.news().unwrap().seats.iter().filter(|s| s.dead).map(|s| s.name.clone()).collect::<Vec<_>>();
    assert_eq!(dead(&mut u), ["Birch"]);
    // Still so while the round's end is shown; gone as the next one is planned.
    phase(&mut u, "results");
    assert_eq!(dead(&mut u), ["Birch"]);
    phase(&mut u, "intro");
    assert!(dead(&mut u).is_empty());
}

#[test]
fn a_match_is_settled_by_the_round_that_decides_it() {
    use crate::matches::Outcome;
    let mut s = Store::default();
    for n in 0..3 {
        s.take(past("a", n, 1, [0, n + 1]), Some(Duration::ZERO));
    }
    assert_eq!(s.sheet().unwrap().result, None);
    // Heard of as it happens, the last round has no score yet: that is worked out. The match
    // itself isn't over for the game, so the scoreboard goes on.
    let seat = |n: u64, team: usize| Seat { id: id(n), name: format!("P{n}"), team, you: n == 1, ..Default::default() };
    let now = |stage: Stage| Now { id: "a".into(), rounds: [6, 3], round: 3, stage, seats: vec![seat(1, 1), seat(3, 0)], ..Default::default() };
    s.live(now(Stage::Between), Duration::ZERO);
    s.take(Past { live: true, score: None, ..past("a", 3, 1, [0, 4]) }, Some(Duration::ZERO));
    let b = s.sheet().unwrap();
    assert_eq!((b.result, b.over, b.teams[0].score, b.teams[1].score), (Some(Outcome::Win), false, 4, 0));
    // The replay says the same, in the game's own word.
    s.take(Past { end: Some(End::Won(1)), ..past("a", 3, 1, [0, 4]) }, Some(Duration::ZERO));
    let b = s.sheet().unwrap();
    assert_eq!((b.result, b.over), (Some(Outcome::Win), true));

    // The others gave up after two rounds. That is a match won, whatever the score is.
    let given_up = |end: End| of(vec![past("b", 0, 1, [0, 1]), Past { end: Some(end), ..past("b", 1, 1, [0, 2]) }]).unwrap();
    assert_eq!((given_up(End::Won(1)).result, given_up(End::Won(0)).result, given_up(End::Level).result), (Some(Outcome::Win), Some(Outcome::Loss), Some(Outcome::Over)));
    assert!(given_up(End::Level).over);
    // Left in the middle, nothing is settled.
    s.live(Now { id: "c".into(), round: 0, ..now(Stage::Over) }, Duration::ZERO);
    let b = s.sheet().unwrap();
    assert_eq!((b.id.as_str(), b.over, b.result), ("c", true, None));
}

/// When each match in this PC's own logs is settled, against when the game says that it is over,
/// and what its card has: `the_real_matches --ignored --nocapture`, with PADLOOM_LOGS the folder.
#[test]
#[ignore = "reads this PC's own matches"]
fn the_real_matches_are_settled_by_their_last_round() {
    let folder = std::env::var("PADLOOM_LOGS").unwrap();
    let mut s = Store::default();
    let (mut settled, mut last) = (String::new(), String::new());
    crate::hitlog::each(std::path::Path::new(&folder), |line, now, ended| {
        let news = now.is_some() || !ended.is_empty();
        for p in ended {
            s.take(p, Some(Duration::ZERO));
        }
        now.into_iter().for_each(|n| s.live(n, Duration::ZERO));
        let when = line.get(1..20).unwrap_or("").to_string();
        if line.contains(r#"{"type":"round_ended""#) {
            last = when.clone();
        }
        if line.contains(r#"{"type":"match_ended""#) {
            let t = s.sheet();
            println!("{when} over      {}", t.map_or(String::new(), |t| format!("{} {} {:?}", t.id.get(..8).unwrap_or(""), t.kind, t.result)));
        }
        if news && let Some(t) = s.sheet().filter(|t| t.result.is_some() && t.id != settled) {
            println!("{when} settled   {} last round {last} {:?}", t.id.get(..8).unwrap_or(""), crate::siege::after::card(&t).map(|c| c.words()));
            settled = t.id;
        }
    });
}

/// A match without rounds as the log tells of one, five down as your team and five as the other.
fn arcade(mode: &str) -> Table {
    let mut t = Table::default();
    t.take("match_started", &json!({"matchId": "no-rounds", "gameMode": mode, "gameType": {"value": "DEATHMATCH"}, "matchType": "TRAINING", "map": {"name": {"value": "CHALET"}}, "isRoundBased": false, "currentRoundIndex": 0, "rounds": []}));
    for n in 1..=10 {
        joins(&mut t, n, n, ["Nordwind", "Birch", "Rowan", "Vesper", "Talon", "Rook1", "Pawn2", "Kestrel", "Juniper", "Marlow"][n as usize - 1], (n <= 5) as u64);
        t.take("player_side_changed", &json!({"playerId": n, "side": "both"}));
    }
    phase(&mut t, "intro");
    phase(&mut t, "planning");
    t
}

fn lives(t: &mut Table, key: u64, how: &str) {
    t.take("player_life_state_changed", &json!({"playerId": key, "lifeState": how}));
}

/// The match as the board has it.
fn on_board(t: &mut Table, s: &mut Store) -> Sheet {
    if let Some(now) = t.news() {
        s.live(now, Duration::ZERO);
    }
    s.sheet().unwrap()
}

#[test]
fn a_free_for_all_is_one_list_with_the_most_kills_on_top() {
    let (mut t, mut s) = (arcade("FREE FOR ALL"), Store::default());
    let sheet = on_board(&mut t, &mut s);
    assert_eq!((sheet.game, sheet.called(), sheet.map.as_str(), sheet.slots.len(), sheet.round), (Game::Alone, "Free For All", "Chalet", 0, 0));
    // All ten are in the one list, you with them, and each has a place before anybody has a kill.
    assert!(sheet.teams[0].rows.is_empty() && sheet.attack.is_none() && sheet.bans.is_none());
    assert_eq!(sheet.teams[1].rows.iter().map(|r| r.place).collect::<Vec<_>>(), (1..=10).collect::<Vec<_>>());
    assert!(sheet.teams[1].rows.iter().any(|r| r.you) && sheet.teams[1].rows.iter().all(|r| !r.dead));
    for n in 1..=10 {
        lives(&mut t, n, "normal");
    }
    phase(&mut t, "action");
    // Kills first; with the same kills who died less, then who helped more, then the score.
    for (n, sums) in [(1, [900, 5, 6, 0]), (2, [800, 5, 4, 1]), (3, [700, 5, 4, 3]), (4, [5000, 2, 0, 9]), (5, [0; 4]), (6, [1, 9, 20, 0]), (7, [300, 1, 2, 2]), (8, [400, 1, 2, 2]), (9, [0, 0, 3, 0]), (10, [0, 0, 5, 0])] {
        stats(&mut t, n, sums);
    }
    let names = |s: &Sheet| s.teams[1].rows.iter().map(|r| format!("{} {}", r.place, r.name)).collect::<Vec<_>>();
    assert_eq!(names(&on_board(&mut t, &mut s)), ["1 Rook1", "2 Rowan", "3 Birch", "4 Nordwind", "5 Vesper", "6 Kestrel", "7 Pawn2", "8 Talon", "9 Juniper", "10 Marlow"]);
    // Who leaves goes to the end and has no place, until somebody else comes in for them.
    t.take("player_left", &json!({"playerId": 6}));
    let left = on_board(&mut t, &mut s);
    assert_eq!((names(&left)[0].as_str(), names(&left)[9].as_str(), left.teams[1].rows[9].gone), ("1 Rowan", "0 Rook1", true));
    joins(&mut t, 11, 11, "Linden", 0);
    let filled = on_board(&mut t, &mut s);
    assert!(filled.teams[1].rows.len() == 10 && filled.teams[1].rows.iter().all(|r| !r.gone && r.name != "Rook1"));
    // It is over with its results, and nobody is out of place as everybody goes.
    phase(&mut t, "results");
    let over = on_board(&mut t, &mut s);
    assert!(over.over && over.result.is_none() && !over.live);
    phase(&mut t, "invalid");
    for n in [3, 1, 2, 4, 5, 7, 8, 9, 10, 11] {
        t.take("player_left", &json!({"playerId": n}));
    }
    t.take("match_ended", &json!({}));
    assert_eq!(names(&on_board(&mut t, &mut s)), names(&over));
    assert_eq!(over.teams[1].rows[0].name, "Rowan");
}

#[test]
fn in_a_free_for_all_operators_show_when_somebody_is_there_with_them() {
    let (mut t, mut s) = (arcade("FREE FOR ALL"), Store::default());
    let has = |s: &Sheet, name: &str| s.teams[1].rows.iter().find(|r| r.name == name).map(|r| (r.operator.clone(), r.dead)).unwrap();
    // The log tells of half of them as they choose: only your own is for you to see yet.
    plays(&mut t, 1, "ELA");
    plays(&mut t, 2, "ASH");
    let now = on_board(&mut t, &mut s);
    assert_eq!((has(&now, "Nordwind").0.as_str(), has(&now, "Birch").0.as_str()), ("ELA", ""));
    (1..=10).for_each(|n| lives(&mut t, n, "low_health"));
    plays(&mut t, 7, "IQ");
    phase(&mut t, "action");
    let now = on_board(&mut t, &mut s);
    assert_eq!((has(&now, "Birch"), has(&now, "Pawn2")), (("ASH".into(), false), ("IQ".into(), false)));
    let had = |s: &Sheet, name: &str| s.teams[1].rows.iter().find(|r| r.name == name).unwrap().played.iter().map(|p| (p.operator.clone(), p.attack, p.rounds, p.now)).collect::<Vec<_>>();
    assert_eq!(had(&now, "Birch"), [("ASH".to_string(), None, 0, true)]);
    // Somebody who waits to come back is down, and another operator is theirs once they are up.
    dies(&mut t, 2, 7);
    lives(&mut t, 2, "respawning");
    plays(&mut t, 2, "SOLIS");
    assert_eq!(has(&on_board(&mut t, &mut s), "Birch"), ("ASH".into(), true));
    lives(&mut t, 2, "normal");
    let now = on_board(&mut t, &mut s);
    assert_eq!(has(&now, "Birch"), ("SOLIS".into(), false));
    assert_eq!(had(&now, "Birch"), [("ASH".to_string(), None, 0, false), ("SOLIS".to_string(), None, 0, true)]);
}

#[test]
fn a_team_deathmatch_counts_the_kills_of_each_team() {
    let (mut t, mut s) = (arcade("TEAM DEATHMATCH"), Store::default());
    phase(&mut t, "action");
    for (n, kills) in [(1, 9), (2, 4), (6, 7), (7, 3)] {
        stats(&mut t, n, [100, kills, 1, 0]);
    }
    let now = on_board(&mut t, &mut s);
    assert_eq!((now.game, now.called(), now.teams.each_ref().map(|t| (t.score, t.rows.len())), now.slots.len()), (Game::Teams, "Team Deathmatch", [(13, 5), (10, 5)], 0));
    assert!(now.teams.iter().flat_map(|t| &t.rows).all(|r| r.place == 0) && now.teams[0].rows.iter().any(|r| r.you));
    // Your own team's operators show as they are chosen, the other one's once they are up.
    for n in 1..=10 {
        lives(&mut t, n, if n % 5 == 2 { "respawning" } else { "normal" });
        plays(&mut t, n, "ASH");
    }
    let now = on_board(&mut t, &mut s);
    let blank = |side: usize| now.teams[side].rows.iter().filter(|r| r.operator.is_empty()).map(|r| r.name.as_str()).collect::<Vec<_>>();
    assert_eq!((blank(0), blank(1)), (vec![], vec!["Pawn2"]));
    // The kills of who has left still count.
    t.take("player_left", &json!({"playerId": 6}));
    joins(&mut t, 11, 11, "Linden", 0);
    assert_eq!(on_board(&mut t, &mut s).teams[1].score, 10);
    phase(&mut t, "results");
    assert!(on_board(&mut t, &mut s).over);
}

#[test]
fn a_match_is_called_what_the_game_calls_it() {
    let of = |kind: &str, mode: &str, game: Game| Sheet { kind: kind.into(), mode: mode.into(), game, ..Default::default() }.called().to_string();
    // The names of the log and those of a replay come to the same.
    for (kind, called) in [("Ranked Flex", "Ranked"), ("Ranked Solo/Duo", "Ranked"), ("Ranked", "Ranked"), ("Unranked", "Unranked"), ("Quick Match", "Quick Match"), ("Custom Game", "Custom Game"), ("Custom", "Custom Game"), ("Standard", "Standard"), ("", "")] {
        assert_eq!(of(kind, "Bomb", Game::Rounds), called);
    }
    // A free for all is called that wherever it is played.
    assert_eq!([of("Deathmatch", "", Game::Alone), of("Custom Game", "", Game::Alone), of("Deathmatch", "Team Deathmatch", Game::Teams), of("Custom Game", "Team Deathmatch", Game::Teams)], ["Free For All", "Free For All", "Team Deathmatch", "Team Deathmatch"]);
    // One the log says nothing of has rounds.
    assert_eq!(on_board(&mut table(), &mut Store::default()).game, Game::Rounds);
}

#[test]
fn a_match_without_rounds_has_no_columns_of_them() {
    use crate::siege::cfg::Col::{self, *};
    let mut cfg = Cfg::default();
    let cols = |cfg: &Cfg| super::columns::without_rounds(cfg, 1076.0);
    let what = |cfg: &Cfg| cols(cfg).iter().map(|p| p.what).collect::<Vec<Col>>();
    assert_eq!(what(&cfg), [Name, Kills, Deaths, Assists, PlayKd, Score, Rank, Max, Ping]);
    assert!(cols(&cfg).windows(2).all(|w| w[0].r <= w[1].l + 0.01) && (cols(&cfg).last().unwrap().r - 1076.0).abs() < 0.5);
    // What is turned off in the settings stays off, but for the kills: the list goes by those.
    cfg.columns.play.iter_mut().for_each(|c| c.on = false);
    assert_eq!(what(&cfg), [Name, Kills, Deaths, Assists, PlayKd]);
}
