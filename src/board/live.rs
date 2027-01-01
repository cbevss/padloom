//! The match as it is being played, from the log another program on this PC keeps (`hitlog`):
//! who is in it, what they have done so far, and the bans as they are made.

use super::{Ban, Game, Line, Now, Past, Place, Seat, Stage};
use crate::fights::calm;
use serde_json::Value;

/// The things listened for here.
pub const KINDS: [&str; 19] = [
    "match_started",
    "map_changed",
    "player_joined",
    "player_left",
    "player_side_changed",
    "player_stats_changed",
    "player_kills_changed",
    "player_deaths_changed",
    "player_assists_changed",
    "player_ping_updated",
    "player_life_state_changed",
    "player_operator_changed",
    "operator_ban_voting_started",
    "operator_banned",
    "operator_ban_cleared",
    "phase_changed",
    "round_ended",
    "match_ended",
    "player_died",
];

/// Somebody at the table, by the number they go by in the log.
#[derive(Default, Clone)]
struct Guest {
    key: u64,
    seat: Seat,
    attacker: Option<bool>,
    /// Their sums when the round began.
    before: [u32; 4],
    /// Their operator was just taken back, and which it was.
    cleared: Option<String>,
    /// The operator they chose, where that isn't for everybody to know yet.
    chosen: Option<String>,
    /// They lost their connection, and may still be back.
    dropped: bool,
}

impl Guest {
    /// There is a sign of them.
    fn here(&mut self) {
        self.cleared = None;
        if std::mem::take(&mut self.dropped) {
            (self.seat.gone, self.seat.quit, self.seat.part) = (false, false, None);
        }
    }

    /// They are out of the match.
    fn leave(&mut self, stage: Stage, round: u32) {
        if !self.seat.gone {
            (self.seat.gone, self.seat.ping) = (true, None);
            self.seat.quit = matches!(stage, Stage::Planning | Stage::Playing);
            self.seat.part = (stage == Stage::Playing).then_some(round);
        }
    }
}

/// Follows the match, one thing after another.
#[derive(Default)]
pub struct Table {
    now: Now,
    there: Vec<Guest>,
    /// The bans by whose vote it was, which says nothing about the side they are on.
    bans: Vec<(u64, Place)>,
    /// Who died this round, and by whom.
    deaths: Vec<(u64, u64)>,
    /// A round is being played, or just was: before the first one everybody counts as dead.
    fought: bool,
    /// The match is being closed, and everybody goes.
    closing: bool,
    /// The rounds that ended since they were last asked for.
    ended: Vec<Past>,
    /// Who came to this match together, by their profiles, once that is known.
    came: Option<Vec<Vec<String>>>,
    news: bool,
}

fn word(v: &Value) -> String {
    calm(v["value"].as_str().unwrap_or(""))
}

fn number(v: &Value) -> u32 {
    v.as_u64().unwrap_or(0) as u32
}

fn sums(v: &Value) -> [u32; 4] {
    ["score", "kills", "deaths", "assists"].map(|k| number(&v[k]))
}

/// What a match is played by. Only one without rounds says so.
fn game(c: &Value) -> Game {
    let mode = c["gameMode"].as_str().unwrap_or("").to_lowercase();
    match c["isRoundBased"] == false {
        _ if mode.contains("free for all") || mode.contains("free-for-all") => Game::Alone,
        true => Game::Teams,
        false => Game::Rounds,
    }
}

/// Which team attacks in a round, and which won it, as the log lists its rounds: 2 is a round
/// lost, and what is above it are the ways to win one. With both above it nobody won: the match
/// was called off.
fn known(r: &Value) -> (Option<usize>, Option<usize>) {
    let teams = [&r["team0"], &r["team1"]];
    let won = teams.map(|t| t["state"].as_u64().is_some_and(|s| s > 2));
    (teams.iter().position(|t| t["role"] == "attacker"), won.iter().position(|w| *w).filter(|_| won != [true, true]))
}

impl Table {
    /// How the match stands, if that changed since it was last asked for.
    pub fn news(&mut self) -> Option<Now> {
        (std::mem::take(&mut self.news) && !self.now.id.is_empty()).then(|| self.standing())
    }

    /// The rounds that ended since.
    pub fn ended(&mut self) -> Vec<Past> {
        std::mem::take(&mut self.ended)
    }

    /// The damage report of a round that just ended, which has every hit of it.
    pub fn tell(&mut self, r: &crate::fights::Report) {
        self.ended.iter_mut().for_each(|p| p.tell(r));
    }

    /// Told who came to this match together: everybody who didn't come alone, in groups.
    pub fn groups(&mut self, came: Vec<Vec<String>>) {
        if self.came.as_ref() != Some(&came) {
            (self.came, self.news) = (Some(came), true);
        }
    }

