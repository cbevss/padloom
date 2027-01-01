//! What opens over the scoreboard: the operators somebody played in this match, and everything
//! there is of one player.

use super::columns::{Figure, figure, heading};
use super::page::{Act, Hand, Hot, View, lay, line, paper, place};
use super::{Game, Played, Row, known::Held};
use crate::lang::{meant, tr};
use crate::siege::cfg::{Col, HistorySort, Playlist};
use crate::siege::ink::{At, Face, set};
use crate::siege::kit::{self, Sheet as Drawn, mix, up};
use crate::siege::sign;

/// The operators of a player to be listed, attackers and defenders apart. Yours or the other
/// side's, a round nobody saw the operator of isn't among them.
pub fn played(v: &View, r: &Row) -> Vec<(bool, Vec<Played>)> {
    let b = &v.cfg.board;
    // Where there are no sides and no rounds it is all of them, as they were played.
    if !rounds(v) {
        return if r.played.is_empty() { Vec::new() } else { vec![(false, r.played.clone())] };
    }
    let mut parts = Vec::new();
    // What they are playing now comes first, if they defend that is defenders.
    let now = r.played.iter().find(|p| p.now).or(r.played.last()).and_then(|p| p.attack).unwrap_or(false);
    for attack in [now, !now] {
        if !(if attack { b.history_atk } else { b.history_def }) {
            continue;
        }
        let mut all: Vec<Played> = r.played.iter().filter(|p| p.attack.unwrap_or_else(|| attacks(&p.operator)) == attack).cloned().collect();
        for p in &mut all {
            p.rounds += (p.now && b.history_live) as u32;
        }
        all.retain(|p| p.rounds > 0);
        match b.history_sort {
            HistorySort::Most => all.sort_by_key(|p| std::cmp::Reverse(p.rounds)),
            HistorySort::Order => {}
            HistorySort::Name => all.sort_by(|a, b| a.operator.cmp(&b.operator)),
        }
        if !all.is_empty() {
            parts.push((attack, all));
        }
    }
    parts
}

/// Whether the match has rounds to tell of.
pub fn rounds(v: &View) -> bool {
    v.sheet.is_none_or(|s| s.game == Game::Rounds)
}

/// Whether an operator is an attacker, where the round didn't say who attacked.
fn attacks(operator: &str) -> bool {
    super::known::attacks(&kit::slug(operator)).unwrap_or(false)
}

pub fn times(rounds: u32) -> String {
    if rounds == 1 { tr("1 round").to_string() } else { crate::tf!("{} rounds", rounds) }
}

/// The list that opens at a player's picture.
pub fn history(v: &View, key: u64, scale: f32) -> Option<Drawn<Hot>> {
    let (_, r) = v.row(key)?;
    let parts = played(v, r);
    let scale = scale * v.cfg.board.history_scale;
    let line_high = 25.0;
    let high = if parts.is_empty() { 40.0 } else { 9.0 + parts.iter().map(|p| 25.0 + line_high * p.1.len() as f32 + 4.0).sum::<f32>() + 3.0 };
    let ruler = v.pal.ink(1.0, 1.0, scale);
    let none = tr("No recorded operators this match.");
    let sides = rounds(v);
    let many = |p: &Played| if sides { times(p.rounds) } else { String::new() };
    let (name, count) = (set(Face::Strong, 14.0, v.pal.text), set(Face::Plain, 13.0, v.pal.soft));
    let wide = parts.iter().flat_map(|p| &p.1).map(|p| 12.0 + 32.0 + ruler.wide(name, &kit::calm(&p.operator)) + 26.0 + ruler.wide(count, &many(p)) + 12.0 + if p.now { 12.0 } else { 0.0 }).fold(if parts.is_empty() { ruler.wide(count, none) + 26.0 } else { 210.0 }, f32::max);
    let edge = 10.0;
    let mut c = paper(v.pal, wide, high, edge, scale);
    let at = [0.0, 0.0, wide, high];
    ground(&mut c, v, at);
    if parts.is_empty() {
        c.words(count, none, wide / 2.0, line(20.0, 13.0), At::Middle, wide - 12.0);
        return Some(Drawn::of(c, at, Vec::new()));
    }
    let mut y = 9.0;
    for (n, (attack, all)) in parts.iter().enumerate() {
        if n > 0 {
            c.rect([12.0, y - 3.0, wide - 24.0, 1.0], 0.0, v.pal.hair);
        }
        let head = if !sides { tr("Played here") } else if *attack { tr("Attack this match") } else { tr("Defense this match") };
        c.words(set(Face::Strong, 11.0, v.pal.soft).apart(0.3), &up(head), 12.0, line(y + 10.0, 11.0), At::Left, wide - 24.0);
        y += 25.0;
        for p in all {
            let m = y + line_high / 2.0 - 1.0;
            kit::operator(&mut c, v.pal, &p.operator, 12.0, m - 11.0, 22.0);
            let long = c.words(name, &kit::calm(&p.operator), 44.0, line(m, 14.0), At::Left, wide - 120.0);
            if p.now && v.cfg.board.history_mark {
                c.dot(44.0 + long + 9.0, m, 2.6, v.pal.accent);
            }
            if v.cfg.board.history_counts {
                c.words(count, &many(p), wide - 12.0, line(m, 13.0), At::Right, 90.0);
            }
            y += line_high;
        }
        y += 4.0;
    }
    Some(Drawn::of(c, at, Vec::new()))
}

