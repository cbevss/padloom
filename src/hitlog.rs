//! Every hit of a Siege round, for the damage report (see `fights`): who, on whom, where on the
//! body, with what and for how much. The overlay of the stats.cc app writes the round's hits to a
//! log on this PC the moment the round ends, and where that log is, Padloom reads it. It is
//! looked for quietly and nothing depends on it: without it the report is worked out from the
//! replay Siege saves (see `damage`), which doesn't say where a hit landed.
//!
//! The log is only read, never changed, and nothing from it leaves the PC. Of what it says while
//! a round is still being played, only what the report needs once it is over is kept.

use crate::fights::{Hit, Kill, Limb, Report, Someone, calm};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the log is, from the folder programs keep their things in. A file a day.
const FOLDER: &str = r"overlayed\apps\01JZE3KDF3S2F7WHZY787PDX8Z\logs";
/// A day's file is a few megabytes. Of one that is larger, the end is read.
const MOST: u64 = 48 << 20;
/// What comes before each thing it tells of.
const SIGN: &str = "[SetupPipeServer] {\"type\":\"";
/// The things listened for.
const KINDS: [&str; 7] = ["match_started", "player_joined", "player_died", "defuser_planted", "round_ended", "phase_changed", "match_ended"];
/// The longest a report stays when nothing says that the next round is on.
const STAYS: Duration = Duration::from_secs(150);
/// A report from before Padloom looked still comes up if the round ended this short a while ago.
const FRESH: Duration = Duration::from_secs(40);

/// The guns, by the number the game has for each. Learnt from who carried what in the rounds
/// looked at, and most of the numbers follow the alphabet; one not listed goes without its name.
const GUNS: &[(u64, &str)] = &[
    (238373619809, "CSRX 300"),
    (238373619812, "416-C CARBINE"),
    (238373619813, "417"),
    (238373619814, "5.7 USG"),
    (238373619815, "552 COMMANDO"),
    (238373619816, "556XI"),
    (238373619817, "6P41"),
    (238373619818, "9mm C1"),
    (238373619819, "9x19VSN"),
    (238373619820, "ACS12"),
    (238373619821, "AK-12"),
    (238373619822, "AK-74M"),
    (238373619823, "ALDA 5.56"),
    (238373619824, "AR-15.50"),
    (238373619825, "AR33"),
    (238373619826, "ARX200"),
    (238373619827, "AUG A2"),
    (238373619828, "AUG A3"),
    (238373619830, "BEARING 9"),
    (238373619831, "BOSG.12.2"),
    (238373619834, "Bailiff 410"),
    (238373619836, "C7E"),
    (238373619837, "C8-SFW"),
    (238373619838, "CAMRS"),
    (238373619840, "COMMANDO 9"),
    (238373619841, "D-50"),
    (238373619842, "F2"),
    (238373619843, "F90"),
    (238373619844, "FMG-9"),
    (238373619846, "G36C"),
    (238373619848, "G8A1"),
    (238373619851, "ITA12L"),
    (238373619852, "ITA12S"),
    (238373619853, "K1A"),
    (238373619856, "L85A2"),
    (238373619858, "LMG-E"),
    (238373619861, "M1014"),
    (238373619862, "M12"),
    (238373619864, "M249"),
    (238373619865, "M4"),
    (238373619866, "M45 MEUSOC"),
    (238373619867, "M590A1"),
    (238373619868, "M762"),
    (238373619870, "MK1 9mm"),
    (238373619871, "MK17 CQB"),
    (238373619872, "MP5"),
    (238373619873, "MP5K"),
    (238373619874, "MP5SD"),
    (238373619875, "MP7"),
    (238373619876, "MPX"),
    (238373619877, "Mk 14 EBR"),
    (238373619878, "Mx4 Storm"),
    (238373619879, "OTs-03"),
    (238373619881, "P10 RONI"),
    (238373619882, "P12"),
    (238373619884, "P229"),
    (238373619885, "P9"),
    (238373619886, "P90"),
    (238373619888, "PARA-308"),
    (238373619889, "PDW9"),
    (238373619891, "PMM"),
    (238373619892, "PRB92"),
    (238373619894, "R4-C"),
    (238373619895, "RG15"),
    (238373619896, "SASG-12"),
    (238373619897, "SCORPION EVO 3 A1"),
    (238373619900, "SIX12 SD"),
    (238373619903, "SMG-11"),
    (238373619904, "SMG-12"),
    (238373619906, "SPAS-15"),
    (238373619907, "SPEAR .308"),
    (238373619908, "SPSMG9"),
    (238373619911, "SUPER 90"),
    (238373619912, "SUPER SHORTY"),
    (238373619913, "SUPERNOVA"),
    (238373619914, "T-5 SMG"),
    (238373619915, "T-95 LSW"),
    (238373619917, "TCSG12"),
    (238373619918, "TYPE-89"),
    (238373619919, "UMP45"),
    (238373619921, "V308"),
    (238373619922, "VECTOR .45 ACP"),
    (261359123032, "DP27"),
    (276763168651, "SC3000K"),
    (360069644053, "UZK50GI"),
    (402828637299, ".44 Vendetta"),
    (410390222819, "PCX-33"),
    (417867534839, "Reaper MK2"),
    (432227684772, "PMR90A2"),
    (433965900215, "TACIT .45"),
    (449922733127, "MBZ-19"),
];