    /// The number of the group somebody came in, and 0 for alone.
    fn with(&self, id: &str) -> Option<usize> {
        self.came.as_ref().map(|all| all.iter().position(|g| g.iter().any(|p| p == id)).map_or(0, |n| n + 1))
    }

    fn standing(&self) -> Now {
        // Whoever died stays dead while the round's end is shown, until the next one is planned.
        let playing = self.fought && matches!(self.now.stage, Stage::Playing | Stage::Between);
        let seats = self.there.iter().map(|p| Seat { dead: p.seat.dead && playing, came: self.with(&p.seat.id), ..p.seat.clone() }).collect();
        Now { seats, bans: self.bans.iter().map(|b| b.1.clone()).collect(), ..self.now.clone() }
    }

    fn who(&mut self, c: &Value) -> Option<&mut Guest> {
        let key = c["playerId"].as_u64()?;
        self.there.iter_mut().find(|p| p.key == key)
    }

    /// Where somebody comes back after they died, they may do so with another operator, and the log
    /// tells of it as they choose. Opponents show with theirs once they are there with it, and in
    /// a free for all that is everybody: half of them are only down as your team.
    fn reveal(&mut self) {
        if self.now.game == Game::Rounds || self.now.stage != Stage::Playing {
            return;
        }
        for p in self.there.iter_mut().filter(|p| !p.seat.dead) {
            if let Some(o) = p.chosen.take() {
                p.seat.operator = o;
            }
            if !p.seat.operator.is_empty() && !p.seat.had.contains(&p.seat.operator) {
                p.seat.had.push(p.seat.operator.clone());
            }
        }
    }

    /// Whether an operator somebody chooses isn't for everybody to see yet.
    fn secret(&self, of: &Seat) -> bool {
        match self.now.game {
            Game::Rounds => false,
            Game::Alone => !of.you,
            Game::Teams => self.there.iter().any(|p| p.seat.you && p.seat.team != of.team),
        }
    }

    /// The team that attacks by what is said of the players themselves.
    fn attacking(&self) -> Option<usize> {
        if self.now.game != Game::Rounds {
            return None;
        }
        let said: i32 = self.there.iter().filter(|p| !p.seat.gone).filter_map(|p| Some(if p.attacker? == (p.seat.team == 0) { 1 } else { -1 })).sum();
        (said != 0).then_some((said < 0) as usize)
    }

    /// Who lost their connection. The log only says that they left once the game gives up on them,
    /// which can be at the end of the match; but at once their operator is taken back, while the
    /// others keep theirs. Between two rounds everybody's is.
    fn drops(&mut self) {
        // Where they come back another operator may be chosen any time.
        if self.now.game != Game::Rounds {
            return;
        }
        let there = self.there.iter().filter(|p| !p.seat.gone).count();
        let cleared = self.there.iter().filter(|p| !p.seat.gone && p.cleared.is_some()).count();
        let (stage, round) = (self.now.stage, self.now.round);
        for p in &mut self.there {
            let Some(operator) = p.cleared.take() else { continue };
            if !p.seat.gone && !self.closing && there - cleared > cleared {
                p.leave(stage, round);
                (p.dropped, p.seat.operator) = (true, operator);
            }
        }
    }

