//! Every hit of a Siege round, for the damage report (see `fights`): who, on whom, where on the
//! body, with what and for how much. The overlay of the stats.cc app writes the round's hits to a
//! log on this PC the moment the round ends, and where that log is, Padloom reads it. It is
//! looked for quietly and nothing depends on it: without it the report is worked out from the
//! replay Siege saves (see `damage`), which doesn't say where a hit landed.
//!
//! The log is only read, never changed, and nothing from it leaves the PC. Of what it says while
//! a round is still being played, only what the report needs once it is over is kept.

use crate::board::live::{self as table, Table};
use crate::fights::{Did, Hit, How, Kill, Report, Someone, Why, Zone, calm};
use crate::siege::show::{self, Phase};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Where the log is, from the folder programs keep their things in. A file a day.
const FOLDER: &str = r"overlayed\apps\01JZE3KDF3S2F7WHZY787PDX8Z\logs";
/// A day's file is a few megabytes. Of one that is larger, the end is read.
const MOST: u64 = 48 << 20;
/// What comes before each thing it tells of.
const SIGN: &str = "[SetupPipeServer] {\"type\":\"";
/// What comes before who came to a match together, in the other file of a day. It is there once
/// everybody has joined, for both teams.
const GROUPS: &str = "Overlay profiles fetched {\"squads\":";
/// The things listened for.
const KINDS: [&str; 14] = [
    "match_started",
    "player_joined",
    "player_died",
    "player_downed",
    "player_life_state_changed",
    "player_assists_changed",
    "defuser_dropped",
    "defuser_picked_up",
    "defuser_planted",
    "defuser_sabotaged",
    "map_changed",
    "round_ended",
    "phase_changed",
    "match_ended",
];
/// What the log last said is old news to the scoreboard after this long.
const OLD: Duration = Duration::from_secs(20 * 60);
/// A report from before Padloom looked still comes up if the round ended this short a while ago.
const FRESH: Duration = Duration::from_secs(40);

/// The guns, by the number the game has for each. Learnt from who carried what in the rounds
/// looked at, and most of the numbers follow the alphabet. One not listed is told by `fired`.
const GUNS: &[(u64, &str)] = &[
    (238373619809, "CSRX 300"),
    (238373619810, ".44 Mag Semi-Auto"),
    (238373619811, "1911 TACOPS"),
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
    (238373619835, "C75 Auto"),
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
    (238373619850, "GSH-18"),
    (238373619851, "ITA12L"),
    (238373619852, "ITA12S"),
    (238373619853, "K1A"),
    (238373619854, "KERATOS .357"),
    (238373619856, "L85A2"),
    (238373619857, "LFP586"),
    (238373619858, "LMG-E"),
    (238373619861, "M1014"),
    (238373619862, "M12"),
    (238373619863, "M249 SAW"),
    (238373619864, "M249"),
    (238373619865, "M4"),
    (238373619866, "M45 MEUSOC"),
    (238373619867, "M590A1"),
    (238373619868, "M762"),
    (238373619869, "M870"),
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
    (238373619880, "P-10C"),
    (238373619881, "P10 RONI"),
    (238373619882, "P12"),
    (238373619884, "P229"),
    (238373619885, "P9"),
    (238373619886, "P90"),
    (238373619888, "PARA-308"),
    (238373619889, "PDW9"),
    (238373619891, "PMM"),
    (238373619892, "PRB92"),
    (238373619893, "Q-929"),
    (238373619894, "R4-C"),
    (238373619895, "RG15"),
    (238373619896, "SASG-12"),
    (238373619897, "SCORPION EVO 3 A1"),
    (238373619900, "SIX12 SD"),
    (238373619901, "SIX12"),
    (238373619903, "SMG-11"),
    (238373619904, "SMG-12"),
    (238373619905, "SPAS-12"),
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
    (379128589063, "POF-9"),
    (402828637299, ".44 Vendetta"),
    (410390222819, "PCX-33"),
    (417867534839, "Reaper MK2"),
    (432227684772, "PMR90A2"),
    (433965900215, "TACIT .45"),
    (437464101700, "XK23"),
    (449922733127, "MBZ-19"),
];

fn how(kind: &str) -> How {
    match kind {
        "bullet" => How::Shot,
        "melee" | "melee-finisher" | "melee-pushback" | "breach-kick" => How::Melee,
        "explosive" | "frag" | "contact-explosion" | "thermal_explosion" | "break-wall" => How::Blast,
        "fire" | "gas-pipe-fire" => How::Fire,
        "gas" | "toxic" => How::Gas,
        "barbed_wire" | "area-control" | "laser" | "paralyzed" => How::Trap,
        "falling" => How::Fall,
        "" => How::Unknown,
        _ => How::Gadget,
    }
}

/// The gadgets anybody can carry that go off, as the game writes them.
const BLASTS: [&str; 6] = ["FRAG GRENADE", "NITRO CELL", "CLAYMORE", "IMPACT GRENADE", "BREACH CHARGE", "HARD BREACH CHARGE"];

/// The gun with that number, of somebody who carried those two.
fn fired(id: u64, carried: [&str; 2]) -> Option<&str> {
    let named = |g: &str| GUNS.iter().any(|k| k.1.eq_ignore_ascii_case(g));
    match GUNS.iter().find(|g| g.0 == id).map(|g| g.1) {
        // Caveira's is a PRB92 to the game, with a number they share.
        Some("PRB92") if carried.iter().any(|g| g.eq_ignore_ascii_case("LUISON")) => Some("LUISON"),
        Some(gun) => Some(gun),
        // Not the one that has another number, nor what fires no bullets: then it is the one left.
        None => {
            let mut left = carried.into_iter().filter(|g| !g.is_empty() && !named(g) && !g.contains("SHIELD") && *g != "GONNE-6");
            left.next().filter(|_| left.next().is_none())
        }
    }
}