fn ground(c: &mut crate::siege::ink::Ink, v: &View, at: [f32; 4]) {
    let round = v.pal.round.min(7.0);
    if v.pal.shadow {
        c.shade(at, round, 9.0, 0.42);
    }
    c.clear(at, round);
    c.tint(at, round, [0x1A, 0x1B, 0x1E], v.pal.beside.max(0.97));
    c.frame(at, round, 1.0, [0x43, 0x44, 0x4A], v.pal.border.max(0.6));
}

pub const WIDE: f32 = 656.0;
const HIGH: f32 = 374.0;
/// How much of that is for the rounds.
const ROUNDS: f32 = 41.0;
/// How many seasons back there is room for.
const SEASONS: usize = 9;

/// The seasons shown on the details, the newest first.
pub fn seasons(r: &Row) -> &[Held] {
    r.career.as_ref().map_or(&[], |c| &c.seasons[..c.seasons.len().min(SEASONS)])
}

/// What can be done about a player here.
pub fn acts(v: &View, r: &Row, team: usize) -> Vec<(Act, &'static str)> {
    let hit = v.sheet.map_or((false, false), |s| crate::fights::has(&s.id, &r.id));
    [
        (Act::Copy, tr("Copy name"), !v.name(r, team).is_empty()),
        (Act::Damage, tr("Damage"), hit.0),
        (Act::Fights, tr("Fights with you"), hit.1 && !r.you),
    ]
    .into_iter()
    .filter(|a| a.2)
    .map(|a| (a.0, a.1))
    .collect()
}