fn limb(zone: &str) -> Option<Limb> {
    Some(match zone {
        "head" | "neck" => Limb::Head,
        "upper_torso" | "lower_torso" | "crotch" | "clothing" => Limb::Body,
        "left_upper_arm" | "left_forearm" | "left_hand" => Limb::LeftArm,
        "right_upper_arm" | "right_forearm" | "right_hand" => Limb::RightArm,
        "left_thigh" | "left_calf" | "left_foot" => Limb::LeftLeg,
        "right_thigh" | "right_calf" | "right_foot" => Limb::RightLeg,
        _ => return None,
    })
}

/// The gadgets anybody can carry that go off, as the game writes them.
const BLASTS: [&str; 6] = ["FRAG GRENADE", "NITRO CELL", "CLAYMORE", "IMPACT GRENADE", "BREACH CHARGE", "HARD BREACH CHARGE"];

/// What did the damage: a gun by its name, a gadget by the name of the one its owner carried.
fn with(hit: &Value, loadout: &Value) -> String {
    let own = |slot: &str| loadout[slot]["value"].as_str().unwrap_or("").to_string();
    let kind = match hit["damageType"].as_str().unwrap_or("") {
        "bullet" => return hit["damageItemId"].as_u64().and_then(|id| GUNS.iter().find(|g| g.0 == id)).map_or(String::new(), |g| calm(g.1)),
        "melee" | "melee-finisher" | "melee-pushback" => "Melee",
        "falling" => "Fall",
        "gas-pipe-fire" => "Fire",
        "barbed_wire" => return calm("BARBED WIRE"),
        kind @ ("explosive" | "frag" | "contact-explosion" | "thermal_explosion" | "break-wall" | "projectile") => {
            let (first, second) = (own("primaryGadget"), own("secondaryGadget"));
            // An operator's own gadget can go off too: then it can't be told which it was.
            match (BLASTS.contains(&second.as_str()), kind) {
                (true, "explosive" | "frag") if ["", "ARMOR PACK", "E-HEAL MONITOR", "MAG-NET SYSTEM", "ACTIVE DEFENSE", "SIGNAL DISRUPTOR"].contains(&first.as_str()) => return calm(&second),
                (false, _) if !first.is_empty() => return calm(&first),
                _ => "Explosion",
            }
        }
        _ if !own("primaryGadget").is_empty() => return calm(&own("primaryGadget")),
        _ => "Gadget",
    };
    crate::lang::tr(kind).to_string()
}