/// What did the damage: a gun by its name, a gadget by the name of the one its owner carried.
fn with(hit: &Value, loadout: &Value) -> String {
    let own = |slot: &str| loadout[slot]["value"].as_str().unwrap_or("").to_string();
    let kind = match hit["damageType"].as_str().unwrap_or("") {
        "bullet" => {
            let carried = ["primaryWeapon", "secondaryWeapon"].map(|slot| loadout[slot]["name"]["value"].as_str().unwrap_or(""));
            return hit["damageItemId"].as_u64().and_then(|id| fired(id, carried)).map_or(String::new(), calm);
        }
        "melee" | "melee-finisher" | "melee-pushback" | "breach-kick" => "Melee",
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

/// A floor and a room as the game writes them, the floor on a line before: "2F\nMain Stairs".
/// Outside it says only that.
fn room(place: &Value) -> (String, String) {
    let all = place["roomName"]["value"].as_str().unwrap_or("");
    let mut lines = all.lines().map(str::trim).filter(|l| !l.is_empty());
    match (lines.next(), lines.next_back()) {
        (Some(floor), Some(room)) => (floor.to_string(), room.to_string()),
        (Some(only), None) => (String::new(), only.to_string()),
        _ => Default::default(),
    }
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
    id: String,
    name: String,
    team: u64,
    life: Life,
    assists: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Life {
    #[default]
    Up,
    Down,
    Dead,
}

fn life(word: &str) -> Life {
    match word {
        "dead" => Life::Dead,
        "downed" => Life::Down,
        _ => Life::Up,
    }
}

/// Somebody's death as it was told: who, by whom, whether by a shot to the head, when, and who
/// was given an assist for it.
struct Death {
    of: u64,
    /// Nobody for a fall, say, or where the log doesn't tell.
    by: Option<u64>,
    headshot: bool,
    when: i64,
    assists: Vec<u64>,
}

/// An assist is told of just after the death it is for.
const HELPED: i64 = 2500;

/// The clock of a round, and what it is set to when the defuser is planted.
const ROUND: i64 = 180_000;
const PLANTED: i64 = 45_000;

/// Follows a match through the log, a line at a time.
#[derive(Default)]
pub struct Match {
    id: String,
    me: Option<u64>,
    players: HashMap<u64, Who>,
    deaths: Vec<Death>,
    /// Who was knocked down, by whom, and who got up again.
    downs: Vec<(u64, Option<u64>, i64)>,
    ups: Vec<(u64, i64)>,
    /// When the round got going, and when and by whom the defuser was planted and disabled.
    began: Option<i64>,
    planted: Option<(i64, Option<u64>)>,
    /// When the player's own team dropped the defuser, while it lies there. The other team's is
    /// none of this: the game doesn't tell its opponents either.
    pub dropped: Option<i64>,
    disabled: Option<(i64, Option<u64>)>,
    /// Where it stands now, and whether the player is out of it, for what is shown over it.
    pub phase: Phase,
    pub dead: bool,
    map: String,
    /// When it began, as a line of the log says when it was written.
    since: String,
    /// The same for the scoreboard, which goes on during the round.
    pub table: Table,
}

/// Who came to a match together, with when that was written.
type Groups = (String, Vec<Vec<String>>);

/// When a line was written, on this PC's clock: the files of a day are alike in that.
fn stamp(line: &str) -> &str {
    line.get(1..24).filter(|s| s.starts_with("20")).unwrap_or("")
}

fn groups(line: &str) -> Option<Groups> {
    let at = line.find(GROUPS)? + GROUPS.len();
    // More about them follows on the same line, which is nothing to Padloom.
    let all = serde_json::Deserializer::from_str(&line[at..]).into_iter::<Vec<Vec<String>>>().next()?.ok()?;
    Some((stamp(line).to_string(), all.into_iter().map(|g| g.into_iter().map(|id| id.to_lowercase()).collect()).collect()))
}

impl Match {
    /// Told who came together. That of a match before is none of this one's.
    fn came(&mut self, (at, all): Groups) {
        if !self.id.is_empty() && at >= self.since {
            self.table.groups(all);
        }
    }

    pub fn take(&mut self, line: &str) -> Option<Heard> {
        let at = line.find(SIGN)?;
        let kind = line[at + SIGN.len()..].split('"').next()?;
        let (ours, theirs) = (KINDS.contains(&kind), table::KINDS.contains(&kind));
        if !ours && !theirs {
            return None;
        }
        let v: Value = serde_json::from_str(&line[at + SIGN.len() - "{\"type\":\"".len()..]).ok()?;
        let (c, when) = (&v["content"], v["creationTime"].as_i64());
        if theirs {
            self.table.take(kind, c);
        }
        if !ours {
            return None;
        }
        let number = |v: &Value| v.as_u64();
        match kind {
            // Everybody joins after this, the player too.
            "match_started" => *self = Match { id: c["matchId"].as_str()?.to_string(), map: calm(c["map"]["name"]["value"].as_str().unwrap_or("")), since: stamp(line).to_string(), table: std::mem::take(&mut self.table), phase: Phase::Picks, ..Default::default() },
            "map_changed" => self.map = calm(c["map"]["name"]["value"].as_str().unwrap_or("")),
            "player_joined" => {
                let id = number(&c["playerId"])?;
                if c["isLocalPlayer"] == true {
                    self.me = Some(id);
                }
                let who = Who {
                    id: c["profileId"].as_str().unwrap_or("").to_lowercase(),
                    name: c["username"].as_str().unwrap_or("").to_string(),
                    team: number(&c["team"])?,
                    life: life(c["lifeState"].as_str().unwrap_or("")),
                    assists: number(&c["matchStats"]["assists"]).unwrap_or(0),
                };
                self.players.insert(id, who);
            }
            "player_died" => {
                let of = number(&c["playerId"])?;
                self.dead |= Some(of) == self.me;
                self.deaths.push(Death { of, by: number(&c["instigatorPlayerId"]), headshot: c["headshot"] == true, when: when?, assists: Vec::new() });
            }
            "player_downed" => self.downs.push((number(&c["playerId"])?, number(&c["instigatorPlayerId"]), when?)),
            "player_life_state_changed" => {
                let id = number(&c["playerId"])?;
                let now = life(c["lifeState"].as_str()?);
                let was = std::mem::replace(&mut self.players.get_mut(&id)?.life, now);
                if (was, now) == (Life::Down, Life::Up) {
                    self.ups.push((id, when?));
                }
            }
            "player_assists_changed" => {
                let (id, sum) = (number(&c["playerId"])?, number(&c["assists"])?);
                let p = self.players.get_mut(&id)?;
                let more = sum > std::mem::replace(&mut p.assists, sum);
                let team = p.team;
                let (players, when) = (&self.players, when?);
                let foe = |d: &Death| players.get(&d.of).is_some_and(|p| p.team != team);
                if let Some(d) = self.deaths.iter_mut().rfind(|d| more && foe(d) && d.by != Some(id) && (when - d.when).abs() <= HELPED && !d.assists.contains(&id)) {
                    d.assists.push(id);
                }
            }
            "defuser_dropped" => {
                let team = |id: u64| self.players.get(&id).map(|p| p.team);
                let (by, own) = (team(number(&c["playerId"])?)?, team(self.me?)?);
                self.dropped = when.filter(|_| by == own);
            }
            "defuser_picked_up" => self.dropped = None,
            "defuser_planted" => (self.planted, self.dropped) = (Some((when?, number(&c["playerId"]))), None),
            "defuser_sabotaged" => self.disabled = Some((when?, number(&c["playerId"]))),
            "phase_changed" => {
                self.phase = match c["phase"].as_str()? {
                    "intro" | "planning" => Phase::Picks,
                    "prep" => Phase::Prep,
                    "action" => Phase::Action,
                    "results" => Phase::Between,
                    _ => return None,
                };
                if matches!(self.phase, Phase::Prep | Phase::Action) {
                    self.fresh(if self.phase == Phase::Action { when } else { None });
                    return Some(Heard::Next);
                }
            }
            // Said as the player leaves the match, half a minute after its last round: everybody has
            // gone by then, and looking for another one only begins after it.
            "match_ended" => {
                self.phase = Phase::Over;
                return Some(Heard::Next);
            }
            _ => {
                let r = self.report(c, when);
                if let Some(r) = &r {
                    self.table.tell(r);
                }
                self.phase = Phase::Between;
                self.fresh(None);
                return r.map(|r| Heard::Ended(Box::new(r)));
            }
        }
        None
    }

    /// Nothing of the round before is part of the one that begins.
    fn fresh(&mut self, began: Option<i64>) {
        (self.began, self.planted, self.dropped, self.disabled, self.dead) = (began, None, None, None, false);
        self.deaths.clear();
        self.downs.clear();
        self.ups.clear();
        self.players.values_mut().for_each(|p| p.life = Life::Up);
    }

    fn report(&self, c: &Value, over: Option<i64>) -> Option<Report> {
        let deaths = &self.deaths;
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
        // Somebody who had to come back to the round has another number since, and is one player.
        let whose = |id: u64| self.players.get(&id).map(|p| p.id.as_str()).filter(|p| !p.is_empty());
        let same = |a: u64, b: u64| a == b || whose(a).is_some_and(|p| whose(b) == Some(p));
        for id in named.chain(met).flatten().chain(deaths.iter().flat_map(|d| [Some(d.of), d.by]).flatten()) {
            if self.players.contains_key(&id) && !ids.iter().any(|i| same(*i, id)) {
                ids.push(id);
            }
        }
        let about = |id: u64| listed.iter().find(|p| p["playerId"].as_u64() == Some(id)).unwrap_or(&none);
        let place = |id: u64| ids.iter().position(|i| same(*i, id));
        // What the clock had left: it runs down from three minutes, and from less after a plant.
        let clock = |when: i64| match (self.began, self.planted) {
            (_, Some((p, _))) if when >= p => Some(PLANTED - (when - p)),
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
                let ([room_a, room_b], kind) = ([room(a), room(b)], how(h["damageType"].as_str().unwrap_or("")));
                let away = |axis: &str| Some((b[axis].as_f64()? - a[axis].as_f64()?) as f32);
                let far = || Some((away("x")?.powi(2) + away("y")?.powi(2) + away("z")?.powi(2)).sqrt());
                Some(Hit {
                    by: by.and_then(place),
                    of: place(h["receiverPlayerId"].as_u64()?)?,
                    lost: h["damageAmount"].as_u64()? as u32,
                    left: h["remainingHealth"].as_u64().unwrap_or(0) as u32,
                    when: when - from,
                    clock: clock(when),
                    // Fire and gas are said to hit somewhere, but it means nothing.
                    zone: Zone::of(h["damageHitZone"].as_str().unwrap_or("")).filter(|_| matches!(kind, How::Shot | How::Melee)),
                    lying: h["healthState"] == "downed" && self.downs.iter().any(|d| Some(d.0) == h["receiverPlayerId"].as_u64() && d.2 < when - 50),
                    theirs: h["instigatorHealth"].as_u64().map(|v| v as u32),
                    with: with(h, &about(by.unwrap_or(u64::MAX))["loadout"]),
                    how: kind,
                    far: far(),
                    higher: away("z"),
                    rooms: [room_a.1, room_b.1],
                    floors: [room_a.0, room_b.0],
                })
            })
            .filter(|h| h.lost > 0)
            .collect();
        made.sort_by_key(|h| h.when);
        let mut kills: Vec<Kill> = deaths.iter().filter_map(|d| Some(Kill { by: d.by.filter(|by| *by != d.of).and_then(place), of: place(d.of)?, headshot: d.headshot, when: d.when - from, clock: clock(d.when), assists: d.assists.iter().filter_map(|a| place(*a)).collect() })).collect();
        // Now and then the log has the hit that left nothing, but not the death.
        for h in made.iter().filter(|h| h.left == 0) {
            if !kills.iter().any(|k| k.of == h.of) {
                kills.push(Kill { by: h.by.filter(|by| *by != h.of), of: h.of, headshot: h.zone == Some(Zone::Head), when: h.when, clock: h.clock, assists: Vec::new() });
            }
        }
        kills.sort_by_key(|k| k.when);
        let did = |by: Option<u64>, of: Option<u64>, when: i64| Did { by: by.and_then(place), of: of.and_then(place), when: when - from, clock: clock(when) };
        // How a round was won, as the log puts it: 2 is a round lost, and above it are the ways.
        let round = &c["roundData"];
        let [mine, theirs] = [my_team, 1 - my_team.min(1)].map(|t| &round[if t == 0 { "team0" } else { "team1" }]);
        let state = |t: &Value| t["state"].as_u64().filter(|s| *s >= 2);
        let won = match (state(mine), state(theirs)) {
            (Some(2), _) => Some(false),
            (_, Some(2)) => Some(true),
            _ => None,
        };
        let why = match won.and_then(|w| state(if w { mine } else { theirs })) {
            Some(3) => Some(Why::Kills),
            Some(4) => Some(Why::Goal),
            Some(5) => Some(Why::Time),
            _ => None,
        };
        Some(Report {
            map: self.map.clone(),
            long: over.zip(self.began).map(|(o, b)| o - b).filter(|l| *l > 0),
            attack: mine["role"].as_str().map(|r| r == "attacker"),
            won,
            why,
            planted: self.planted.map(|(t, by)| did(by, None, t)),
            disabled: self.disabled.map(|(t, by)| did(by, None, t)),
            downs: self.downs.iter().map(|d| did(d.1, Some(d.0), d.2)).collect(),
            ups: self.ups.iter().map(|u| did(None, Some(u.0), u.1)).collect(),
            id: self.id.clone(),
            number: c["roundData"]["index"].as_u64()? as u32,
            players: ids
                .iter()
                .map(|id| {
                    let (who, p) = (&self.players[id], about(*id));
                    let left = p["finalHealth"].as_u64().filter(|_| p["finalLifeState"] != "dead").map(|v| v as u32);
                    Someone { id: who.id.clone(), name: who.name.clone(), operator: p["operatorName"]["value"].as_str().unwrap_or("").to_string(), you: same(*id, me), mate: who.team == my_team, guns: guns(&p["loadout"]), left }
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
    those(folder, "overlayed-")
}

/// The files `groups` are in.
fn others(folder: &Path) -> Vec<PathBuf> {
    those(folder, "app-")
}

/// The files of a folder with such names, the newest last.
fn those(folder: &Path, start: &str) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(start)).map(|e| e.path()).collect();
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

/// Reads on in the newest of these files, and in the one before it to its end: a new day has a new
/// one.
fn on(tail: &mut Tail, newest: &Path, mut each: impl FnMut(&str)) {
    tail.more(&mut each);
    if tail.file != newest {
        *tail = Tail { file: newest.to_path_buf(), at: 0, rest: Vec::new() };
        tail.more(&mut each);
    }
}

/// Starts looking for the log while Siege runs, the first time the report or the scoreboard is
/// wanted.
pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-hits".into()).spawn(follow);
    });
}

/// Whether the log told of the game in the last while: then it is what says how far a match is.
pub fn live() -> bool {
    HEARD.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < Duration::from_secs(240))
}

static HEARD: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

fn heard() {
    *HEARD.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

/// When a line was written that tells of a match, as the log has it: in milliseconds since 1970.
/// Most lines are about other things, and go on being written when no match can be heard: they
/// say nothing of whether one is followed. In a match these are never more than 80 s apart, and
/// outside of one there are none.
fn told_at(line: &str) -> Option<i64> {
    let said = &line[line.find(SIGN)? + SIGN.len()..];
    let kind = said.split('"').next()?;
    if !KINDS.contains(&kind) && !table::KINDS.contains(&kind) {
        return None;
    }
    let at = said.rsplit_once("\"creationTime\":")?.1;
    at[..at.find(|c: char| !c.is_ascii_digit()).unwrap_or(at.len())].parse().ok()
}

/// How long ago that was.
fn ago(told: i64) -> Duration {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    now.saturating_sub(Duration::from_millis(told.max(0) as u64))
}

fn follow() {
    let Some(folder) = std::env::var_os("APPDATA").map(|a| Path::new(&a).join(FOLDER)) else { return };
    let mut tail: Option<(Tail, Match)> = None;
    let mut more: Option<Tail> = None;
    let mut played = false;
    loop {
        let playing = (crate::fights::wanted() || crate::board::followed() || crate::siege::defuser::wanted()) && crate::replay::running().is_some();
        if !playing {
            (tail, more) = (None, None);
            if std::mem::take(&mut played) {
                crate::siege::after::due(true);
                show::game_over();
            }
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        played = true;
        crate::siege::after::due(false);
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
                let (mut next, mut now, mut told) = (true, None, None);
                for file in there.iter().rev().take(2).rev() {
                    let mut t = Tail::new(file.clone());
                    t.more(|line| {
                        told = told_at(line).or(told);
                        match game.take(line) {
                            Some(Heard::Ended(r)) => {
                                ended.retain(|e| e.id == r.id);
                                ended.push(*r);
                                next = false;
                            }
                            Some(Heard::Next) => next = true,
                            None => {}
                        }
                    });
                    now = Some(t);
                }
                // The last one said is of the match there is, if that began before it.
                let mut came = None;
                for file in others(&folder).iter().rev().take(2).rev() {
                    let mut t = Tail::new(file.clone());
                    t.more(|line| came = groups(line).or(came.take()));
                    more = Some(t);
                }
                came.into_iter().for_each(|g| game.came(g));
                let age = told.map_or(OLD, ago);
                let fresh = age < FRESH;
                let last = if fresh && !next { ended.pop() } else { None };
                ended.into_iter().for_each(crate::fights::keep);
                if fresh {
                    heard();
                    show::set_phase(game.phase);
                    if game.phase == Phase::Over {
                        show::left();
                    }
                    show::set_dead(game.dead);
                    show::set_dropped(game.dropped.map(|_| Instant::now()));
                }
                // Of a match that is long over nothing is shown.
                let past = game.table.ended();
                if let Some(now) = game.table.news().filter(|_| age < OLD) {
                    let id = now.id.clone();
                    crate::board::stands(now, age);
                    past.into_iter().filter(|p| p.id == id).for_each(|p| crate::board::round(p, None));
                }
                if let Some(r) = last {
                    crate::fights::put(r);
                }
                tail = now.map(|t| (t, game));
            }
            Some((t, game)) => {
                // The reports of rounds that ended just now.
                let mut fresh: Vec<Report> = Vec::new();
                let mut hear = |line: &str| {
                    if told_at(line).is_none() {
                        return;
                    }
                    let (id, was) = (game.id.clone(), game.dropped);
                    let told = game.take(line);
                    heard();
                    if game.id != id {
                        crate::fights::new_match(&game.id);
                        show::new_match();
                    }
                    // Told the same again nothing happens.
                    show::set_phase(game.phase);
                    if game.phase == Phase::Over {
                        show::left();
                    }
                    show::set_dead(game.dead);
                    if game.dropped != was {
                        show::set_dropped(game.dropped.map(|_| Instant::now()));
                    }
                    match told {
                        Some(Heard::Ended(r)) => fresh.push(*r),
                        // The next round is on already: they are only to look back at.
                        Some(Heard::Next) => fresh.drain(..).for_each(crate::fights::keep),
                        None => {}
                    }
                };
                on(t, newest, &mut hear);
                // After them, for it is written once everybody has joined.
                if let Some(newest) = others(&folder).last() {
                    let more = more.get_or_insert_with(|| Tail { file: newest.clone(), at: 0, rest: Vec::new() });
                    on(more, newest, |line| groups(line).into_iter().for_each(|g| game.came(g)));
                }
                for p in game.table.ended() {
                    crate::board::round(p, Some(Duration::ZERO));
                }
                if let Some(now) = game.table.news() {
                    crate::board::stands(now, Duration::ZERO);
                    // Whether the card of a match this round decided goes first, or the round's
                    // report: the two are never up together.
                    crate::siege::after::look(false);
                }
                fresh.into_iter().for_each(crate::fights::put);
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

/// Dev aid: every round in a folder of these logs as the scoreboard has it.
pub fn rounds(folder: &Path) -> Vec<crate::board::Past> {
    let mut game = Match::default();
    for file in files(folder) {
        Tail::new(file).more(|line| {
            game.take(line);
        });
    }
    game.table.ended()
}

/// Dev aid: how one match stood after so many rounds, or, `playing`, as the next was going on: a
/// moment before that one ended.
pub fn stages(folder: &Path, id: &str, rounds: u32, playing: bool) -> Vec<(crate::board::Now, Vec<crate::board::Past>)> {
    let mut game = Match::default();
    let (mut told, mut ended, mut now) = (Vec::new(), Vec::new(), None);
    let mut done = false;
    let mut came: Vec<Groups> = Vec::new();
    for file in others(folder) {
        Tail::new(file).more(|line| came.extend(groups(line)));
    }
    let mut came = came.into_iter().peekable();
    for file in files(folder) {
        Tail::new(file).more(|line| {
            if done {
                return;
            }
            while let Some(g) = came.next_if(|g| g.0.as_str() <= stamp(line)) {
                game.came(g);
            }
            let over = line.contains(r#"{"type":"round_ended""#);
            let before = if over && playing { game.table.news() } else { None };
            game.take(line);
            let past: Vec<_> = game.table.ended().into_iter().filter(|p| p.id.starts_with(id)).collect();
            if past.iter().any(|p| p.number >= rounds) {
                now = before.or(now.take());
                done = true;
                return;
            }
            let last = past.last().is_some_and(|p| p.number + 1 == rounds);
            ended.extend(past);
            if let Some(n) = game.table.news().filter(|n| n.id.starts_with(id)) {
                now = Some(n);
            }
            done = last && !playing;
        });
    }
    if let Some(n) = now {
        told.push((n, ended));
    }
    told
}

#[cfg(test)]
mod told {
    use super::*;

    #[test]
    fn only_what_tells_of_a_match_counts_as_following_one() {
        let said = |kind: &str| format!(r#"[2026-01-01 10:00:00.000] [info] [SetupPipeServer] {{"type":"{kind}","game":"siege","content":{{}},"creationTime":1767261600123}}"#);
        assert_eq!([told_at(&said("phase_changed")), told_at(&said("player_stats_changed"))], [Some(1767261600123); 2]);
        // The rest goes on whether or not a match can be heard.
        for other in [said("started_queuing").as_str(), "[2026-01-01 10:00:00.000] [info] [UpdateManager] Nothing new", "[2026-01-01 10:00:00.000] [info] [SetupPipeServer] Connected", ""] {
            assert_eq!(told_at(other), None, "{other}");
        }
        assert!(ago(1767261600123) > Duration::from_secs(60) && ago(i64::MAX) == Duration::ZERO);
    }
}

/// For the tests that go over real logs: after every line what it changed, as `follow` has it.
#[cfg(test)]
pub fn each(folder: &Path, mut f: impl FnMut(&str, Option<crate::board::Now>, Vec<crate::board::Past>)) {
    let mut game = Match::default();
    for file in files(folder) {
        Tail::new(file).more(|line| {
            game.take(line);
            let ended = game.table.ended();
            f(line, game.table.news(), ended);
        });
    }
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
        json!({"playerId": id, "finalHealth": if id == 21 { 0 } else { 30 }, "finalLifeState": if id == 21 { "dead" } else { "normal" }, "operatorName": {"value": operator}, "loadout": {"primaryWeapon": {"name": {"value": gun}, "sight": {"value": "RED DOT A"}, "barrel": {"value": "MUZZLE BRAKE"}},
            "primaryGadget": {"value": gadgets[0]}, "secondaryGadget": {"value": gadgets[1]}}})
    }

    fn begun() -> Match {
        let mut m = Match::default();
        m.take(&line("match_started", 0, json!({"matchId": "made-up-match", "map": {"name": {"value": "COASTLINE"}}})));
        for (id, name, team, you) in [(11, "Nordwind", 0, true), (12, "Birch", 0, false), (21, "Rook1", 1, false), (22, "Pawn2", 1, false)] {
            assert_eq!(m.take(&line("player_joined", 1, json!({"playerId": id, "username": name, "team": team, "isLocalPlayer": you}))), None);
        }
        m
    }

    fn ended(m: &mut Match, number: u32, hits: Vec<Value>) -> Report {
        let players = json!([player(11, "ASH", "R4-C", ["BREACHING ROUND", "FRAG GRENADE"]), player(12, "THERMITE", "556XI", ["EXOTHERMIC CHARGE", "CLAYMORE"]), player(21, "SMOKE", "M590A1", ["REMOTE GAS GRENADE", "BARBED WIRE"]), player(22, "JÄGER", "416-C CARBINE", ["ACTIVE DEFENSE", "IMPACT GRENADE"])]);
        match m.take(&line("round_ended", 200_000, json!({"roundData": {"index": number, "team0": {"role": "attacker", "state": 4}, "team1": {"role": "defender", "state": 2}}, "players": players, "damageEvents": hits}))) {
            Some(Heard::Ended(r)) => *r,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_new_day_is_read_on_in_its_own_file() {
        let folder = std::env::temp_dir().join(format!("padloom-days-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write("app-2026-12-30.log", "one\ntw");
        write("overlayed-2026-12-31.log", "not this\n");
        let mut heard = Vec::new();
        let mut tail = Tail { file: others(&folder)[0].clone(), at: 0, rest: Vec::new() };
        let mut look = |heard: &mut Vec<String>| on(&mut tail, others(&folder).last().unwrap(), |l| heard.push(l.to_string()));
        look(&mut heard);
        write("app-2026-12-30.log", "one\ntwo\nthree\n");
        write("app-2026-12-31.log", "four\n");
        look(&mut heard);
        look(&mut heard);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(heard.iter().filter(|l| !l.is_empty()).collect::<Vec<_>>(), ["one", "two", "three", "four"]);
    }

    #[test]
    fn who_came_together_is_read_from_the_other_file() {
        let said = |when: &str, all: &str| groups(&format!("[2026-12-31 {when}] [info] [SiegeStateManager] Overlay profiles fetched {{\"squads\":{all},\"encounters\":{{\"x\":{{}}}}}}"));
        let all = said("00:53:01.135", r#"[["AB-1","ab-2"],["cd-3","cd-4","cd-5"]]"#).unwrap();
        assert_eq!(all, ("2026-12-31 00:53:01.135".to_string(), vec![vec!["ab-1".to_string(), "ab-2".into()], vec!["cd-3".into(), "cd-4".into(), "cd-5".into()]]));
        assert_eq!(said("00:53:01.135", "[]").unwrap().1, Vec::<Vec<String>>::new());
        for other in ["", "[2026-12-31 00:53:01.135] [info] Overlay profiles fetched", "Overlay profiles fetched {\"squads\":[[\"ab", "Overlay profiles fetched {\"squads\":7}"] {
            assert!(groups(other).is_none(), "{other}");
        }
        // It is only of the match that had begun when it was written.
        let mut m = Match::default();
        m.came(said("00:52:00.000", r#"[["n","b"]]"#).unwrap());
        let starts = |when: &str, id: &str| format!("[2026-12-31 {when}] [info] {}", line("match_started", 0, json!({"matchId": id, "map": {"name": {"value": "COASTLINE"}}})));
        let joins = line("player_joined", 1, json!({"playerId": 11, "username": "Nordwind", "profileId": "N", "team": 0, "isLocalPlayer": true}));
        let came = |m: &mut Match| m.table.news().unwrap().seats[0].came;
        m.take(&starts("00:53:00.400", "one"));
        m.take(&joins);
        assert_eq!(came(&mut m), None);
        m.came(said("00:52:59.000", r#"[["n","b"]]"#).unwrap());
        assert!(m.table.news().is_none());
        m.came(said("00:53:01.135", r#"[["x","y"],["n","b"]]"#).unwrap());
        assert_eq!(came(&mut m), Some(2));
        m.take(&starts("01:20:00.000", "two"));
        m.take(&joins);
        m.came(said("00:53:01.135", r#"[["x","y"],["n","b"]]"#).unwrap());
        assert_eq!(came(&mut m), None);
    }

    #[test]
    fn a_shot_names_the_gun_it_came_from() {
        // By its number, whatever the log says was carried: it can list somebody else's guns.
        assert_eq!(fired(238373619894, ["R4-C", "5.7 USG"]), Some("R4-C"));
        assert_eq!(fired(437464101700, ["F2", "LFP586"]), Some("XK23"));
        // Two guns with one number.
        assert_eq!(fired(238373619892, ["SPAS-15", "LUISON"]), Some("LUISON"));
        assert_eq!(fired(238373619892, ["PARA-308", "PRB92"]), Some("PRB92"));
        // A number not seen yet: the one left over, if there is only one.
        assert_eq!(fired(1, ["M590A1", "P226 MK 25"]), Some("P226 MK 25"));
        assert_eq!(fired(1, ["BALLISTIC SHIELD", "P226 MK 25"]), Some("P226 MK 25"));
        assert_eq!(fired(1, ["SR-25", "GONNE-6"]), Some("SR-25"));
        for unsure in [["SR-25", "SDP 9mm"], ["R4-C", "5.7 USG"], ["", ""]] {
            assert_eq!(fired(1, unsure), None, "{unsure:?}");
        }
        // Every gun with a number has its picture, and no number is there twice.
        assert!(GUNS.windows(2).all(|g| g[0].0 < g[1].0));
        for (_, gun) in GUNS {
            assert!(crate::gun_art::art(gun).is_some_and(|a| crate::gun_art::art(&calm(gun)) == Some(a)), "{gun} has no picture");
        }
    }

    #[test]
    fn a_dropped_defuser_is_known_until_somebody_has_it_and_only_ones_own() {
        let mut m = begun();
        let mut tell = |kind: &str, when: i64, c: Value| {
            m.take(&line(kind, when, c));
            m.dropped
        };
        // Whoever carries it is told of just before the round gets going.
        assert_eq!(tell("defuser_picked_up", 99_000, json!({"playerId": 12, "initial": true})), None);
        assert_eq!(tell("phase_changed", 100_000, json!({"phase": "action"})), None);
        assert_eq!(tell("defuser_dropped", 120_000, json!({"playerId": 12})), Some(120_000));
        assert_eq!(tell("defuser_picked_up", 122_000, json!({"playerId": 11, "initial": false})), None);
        assert_eq!(tell("defuser_dropped", 130_000, json!({"playerId": 11})), Some(130_000));
        assert_eq!(tell("defuser_picked_up", 131_000, json!({"playerId": 12, "initial": false})), None);
        assert_eq!(tell("defuser_planted", 140_000, json!({"playerId": 12})), None);
        // It lay there as the round ended: the next one begins without it.
        assert_eq!(tell("phase_changed", 200_000, json!({"phase": "action"})), None);
        assert_eq!(tell("defuser_dropped", 210_000, json!({"playerId": 11})), Some(210_000));
        assert_eq!(tell("phase_changed", 300_000, json!({"phase": "prep"})), None);
        // The opponents' is nothing the game would tell, and neither is somebody's unheard of.
        assert_eq!(tell("defuser_dropped", 310_000, json!({"playerId": 21})), None);
        assert_eq!(tell("defuser_dropped", 311_000, json!({"playerId": 99})), None);
    }

    #[test]
    fn a_round_is_put_together_from_the_log() {
        let mut m = begun();
        assert_eq!(m.take(&line("phase_changed", 10_000, json!({"phase": "planning"}))), None);
        assert_eq!(m.take(&line("phase_changed", 40_000, json!({"phase": "prep"}))), Some(Heard::Next));
        assert_eq!(m.take(&line("phase_changed", 100_000, json!({"phase": "action"}))), Some(Heard::Next));
        m.take(&line("player_died", 131_000, json!({"playerId": 21, "instigatorPlayerId": 11, "headshot": true})));
        // The assist comes a moment later; told again, or to the one who made the kill, it is none.
        for id in [12, 12, 11] {
            m.take(&line("player_assists_changed", 131_400, json!({"playerId": id, "assists": 1})));
        }
        m.take(&line("defuser_planted", 140_000, json!({"playerId": 11})));
        m.take(&line("player_downed", 146_500, json!({"playerId": 12, "instigatorPlayerId": 22})));
        for (when, state) in [(146_500, "downed"), (152_000, "low_health"), (153_000, "normal")] {
            m.take(&line("player_life_state_changed", when, json!({"playerId": 12, "lifeState": state})));
        }
        assert!(!m.dead && m.phase == Phase::Action);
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
        let hits: Vec<_> = r.hits.iter().map(|h| (h.by.unwrap(), h.of, h.lost, h.left, h.zone, h.clock.unwrap())).collect();
        // Three minutes from when the round gets going, and three quarters of one after a plant.
        assert_eq!(hits, [
            (0, 2, 40, 80, Some(Zone::LeftForearm), 149_500),
            (0, 2, 80, 0, Some(Zone::Neck), 149_000),
            (2, 0, 15, 95, None, 145_000),
            (3, 0, 60, 35, None, 40_000),
            (1, 0, 5, 30, Some(Zone::RightFoot), 39_000),
        ]);
        let h = &r.hits[1];
        assert_eq!((h.far, h.higher, h.rooms.clone(), h.floors.clone(), h.how), (Some(5.0), Some(4.0), ["West Hall".to_string(), "Study".to_string()], ["1F".to_string(), "2F".to_string()], How::Shot));
        assert_eq!(r.hits.iter().map(|h| h.with.as_str()).collect::<Vec<_>>()[2..], ["Remote Gas Grenade", "Impact Grenade", "Melee"]);
        assert!(!r.hits[0].with.is_empty() && r.hits[2].gadget() && !r.hits[4].gadget());
        assert_eq!(r.kills, [Kill { by: Some(0), of: 2, headshot: true, when: 31_000, clock: Some(149_000), assists: vec![1] }]);
        assert_eq!(r.converted(), Some(100));
        assert_eq!((r.attack, r.won, r.why, r.long, r.map.as_str()), (Some(true), Some(true), Some(Why::Goal), Some(100_000), "Coastline"));
        assert_eq!((r.planted, r.disabled), (Some(Did { by: Some(0), of: None, when: 40_000, clock: Some(45_000) }), None));
        assert_eq!((r.players[0].left, r.players[2].left), (Some(30), None));
        // Knocked down by one, picked up again, and the time it happened.
        assert_eq!(r.downs, [Did { by: Some(3), of: Some(1), when: 46_500, clock: Some(38_500) }]);
        assert_eq!(r.ups, [Did { by: None, of: Some(1), when: 52_000, clock: Some(33_000) }]);

        // The next round knows nothing of this one's deaths, nor of its plant.
        m.take(&line("phase_changed", 240_000, json!({"phase": "prep"})));
        m.take(&line("phase_changed", 285_000, json!({"phase": "action"})));
        let next = ended(&mut m, 5, vec![hit(22, 12, [10, 100], "bullet", "left_calf", 286_000)]);
        assert_eq!((next.number, next.kills.len(), next.hits[0].clock), (5, 0, Some(179_000)));
        // A death the log left out is known by the hit that left nothing.
        m.take(&line("phase_changed", 300_000, json!({"phase": "action"})));
        let quiet = ended(&mut m, 6, vec![hit(11, 22, [125, 0], "bullet", "head", 310_000)]);
        assert_eq!(quiet.kills, [Kill { by: Some(0), of: 3, headshot: true, when: 10_000, clock: Some(170_000), assists: vec![] }]);
        // A fall has nobody behind it, and is a death all the same.
        m.take(&line("phase_changed", 400_000, json!({"phase": "action"})));
        m.take(&line("player_died", 420_000, json!({"playerId": 22, "headshot": false})));
        let fell = ended(&mut m, 7, vec![]);
        assert_eq!(fell.kills, [Kill { by: None, of: 3, headshot: false, when: 20_000, clock: Some(160_000), assists: vec![] }]);
        // Nor the next match of this one's players.
        m.take(&line("match_started", 900_000, json!({"matchId": "another"})));
        assert_eq!(m.take(&line("round_ended", 990_000, json!({"roundData": {"index": 0}, "players": [], "damageEvents": []}))), None);
    }

    #[test]
    fn somebody_who_came_back_to_the_round_is_one_player() {
        let mut m = begun();
        let mut join = |id: u64, name: &str, team: u64, profile: &str| {
            m.take(&line("player_joined", 2, json!({"playerId": id, "username": name, "team": team, "profileId": profile, "isLocalPlayer": id == 11})));
        };
        // Rook1 was 31 before they lost their connection. The other two have no profile to tell.
        join(31, "Rook1", 1, "PROFILE-A");
        join(21, "Rook1", 1, "profile-a");
        join(12, "Birch", 0, "");
        join(22, "Pawn2", 1, "");
        m.take(&line("phase_changed", 100_000, json!({"phase": "action"})));
        let r = ended(&mut m, 0, vec![hit(11, 31, [40, 60], "bullet", "torso", 110_000), hit(31, 11, [10, 90], "bullet", "torso", 111_000), hit(11, 21, [60, 0], "bullet", "head", 180_000)]);
        assert_eq!(r.players.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Nordwind", "Birch", "Rook1", "Pawn2"]);
        let fights = r.fights();
        assert_eq!(fights.iter().map(|f| (f.b, f.out.lost, f.into.lost)).collect::<Vec<_>>(), [(2, 100, 10)]);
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