    /// Takes in one thing the log tells of.
    pub fn take(&mut self, kind: &str, c: &Value) -> Option<()> {
        match kind {
            "match_started" => {
                let rounds = c["rounds"].as_array().map_or(&[][..], |r| r);
                // Overtime is played a round at a time, and nobody knows its sides beforehand.
                let size = |r: &Value| number(&r["segmentSize"]);
                let first = rounds.first().map_or(0, size);
                let regular = if first > 1 { rounds.iter().filter(|r| size(r) == first).count() } else { rounds.iter().filter(|r| known(r).0.is_some()).count() };
                let now = Now {
                    id: c["matchId"].as_str()?.to_string(),
                    map: word(&c["map"]["name"]),
                    kind: word(&c["gameType"]).replace("/duo", "/Duo"),
                    mode: calm(c["gameMode"].as_str().unwrap_or("")),
                    game: game(c),
                    rounds: [regular as u32, (rounds.len() - regular) as u32],
                    plan: rounds.iter().map(known).collect(),
                    round: number(&c["currentRoundIndex"]),
                    ..Default::default()
                };
                *self = Table { now, ended: std::mem::take(&mut self.ended), ..Default::default() };
            }
            "map_changed" => self.now.map = word(&c["map"]["name"]),
            "player_joined" => {
                let (key, id) = (c["playerId"].as_u64()?, c["profileId"].as_str().unwrap_or("").to_lowercase());
                let sums = sums(&c["matchStats"]);
                let alone = self.now.game == Game::Alone;
                let seat = Seat {
                    name: c["username"].as_str().unwrap_or("").to_string(),
                    team: number(&c["team"]).min(1) as usize,
                    you: c["isLocalPlayer"] == true,
                    hidden: c["isPrivacyUsername"] == true,
                    party: c["isSquadMember"].as_bool().map(|p| p && (alone || c["isEnemy"] != true)),
                    sums,
                    ping: c["ping"].as_u64().map(|p| p as u32).filter(|p| *p > 0),
                    mark: number(&c["pingId"]),
                    dead: c["lifeState"] == "dead",
                    ..Default::default()
                };
                // Somebody who left and came back has a new number.
                self.there.retain(|p| p.key != key && (id.is_empty() || p.seat.id != id));
                self.there.push(Guest { key, attacker: side(c), before: sums, seat: Seat { id, ..seat }, ..Default::default() });
            }
            "player_left" => {
                // Once the match is being closed nobody leaves it early.
                let (stage, round) = (if self.closing { Stage::Over } else { self.now.stage }, self.now.round);
                let p = self.who(c)?;
                p.leave(stage, round);
                p.dropped = false;
            }
            "player_side_changed" => self.who(c)?.attacker = side(c),
            "player_stats_changed" => self.who(c)?.seat.sums = sums(&c["matchStats"]),
            "player_kills_changed" => self.who(c)?.seat.sums[1] = c["kills"].as_u64()? as u32,
            "player_deaths_changed" => self.who(c)?.seat.sums[2] = c["deaths"].as_u64()? as u32,
            "player_assists_changed" => self.who(c)?.seat.sums[3] = c["assists"].as_u64()? as u32,
            "player_ping_updated" => {
                let p = self.who(c)?;
                p.seat.ping = Some(number(&c["ping"])).filter(|p| *p > 0);
                if p.seat.ping.is_some() {
                    p.here();
                }
                // This comes every few seconds: by now all of those whose operator goes have been told of.
                self.drops();
            }
            // Where they come back, they are down until they have.
            "player_life_state_changed" => {
                self.who(c)?.seat.dead = c["lifeState"] == "dead" || c["lifeState"] == "respawning";
                self.reveal();
            }
            // Of the other side it is told only once the game itself has shown who they are.
            "player_operator_changed" => {
                let seat = self.who(c)?.seat.clone();
                let secret = self.secret(&seat);
                let p = self.who(c)?;
                let operator = c["operatorName"]["value"].as_str().unwrap_or("").to_string();
                if secret {
                    p.chosen = Some(operator);
                } else {
                    let was = std::mem::replace(&mut p.seat.operator, operator);
                    if p.seat.operator.is_empty() { p.cleared = p.cleared.take().or(Some(was)) } else { p.here() }
                }
                self.reveal();
            }
            "player_died" => {
                self.deaths.push((c["playerId"].as_u64()?, c["instigatorPlayerId"].as_u64().unwrap_or(u64::MAX)));
                return None;
            }
            "operator_ban_voting_started" | "operator_banned" | "operator_ban_cleared" => {
                let (team, place) = (c["team"].as_u64()?, number(&c["index"]));
                let operator = c["operatorName"]["value"].as_str().filter(|o| !o.is_empty()).map(String::from);
                self.bans.retain(|b| (b.0, b.1.place) != (team, place));
                // A vote that ended with nobody banned leaves its place empty.
                if let Some(attacker) = side(c).filter(|_| operator.is_some() || kind == "operator_ban_voting_started") {
                    self.bans.push((team, Place { attacker, place, operator, by: Some(team as usize).filter(|t| *t < 2) }));
                }
            }
            "phase_changed" => {
                self.closing = c["phase"] == "invalid";
                let stage = match c["phase"].as_str()? {
                    "intro" | "planning" => Stage::Planning,
                    "prep" | "action" => Stage::Playing,
                    // Without rounds that is all of it.
                    "results" if self.now.game != Game::Rounds => Stage::Over,
                    "results" => Stage::Between,
                    _ => return None,
                };
                if !matches!(stage, Stage::Between | Stage::Over) {
                    self.fought = stage == Stage::Playing;
                    // A round that ended has made way for the next one.
                    if self.now.plan.get(self.now.round as usize).is_some_and(|p| p.1.is_some()) && stage != self.now.stage && self.now.stage != Stage::Playing {
                        self.now.round += 1;
                    }
                    if stage == Stage::Planning {
                        self.deaths.clear();
                        // Nobody has picked yet, whatever they had in the round before.
                        if self.now.stage == Stage::Between {
                            self.there.iter_mut().for_each(|p| p.seat.operator.clear());
                        }
                    }
                    let attack = self.attacking();
                    let round = self.now.round as usize;
                    if let (Some(plan), Some(a)) = (self.now.plan.get_mut(round), attack) {
                        plan.0 = Some(a);
                    }
                }
                self.now.stage = stage;
                self.reveal();
            }
            "round_ended" => self.round_over(c)?,
            "match_ended" => self.now.stage = Stage::Over,
            _ => return None,
        }
        self.news = true;
        Some(())
    }