/// A room as the game writes it, the floor on a line before: "2F\nMain Stairs".
fn room(place: &Value) -> String {
    let all = place["roomName"]["value"].as_str().unwrap_or("");
    all.lines().last().unwrap_or("").trim().to_string()
}

fn guns(loadout: &Value) -> Vec<(String, String)> {
    let one = |slot: &str| {
        let gun = &loadout[slot];
        let on = ["sight", "barrel", "grip", "underbarrel"].iter().filter_map(|part| gun[*part]["value"].as_str()).map(calm).collect::<Vec<_>>().join(", ");
        Some((calm(gun["name"]["value"].as_str()?), on))
    };
    ["primaryWeapon", "secondaryWeapon"].iter().filter_map(|s| one(s)).collect()
}

/// What the log said that matters here.
#[derive(PartialEq, Debug)]
pub enum Heard {
    /// A round is over, and this is its report.
    Ended(Box<Report>),
    /// The next round is on, or there is none.
    Next,
}

struct Who {
    name: String,
    team: u64,
}

/// The clock of a round, and what it is set to when the defuser is planted.
const ROUND: i64 = 180_000;
const PLANTED: i64 = 45_000;

/// Follows a match through the log, a line at a time.
#[derive(Default)]
pub struct Match {
    id: String,
    me: Option<u64>,
    players: HashMap<u64, Who>,
    /// Who died this round, by whom, whether by a shot to the head, and when.
    deaths: Vec<(u64, u64, bool, i64)>,
    /// When the round got going, and when the defuser was planted.
    began: Option<i64>,
    planted: Option<i64>,
}

impl Match {
    pub fn take(&mut self, line: &str) -> Option<Heard> {
        let at = line.find(SIGN)?;
        let kind = line[at + SIGN.len()..].split('"').next()?;
        if !KINDS.contains(&kind) {
            return None;
        }
        let v: Value = serde_json::from_str(&line[at + SIGN.len() - "{\"type\":\"".len()..]).ok()?;
        let (c, when) = (&v["content"], v["creationTime"].as_i64());
        let number = |v: &Value| v.as_u64();
        match kind {
            // Everybody joins after this, the player too.
            "match_started" => *self = Match { id: c["matchId"].as_str()?.to_string(), ..Default::default() },
            "player_joined" => {
                let id = number(&c["playerId"])?;
                if c["isLocalPlayer"] == true {
                    self.me = Some(id);
                }
                self.players.insert(id, Who { name: c["username"].as_str().unwrap_or("").to_string(), team: number(&c["team"])? });
            }
            "player_died" => self.deaths.push((number(&c["playerId"])?, number(&c["instigatorPlayerId"])?, c["headshot"] == true, when?)),
            "defuser_planted" => self.planted = when,
            "phase_changed" => {
                match c["phase"].as_str()? {
                    "prep" => (self.began, self.planted) = (None, None),
                    "action" => (self.began, self.planted) = (when, None),
                    _ => return None,
                }
                return Some(Heard::Next);
            }
            "match_ended" => return Some(Heard::Next),
            _ => {
                let deaths = std::mem::take(&mut self.deaths);
                return self.report(c, &deaths).map(|r| Heard::Ended(Box::new(r)));
            }
        }
        None
    }