/// Everything there is of a player: who they are, how they do, what they did here, and what
/// went on between them and you.
pub fn draw(v: &View, key: u64, pinned: bool, scale: f32) -> Option<Drawn<Hot>> {
    let (team, r) = v.row(key)?;
    let (cfg, pal) = (v.cfg, v.pal);
    let by_round = rounds(v);
    let less = if by_round { 0.0 } else { ROUNDS };
    let at = [0.0, 0.0, WIDE, HIGH - less];
    let mut k = Hand::new(v, paper(pal, WIDE, HIGH - less, 14.0, scale));
    ground(&mut k.c, v, at);
    k.hot(at, Hot::Card);
    let (text, muted, quiet) = (k.t.text, k.t.muted, k.t.quiet);
    let (plain, strong) = (|size: f32, c| set(Face::Plain, size, c), |size: f32, c| set(Face::Strong, size, c));
    // ---- who ----
    k.picture(r, 40.0, 38.0, 46.0);
    let signed = v.signed(r);
    let name = v.name(r, team);
    let x = 76.0;
    let wide = k.say(strong(18.0, text), &name, x, 28.0, At::Left, 330.0);
    let mut after = x + wide;
    if signed {
        let [l, t, w, h] = sign::draw(&mut k.c, &cfg.presence, 18.0, [after, 28.0]);
        k.hot([l - 2.0, t - 3.0, w + 4.0, h + 6.0], Hot::Sign(key));
        after += sign::wide(&cfg.presence, 18.0);
    }
    if r.reversed.shows() {
        k.reversed(key, 18.0, [after, 28.0]);
        after += super::page::REVERSED * 18.0;
    }
    if r.gone {
        kit::unplugged(&mut k.c, after + 25.0, 28.0, 24.0, muted);
    } else if !r.operator.is_empty() && cfg.board.ops {
        kit::operator(&mut k.c, pal, &r.operator, after + 14.0, 17.0, 22.0);
        k.say(plain(13.5, muted), &kit::calm(&r.operator), after + 41.0, 28.0, At::Left, 130.0);
    }
    let career = r.career.as_ref().filter(|_| !v.kept(|h| h.stats));
    let mut facts: Vec<String> = Vec::new();
    if let Some(c) = career.filter(|c| c.level > 0) {
        facts.push(crate::tf!("Level {}", c.level));
    }
    facts.push(if r.you { meant("You", "You, the player") } else if team == 0 { tr("Your team") } else { tr("Opponent") }.to_string());
    if r.gone {
        facts.push(tr("Left the match").into());
    }
    if r.met.matches() > 0 && !v.kept(|h| h.met) {
        facts.push(super::page::met(&r.met));
    }
    k.say(plain(13.0, muted), &facts.join(", "), x, 50.0, At::Left, 500.0);
    for (what, x, on) in [(Hot::Pin, WIDE - 56.0, cfg.touch.pin), (Hot::Shut, WIDE - 26.0, true)] {
        if !on {
            continue;
        }
        if k.over(what) {
            k.c.rect([x - 12.0, 14.0, 24.0, 24.0], 4.0, k.t.button_over);
        }
        let colour = if what == Hot::Pin && pinned { pal.accent } else if k.over(what) { text } else { muted };
        if what == Hot::Pin { kit::pin(&mut k.c, x, 26.0, colour, pinned) } else { kit::cross(&mut k.c, x, 26.0, 4.2, colour) }
        k.hot([x - 14.0, 12.0, 28.0, 28.0], what);
    }
    // ---- three columns: ranks, the season, this match ----
    let hair = k.t.hair;
    k.c.rect([16.0, 74.0, WIDE - 32.0, 1.0], 0.0, hair);
    let head = strong(11.5, quiet);
    let columns = [16.0, 246.0, 452.0];
    let season = if v.playlist == Playlist::Match { tr("This season").to_string() } else { format!("{}, {}", tr("This season"), tr(Playlist::NAMES[v.playlist.place()])) };
    for (x, word) in columns.into_iter().zip([up(tr("Ranks")), up(&season), up(tr("This match"))]) {
        k.say(head, &word, x, 92.0, At::Left, 196.0);
    }
    for (n, what) in [Col::Flex, Col::Solo, Col::Max2, Col::Max3].into_iter().enumerate() {
        let y = 116.0 + 26.0 * n as f32;
        k.say(plain(13.0, muted), heading(what), columns[0], y, At::Left, 66.0);
        match figure(cfg, what, r) {
            Figure::Rank(h) => {
                k.rank(h.icon(), columns[0] + 84.0, y, 24.0);
                let points = if h.points > 0 { format!("  {}", thousands(h.points)) } else { String::new() };
                k.say(strong(13.0, text), &format!("{}{points}", h.name), columns[0] + 101.0, y, At::Left, 116.0);
            }
            Figure::Unranked(_) => {
                k.say(plain(13.0, quiet), tr("Unranked"), columns[0] + 78.0, y, At::Left, 130.0);
            }
            _ => {
                k.say(plain(13.0, quiet), "–", columns[0] + 78.0, y, At::Left, 40.0);
            }
        }
        k.hot([columns[0] - 4.0, y - 13.0, 222.0, 26.0], Hot::Cell(key, what, 0));
    }
    let t = career.map(|c| c.season).filter(|t| t.matches > 0.0);
    let won = t.map_or("–".to_string(), |t| format!("{} / {}", t.wins, t.losses));
    let said = |what: Col| match figure(cfg, what, r) {
        Figure::Words(w) => w,
        _ => "–".into(),
    };
    let left = [(tr("Matches"), said(Col::Matches)), (tr("Won / lost"), won), (tr("Win rate"), said(Col::Wr)), (tr("KD"), said(Col::Kd)), (tr("Kills a match"), said(Col::Kpm)), (tr("Headshots"), said(Col::Hs))];
    let mut right = vec![(tr("K / D / A"), said(Col::Kda)), (tr("Damage a round"), said(Col::Dpr)), (tr("Entries"), said(Col::Entries)), (tr("Rounds survived"), said(Col::Srv)), (tr("1vX won"), said(Col::Clutch)), (tr("Headshots"), said(Col::PlayHs))];
    if !by_round {
        right = vec![(tr("K / D / A"), said(Col::Kda)), (tr("KD"), said(Col::PlayKd)), (tr("Score"), said(Col::Score))];
        if r.place > 0 {
            right.insert(0, (meant("Place", "Place in a free for all"), place(r.place)));
        }
    }
    for (x, wide, lines) in [(columns[1], 178.0, &left[..]), (columns[2], WIDE - 16.0 - columns[2], &right[..])] {
        for (n, (what, value)) in lines.iter().enumerate() {
            let y = 113.0 + 18.5 * n as f32;
            k.say(plain(13.0, muted), what, x, y, At::Left, wide - 60.0);
            k.say(strong(13.0, if value == "–" { quiet } else { text }), value, x + wide, y, At::Right, 100.0);
        }
    }
    // ---- operators and seasons ----
    k.c.rect([16.0, 224.0, WIDE - 32.0, 1.0], 0.0, hair);
    k.say(head, &up(tr("Seasons")), columns[0], 241.0, At::Left, 200.0);
    let past = if v.kept(|h| h.ranks) { &[][..] } else { seasons(r) };
    for (n, h) in past.iter().enumerate() {
        let x = columns[0] + 11.0 + 23.5 * n as f32;
        k.rank(h.icon(), x, 264.0, 23.0);
        k.hot([x - 11.5, 250.0, 23.0, 28.0], Hot::Season(n));
    }
    k.say(head, &up(tr("Plays most")), columns[1], 241.0, At::Left, 190.0);
    let mut x = columns[1];
    if let Some(c) = career {
        for (side, all) in c.liked.iter().enumerate() {
            for (n, o) in all.iter().enumerate() {
                kit::operator(&mut k.c, pal, &o.slug, x, 252.0, 25.0);
                k.hot([x - 1.0, 250.0, 27.0, 28.0], Hot::Liked(side, n));
                x += 28.0;
            }
            x += if all.is_empty() { 0.0 } else { 8.0 };
        }
    }
    if x == columns[1] {
        k.say(plain(13.0, quiet), "–", x, 264.0, At::Left, 40.0);
    }
    k.say(head, &up(tr("Played here")), columns[2], 241.0, At::Left, 190.0);
    let here = played(v, r).into_iter().flat_map(|p| p.1).collect::<Vec<_>>();
    for (n, p) in here.iter().take(7).enumerate() {
        let x = columns[2] + 27.0 * n as f32;
        kit::operator(&mut k.c, pal, &p.operator, x, 252.0, 25.0);
        k.hot([x - 1.0, 250.0, 27.0, 28.0], Hot::Played(n));
    }
    if here.is_empty() {
        k.say(plain(13.0, quiet), "–", columns[2], 264.0, At::Left, 40.0);
    }
    // ---- round by round ----
    if by_round {
        k.c.rect([16.0, 284.0, WIDE - 32.0, 1.0], 0.0, hair);
        k.say(head, &up(tr("Rounds")), columns[0], 303.0, At::Left, 64.0);
        for (n, e) in r.each.iter().take(15).enumerate() {
            let x = 84.0 + 24.0 * n as f32;
            let lit = k.over(Hot::Each(n));
            // How much was done in it is how bright it is; the line under it says they died.
            let ground = mix(if lit { k.t.button_over } else { k.t.button }, pal.deep[team], (e.kills as f32 * 0.4).min(1.0));
            k.c.rect([x, 293.0, 21.0, 20.0], 3.0, ground);
            k.say(strong(12.0, if e.kills > 0 { text } else { quiet }), &e.kills.to_string(), x + 10.5, 303.0, At::Middle, 20.0);
            if e.died {
                k.c.rect([x + 4.0, 310.0, 13.0, 1.5], 0.7, pal.team[1]);
            }
            k.hot([x - 1.5, 291.0, 24.0, 24.0], Hot::Each(n));
        }
        if r.each.is_empty() {
            k.say(plain(13.0, quiet), tr("Nothing yet"), 84.0, 303.0, At::Left, 200.0);
        }
        if !r.you && r.duel != [0; 4] {
            let [a, b, out, into] = r.duel;
            let said = if team == 0 { crate::tf!("Friendly fire: {} given, {} taken", out, into) } else { crate::tf!("You against them: {} – {} kills, {} – {} damage", a, b, out, into) };
            k.say(plain(12.5, muted), &said, WIDE - 16.0, 303.0, At::Right, WIDE - 116.0 - 24.0 * r.each.len().min(15) as f32);
        }
    }
    // ---- what to do ----
    lay(&mut k.c, [1.0, 325.0 - less, WIDE - 2.0, HIGH - 332.0], [0x1F, 0x20, 0x23], 1.0);
    let mut x = 16.0;
    for (act, word) in acts(v, r, team) {
        let what = Hot::Act(act);
        let how = strong(13.0, if k.over(what) { text } else { muted });
        let wide = k.c.wide(how, word) + 22.0;
        k.c.rect([x, 334.0 - less, wide, 27.0], 4.0, if k.over(what) { k.t.button_over } else { [0x2A, 0x2B, 0x2F] });
        k.say(how, word, x + wide / 2.0, 347.5 - less, At::Middle, wide);
        k.hot([x, 334.0 - less, wide, 27.0], what);
        x += wide + 7.0;
    }
    let Hand { c, hots, .. } = k;
    Some(Drawn::of(c, at, hots))
}

/// 12345 as "12,345".
pub fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