    fn round_over(&mut self, c: &Value) -> Option<()> {
        let deaths = std::mem::take(&mut self.deaths);
        let round = &c["roundData"];
        let number = round["index"].as_u64()? as u32;
        let (attack, won) = known(round);
        let attack = attack.or_else(|| self.attacking());
        self.now.round = number;
        while self.now.plan.len() <= number as usize {
            self.now.plan.push((None, None));
        }
        self.now.plan[number as usize] = (attack, won);
        let listed = c["players"].as_array().map_or(&[][..], |p| p);
        let hits = c["damageEvents"].as_array().map_or(&[][..], |h| h);
        let team = |key: u64| self.there.iter().find(|p| p.key == key).map(|p| p.seat.team);
        let foes = |a: u64, b: u64| matches!((team(a), team(b)), (Some(a), Some(b)) if a != b);
        let first = deaths.iter().find(|d| foes(d.0, d.1));
        let lines = self
            .there
            .iter()
            .filter(|p| !p.seat.gone || p.seat.part == Some(number))
            .map(|p| {
                let played = listed.iter().find(|l| l["playerId"].as_u64() == Some(p.key));
                let dealt = hits.iter().filter(|h| h["instigatorPlayerId"].as_u64() == Some(p.key) && h["receiverPlayerId"].as_u64().is_some_and(|of| foes(p.key, of)));
                let died = deaths.iter().any(|d| d.0 == p.key);
                Line {
                    id: p.seat.id.clone(),
                    name: p.seat.name.clone(),
                    hidden: p.seat.hidden,
                    party: p.seat.party,
                    came: self.with(&p.seat.id),
                    team: p.seat.team,
                    you: p.seat.you,
                    // Once the round is over the game shows everybody who was who.
                    operator: played.and_then(|l| l["operatorName"]["value"].as_str()).unwrap_or(&p.seat.operator).to_string(),
                    sums: p.seat.sums,
                    kills: p.seat.sums[1].saturating_sub(p.before[1]),
                    assists: p.seat.sums[3].saturating_sub(p.before[3]),
                    dealt: dealt.map(|h| self::number(&h["damageAmount"])).sum(),
                    died: died || played.is_some_and(|l| l["finalLifeState"] == "dead"),
                    opened: first.is_some_and(|d| d.1 == p.key),
                    fell: first.is_some_and(|d| d.0 == p.key),
                    clutch: won == Some(p.seat.team) && self.alone(p.key, &deaths),
                    ..Default::default()
                }
            })
            .collect();
        // What is said of the bans in overtime is left from the half before: see `again`.
        let bans = if number < self.now.rounds[0] { self.bans.iter().map(|b| &b.1).filter_map(|b| Some(Ban { attacker: b.attacker, operator: b.operator.clone()?, by: b.by })).collect() } else { Vec::new() };
        self.ended.push(Past { id: self.now.id.clone(), number, map: self.now.map.clone(), kind: self.now.kind.clone(), mode: self.now.mode.clone(), rounds: self.now.rounds, score: None, won, attack, lines, bans, live: true, ..Default::default() });
        for p in &mut self.there {
            p.before = p.seat.sums;
        }
        Some(())
    }

    /// Whether somebody became the last of their team with anyone of the other still up.
    fn alone(&self, key: u64, deaths: &[(u64, u64)]) -> bool {
        let Some(team) = self.there.iter().find(|p| p.key == key).map(|p| p.seat.team) else { return false };
        let mut up: Vec<(u64, usize)> = self.there.iter().filter(|p| !p.seat.gone).map(|p| (p.key, p.seat.team)).collect();
        let last = |up: &[(u64, usize)]| up.iter().any(|u| u.0 == key) && up.iter().filter(|u| u.1 == team).count() == 1 && up.len() > 1;
        last(&up)
            || deaths.iter().any(|d| {
                up.retain(|u| u.0 != d.0);
                last(&up)
            })
    }
}

fn side(c: &Value) -> Option<bool> {
    match c["side"].as_str()? {
        "attacker" => Some(true),
        "defender" => Some(false),
        _ => None,
    }
}