    fn report(&self, c: &Value, deaths: &[(u64, u64, bool, i64)]) -> Option<Report> {
        let me = self.me?;
        let my_team = self.players.get(&me)?.team;
        if self.id.is_empty() {
            return None;
        }
        let none = Value::Null;
        // The ones who played this round first, then whoever only has a hit or a kill in it.
        let mut ids: Vec<u64> = Vec::new();
        let listed = c["players"].as_array()?;
        let hits = c["damageEvents"].as_array()?;
        let named = listed.iter().map(|p| p["playerId"].as_u64());
        let met = hits.iter().flat_map(|h| [h["instigatorPlayerId"].as_u64(), h["receiverPlayerId"].as_u64()]);
        for id in named.chain(met).flatten().chain(deaths.iter().flat_map(|d| [d.0, d.1])) {
            if self.players.contains_key(&id) && !ids.contains(&id) {
                ids.push(id);
            }
        }
        let about = |id: u64| listed.iter().find(|p| p["playerId"].as_u64() == Some(id)).unwrap_or(&none);
        let place = |id: u64| ids.iter().position(|i| *i == id);
        // What the clock had left: it runs down from three minutes, and from less after a plant.
        let clock = |when: i64| match (self.began, self.planted) {
            (_, Some(p)) if when >= p => Some(PLANTED - (when - p)),
            (Some(b), _) => Some(ROUND - (when - b)),
            _ => None,
        };
        let from = self.began.or_else(|| hits.iter().filter_map(|h| h["damageTime"].as_i64()).min()).unwrap_or(0);
        let mut made: Vec<Hit> = hits
            .iter()
            .filter_map(|h| {
                let when = h["damageTime"].as_i64()?;
                let by = h["instigatorPlayerId"].as_u64();
                let (a, b) = (&h["damageSourceLocation"], &h["damageHitLocation"]);
                let away = |axis: &str| Some((b[axis].as_f64()? - a[axis].as_f64()?) as f32);
                let far = || Some((away("x")?.powi(2) + away("y")?.powi(2) + away("z")?.powi(2)).sqrt());
                Some(Hit {
                    by: by.and_then(place),
                    of: place(h["receiverPlayerId"].as_u64()?)?,
                    lost: h["damageAmount"].as_u64()? as u32,
                    left: h["remainingHealth"].as_u64().unwrap_or(0) as u32,
                    when: when - from,
                    clock: clock(when),
                    limb: limb(h["damageHitZone"].as_str().unwrap_or("")),
                    with: with(h, &about(by.unwrap_or(u64::MAX))["loadout"]),
                    gadget: !matches!(h["damageType"].as_str(), Some("bullet" | "melee" | "melee-finisher" | "melee-pushback")),
                    far: far(),
                    higher: away("z"),
                    rooms: [room(a), room(b)],
                })
            })
            .filter(|h| h.lost > 0)
            .collect();
        made.sort_by_key(|h| h.when);
        let mut kills: Vec<Kill> = deaths.iter().filter_map(|d| Some(Kill { by: place(d.1).filter(|_| d.0 != d.1), of: place(d.0)?, headshot: d.2, when: d.3 - from, clock: clock(d.3) })).collect();
        // Now and then the log has the hit that left nothing, but not the death.
        for h in made.iter().filter(|h| h.left == 0) {
            if !kills.iter().any(|k| k.of == h.of) {
                kills.push(Kill { by: h.by.filter(|by| *by != h.of), of: h.of, headshot: h.limb == Some(Limb::Head), when: h.when, clock: h.clock });
            }
        }
        kills.sort_by_key(|k| k.when);
        Some(Report {
            id: self.id.clone(),
            number: c["roundData"]["index"].as_u64()? as u32,
            players: ids
                .iter()
                .map(|id| {
                    let (who, p) = (&self.players[id], about(*id));
                    Someone { name: who.name.clone(), operator: p["operatorName"]["value"].as_str().unwrap_or("").to_string(), you: *id == me, mate: who.team == my_team, guns: guns(&p["loadout"]) }
                })
                .collect(),
            hits: made,
            kills,
            exact: true,
        })
    }
}

/// The log's files, oldest first: they are named by the day.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("overlayed-")).map(|e| e.path()).collect();
    all.sort_unstable();
    all
}

/// Reads on in a file that grows, whole lines at a time.
struct Tail {
    file: PathBuf,
    at: u64,
    rest: Vec<u8>,
}

impl Tail {
    fn new(file: PathBuf) -> Self {
        let size = std::fs::metadata(&file).map_or(0, |m| m.len());
        Self { file, at: size.saturating_sub(MOST), rest: Vec::new() }
    }

    fn more(&mut self, mut each: impl FnMut(&str)) {
        // Opened anew each time and shut at once, so that it is never in the other's way.
        let Ok(mut f) = std::fs::File::open(&self.file) else { return };
        let size = f.metadata().map_or(0, |m| m.len());
        if size < self.at {
            (self.at, self.rest) = (0, Vec::new());
        }
        if size == self.at || f.seek(SeekFrom::Start(self.at)).is_err() {
            return;
        }
        let Ok(got) = f.take(MOST).read_to_end(&mut self.rest) else { return };
        self.at += got as u64;
        let whole = memchr::memrchr(b'\n', &self.rest).map_or(0, |i| i + 1);
        for line in self.rest[..whole].split(|b| *b == b'\n') {
            each(&String::from_utf8_lossy(line));
        }
        self.rest.drain(..whole);
    }
}

/// Starts looking for the log while Siege runs, the first time the report is wanted.
pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-hits".into()).spawn(follow);
    });
}

fn follow() {
    let Some(folder) = std::env::var_os("APPDATA").map(|a| Path::new(&a).join(FOLDER)) else { return };
    let mut tail: Option<(Tail, Match)> = None;
    loop {
        let playing = crate::fights::wanted() && crate::platform::running_games().iter().any(|g| crate::replay::is_siege(&g.0) || g.1.to_lowercase().contains("rainbow six"));
        if !playing {
            if tail.take().is_some() {
                crate::fights::hide();
            }
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        let there = files(&folder);
        let Some(newest) = there.last() else {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        match &mut tail {
            None => {
                // What is there already is read through for the match being played, which may have
                // begun the day before. Only a round that ended just now is shown.
                let (mut game, mut ended) = (Match::default(), Vec::<Report>::new());
                let (mut next, mut now) = (true, None);
                for file in there.iter().rev().take(2).rev() {
                    let mut t = Tail::new(file.clone());
                    t.more(|line| match game.take(line) {
                        Some(Heard::Ended(r)) => {
                            ended.retain(|e| e.id == r.id);
                            ended.push(*r);
                            next = false;
                        }
                        Some(Heard::Next) => next = true,
                        None => {}
                    });
                    now = Some(t);
                }
                let fresh = std::fs::metadata(newest).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t < FRESH);
                let last = if fresh && !next { ended.pop() } else { None };
                ended.into_iter().for_each(crate::fights::keep);
                if let Some(r) = last {
                    crate::fights::put(r, STAYS);
                }
                tail = now.map(|t| (t, game));
            }
            Some((t, game)) => {
                let mut hear = |line: &str| match game.take(line) {
                    Some(Heard::Ended(r)) => crate::fights::put(*r, STAYS),
                    Some(Heard::Next) => crate::fights::hide(),
                    None => {}
                };
                t.more(&mut hear);
                // A new day has a new file.
                if t.file != *newest {
                    *t = Tail { file: newest.clone(), at: 0, rest: Vec::new() };
                    t.more(&mut hear);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// Dev aid: every round in a folder of these logs, for a look at the report.
pub fn all(folder: &Path) -> Vec<Report> {
    let (mut game, mut found) = (Match::default(), Vec::new());
    for file in files(folder) {
        Tail::new(file).more(|line| {
            if let Some(Heard::Ended(r)) = game.take(line) {
                found.push(*r);
            }
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(kind: &str, when: i64, content: Value) -> String {
        format!(r#"[2026-01-01 10:00:00.000] [info] [SetupPipeServer] {{"type":"{kind}","game":"siege","content":{content},"creationTime":{when}}}"#)
    }

    /// A hit: who, on whom, with what it cost and left, where on the body, and when.
    fn hit(by: u64, of: u64, [lost, left]: [u64; 2], kind: &str, zone: &str, when: i64) -> Value {
        let place = |x: f64, z: f64, room: &str| json!({"x": x, "y": 2.0, "z": z, "roomName": {"id": 1, "value": room}});
        json!({"instigatorPlayerId": by, "receiverPlayerId": of, "damageAmount": lost, "remainingHealth": left, "damageType": kind, "damageHitZone": zone,
            "damageItemId": 238373619821u64, "damageTime": when, "damageSourceLocation": place(0.0, 1.0, "1F\nWest Hall"), "damageHitLocation": place(3.0, 5.0, "2F \nStudy")})
    }

    fn player(id: u64, operator: &str, gun: &str, gadgets: [&str; 2]) -> Value {
        json!({"playerId": id, "operatorName": {"value": operator}, "loadout": {"primaryWeapon": {"name": {"value": gun}, "sight": {"value": "RED DOT A"}, "barrel": {"value": "MUZZLE BRAKE"}},
            "primaryGadget": {"value": gadgets[0]}, "secondaryGadget": {"value": gadgets[1]}}})
    }

    fn begun() -> Match {
        let mut m = Match::default();
        m.take(&line("match_started", 0, json!({"matchId": "made-up-match"})));
        for (id, name, team, you) in [(11, "Nordwind", 0, true), (12, "Birch", 0, false), (21, "Rook1", 1, false), (22, "Pawn2", 1, false)] {
            assert_eq!(m.take(&line("player_joined", 1, json!({"playerId": id, "username": name, "team": team, "isLocalPlayer": you}))), None);
        }
        m
    }

    fn ended(m: &mut Match, number: u32, hits: Vec<Value>) -> Report {
        let players = json!([player(11, "ASH", "R4-C", ["BREACHING ROUND", "FRAG GRENADE"]), player(12, "THERMITE", "556XI", ["EXOTHERMIC CHARGE", "CLAYMORE"]), player(21, "SMOKE", "M590A1", ["REMOTE GAS GRENADE", "BARBED WIRE"]), player(22, "JÄGER", "416-C CARBINE", ["ACTIVE DEFENSE", "IMPACT GRENADE"])]);
        match m.take(&line("round_ended", 200_000, json!({"roundData": {"index": number}, "players": players, "damageEvents": hits}))) {
            Some(Heard::Ended(r)) => *r,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_round_is_put_together_from_the_log() {
        let mut m = begun();
        assert_eq!(m.take(&line("phase_changed", 10_000, json!({"phase": "planning"}))), None);
        assert_eq!(m.take(&line("phase_changed", 40_000, json!({"phase": "prep"}))), Some(Heard::Next));
        assert_eq!(m.take(&line("phase_changed", 100_000, json!({"phase": "action"}))), Some(Heard::Next));
        m.take(&line("player_died", 131_000, json!({"playerId": 21, "instigatorPlayerId": 11, "headshot": true})));
        m.take(&line("defuser_planted", 140_000, json!({"playerId": 11})));
        // In the order they were written, which needn't be the order they were made.
        let r = ended(&mut m, 4, vec![
            hit(11, 21, [80, 0], "bullet", "neck", 131_000),
            hit(11, 21, [40, 80], "bullet", "left_forearm", 130_500),
            hit(21, 11, [15, 95], "gas", "upper_torso", 135_000),
            hit(22, 11, [60, 35], "explosive", "lower_torso", 145_000),
            hit(12, 11, [5, 30], "melee", "right_foot", 146_000),
            hit(11, 22, [0, 100], "bullet", "head", 147_000),
        ]);
        assert_eq!((r.id.as_str(), r.number, r.exact, r.me()), ("made-up-match", 4, true, Some(0)));
        assert_eq!(r.players.iter().map(|p| (p.name.as_str(), p.operator.as_str(), p.you, p.mate)).collect::<Vec<_>>(), [("Nordwind", "ASH", true, true), ("Birch", "THERMITE", false, true), ("Rook1", "SMOKE", false, false), ("Pawn2", "JÄGER", false, false)]);
        assert_eq!(r.players[0].guns, [("R4-C".to_string(), "Red Dot A, Muzzle Brake".to_string())]);
        let hits: Vec<_> = r.hits.iter().map(|h| (h.by.unwrap(), h.of, h.lost, h.left, h.limb.unwrap(), h.clock.unwrap())).collect();
        // Three minutes from when the round gets going, and three quarters of one after a plant.
        assert_eq!(hits, [
            (0, 2, 40, 80, Limb::LeftArm, 149_500),
            (0, 2, 80, 0, Limb::Head, 149_000),
            (2, 0, 15, 95, Limb::Body, 145_000),
            (3, 0, 60, 35, Limb::Body, 40_000),
            (1, 0, 5, 30, Limb::RightLeg, 39_000),
        ]);
        let h = &r.hits[1];
        assert_eq!((h.far, h.higher, h.rooms.clone(), h.gadget), (Some(5.0), Some(4.0), ["West Hall".to_string(), "Study".to_string()], false));
        assert_eq!(r.hits.iter().map(|h| h.with.as_str()).collect::<Vec<_>>()[2..], ["Remote Gas Grenade", "Impact Grenade", "Melee"]);
        assert!(!r.hits[0].with.is_empty() && r.hits[2].gadget && !r.hits[4].gadget);
        assert_eq!(r.kills, [Kill { by: Some(0), of: 2, headshot: true, when: 31_000, clock: Some(149_000) }]);
        assert_eq!(r.converted(), Some(100));

        // The next round knows nothing of this one's deaths, nor of its plant.
        m.take(&line("phase_changed", 240_000, json!({"phase": "prep"})));
        m.take(&line("phase_changed", 285_000, json!({"phase": "action"})));
        let next = ended(&mut m, 5, vec![hit(22, 12, [10, 100], "bullet", "left_calf", 286_000)]);
        assert_eq!((next.number, next.kills.len(), next.hits[0].clock), (5, 0, Some(179_000)));
        // A death the log left out is known by the hit that left nothing.
        m.take(&line("phase_changed", 300_000, json!({"phase": "action"})));
        let quiet = ended(&mut m, 6, vec![hit(11, 22, [125, 0], "bullet", "head", 310_000)]);
        assert_eq!(quiet.kills, [Kill { by: Some(0), of: 3, headshot: true, when: 10_000, clock: Some(170_000) }]);
        // Nor the next match of this one's players.
        m.take(&line("match_started", 900_000, json!({"matchId": "another"})));
        assert_eq!(m.take(&line("round_ended", 990_000, json!({"roundData": {"index": 0}, "players": [], "damageEvents": []}))), None);
    }

    #[test]
    fn anything_else_in_the_log_is_passed_over() {
        let mut m = begun();
        for l in ["", "[info] something else", r#"[info] [SetupPipeServer] {"type":"round_ended","#, &line("player_kills", 5, json!({"playerId": 21, "kills": 3})), &line("phase_changed", 5, json!({"phase": "results"}))] {
            assert_eq!(m.take(l), None, "{l}");
        }
        assert_eq!(m.take(&line("match_ended", 5, json!({}))), Some(Heard::Next));
    }

    #[test]
    fn a_growing_file_is_read_whole_lines_at_a_time() {
        use std::io::Write;
        let file = std::env::temp_dir().join(format!("padloom-hits-{}.log", std::process::id()));
        std::fs::write(&file, "one\ntwo\nthr").unwrap();
        let mut t = Tail::new(file.clone());
        let read = |t: &mut Tail| {
            let mut got = Vec::new();
            t.more(|l| got.push(l.to_string()));
            got.retain(|l| !l.is_empty());
            got
        };
        // It starts at the beginning of a file as small as this.
        assert_eq!(read(&mut t), ["one", "two"]);
        assert!(read(&mut t).is_empty());
        std::fs::File::options().append(true).open(&file).unwrap().write_all("ee\nfour\n".as_bytes()).unwrap();
        assert_eq!(read(&mut t), ["three", "four"]);
        // Begun again from nothing.
        std::fs::write(&file, "new\n").unwrap();
        assert_eq!(read(&mut t), ["new"]);
        let _ = std::fs::remove_file(&file);
        assert!(read(&mut t).is_empty());
    }
}
