//! The card after a match: whether you won and what you did in it. It comes up with the game's own
//! end screens, when the replay of the last kill is over and the damage report makes way for it;
//! or, where that isn't to, the moment the round that decides the match is over. All of it comes
//! from what the game itself keeps on this PC: the match as it was followed (`hitlog`) and the
//! replay Siege saves of every round (`replay`), put together as for the scoreboard (`board`).
//! Nothing is asked of anybody, so nothing else has to be waited for.

use crate::board::Sheet;
use crate::lang::tr;
use crate::matches::{figure, head, kd, percent, plain};
use crate::toast::Card;
use crate::tracker::{BLUE, GOLD, GOOD, TEXT, count};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// How long the card is up: from the replay of the last kill until who the best player was has
/// been shown.
const STAYS: Duration = Duration::from_secs(15);

/// The matches that have had their card, the last with when that goes and what was said there of
/// the matches before it.
#[derive(Default)]
struct Told {
    ids: Vec<String>,
    until: Option<Instant>,
    tally: Vec<(String, [u8; 3])>,
}

static TOLD: Mutex<Option<Told>> = Mutex::new(None);

/// Since when the end of the last replay is waited for.
static WAITS: Mutex<Option<SystemTime>> = Mutex::new(None);

/// To be called whenever there is news of a match, `saved` where that is Siege having saved the
/// round that decided it. Once it is settled how one went its card comes up, once; for as long as
/// that is there it goes along with whatever else is heard, such as the replay of the last round.
pub fn look(saved: bool) {
    let settled = crate::board::settled();
    let waits = settled.as_ref().is_some_and(|t| super::show::finale(&t.id, saved));
    {
        let mut since = WAITS.lock().unwrap_or_else(|e| e.into_inner());
        *since = waits.then(|| since.unwrap_or_else(SystemTime::now));
    }
    let Some(t) = settled.filter(|_| !waits && crate::tracker::card_wanted()) else { return };
    let Some(mut card) = card(&t) else { return };
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    let told = told.get_or_insert_with(Told::default);
    let now = Instant::now();
    if told.ids.contains(&t.id) {
        if told.ids.last() == Some(&t.id) && told.until.is_some_and(|u| u > now) {
            card.tags.extend(told.tally.clone());
            crate::toast::renew(card);
        }
        return;
    }
    told.ids.push(t.id.clone());
    (told.until, told.tally) = (Some(now + STAYS), t.result.map(|r| crate::matches::count_in("Rainbow Six Siege", r)).unwrap_or_default());
    card.tags.extend(told.tally.clone());
    super::show::card(STAYS);
    crate::toast::card(card, STAYS);
}

/// To be called every so often: does what waited for the last replay to end, once it has, or once
/// the game is `gone`.
pub fn due(gone: bool) {
    let since = *WAITS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(since) = since {
        look(gone || crate::replay::folder(true).and_then(|f| crate::replay::last_saved(&f)).is_some_and(|t| t > since));
    }
}

/// The card for a match it is settled how it went, if you were in it.
pub fn card(t: &Sheet) -> Option<Card> {
    let [mine, theirs] = &t.teams;
    let me = mine.rows.iter().find(|r| r.you)?;
    let mut card = head(t.result?, Some([mine.score, theirs.score]), t.map.clone(), tr(&t.kind).to_string());
    let [score, kills, deaths, assists] = me.sums.map(f64::from);
    let [ours, others] = [mine, theirs].map(|t| t.rows.iter().map(|r| r.sums[1]).sum::<u32>());
    // What the scoreboard counts is for the whole match. The rest is of the rounds that were
    // there to read: fewer, where you came to it late.
    let of = |v: u32| v as f64;
    card.figures = vec![
        plain("Kills", kills),
        plain("Deaths", deaths),
        plain("Assists", assists),
        kd(kills, deaths),
        plain("Score", score),
        figure("Headshots", percent(of(me.headshots), of(me.kills)), TEXT),
        plain("First kills", of(me.opened)),
        plain("First deaths", of(me.fell)),
        plain("Trades", of(me.trades)),
        figure("Clutches", count(of(me.clutches)), if me.clutches > 0 { GOLD } else { TEXT }),
        plain("Damage", of(me.dealt)),
        figure("Damage a round", me.per_round(me.dealt).map_or("\u{2013}".into(), |d| count(d as f64)), TEXT),
        figure("Survived", format!("{} / {}", me.lived, me.rounds), TEXT),
        figure("Part in kills", percent(kills + assists, of(ours)), TEXT),
        figure("Kills by team", format!("{ours} \u{2013} {others}"), TEXT),
    ];
    let mut tag = |text: &str, colour: [u8; 3]| card.tags.push((text.to_string(), colour));
    match me.each.iter().map(|e| e.kills).max().unwrap_or(0) {
        0..=2 => {}
        3 => tag("3K", BLUE),
        4 => tag("4K", GOLD),
        _ => tag(tr("Ace"), GOLD),
    }
    if me.clutches > 0 {
        tag(tr("Clutch"), GOOD);
    }
    if t.teams.iter().flat_map(|t| &t.rows).all(|r| r.you || r.sums[0] < me.sums[0]) {
        tag(tr("Top score"), GOLD);
    }
    if t.rounds[0] > 0 && mine.score + theirs.score > t.rounds[0] {
        tag(tr("Overtime"), GOLD);
    }
    Some(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::sample::{Stand, sheet};
    use crate::board::{Row, Team};
    use crate::matches::Outcome;

    fn value<'a>(c: &'a Card, label: &str) -> &'a str {
        &c.figures.iter().find(|f| f.0 == label).unwrap_or_else(|| panic!("{label}")).1
    }

    #[test]
    fn a_match_has_its_card_as_soon_as_it_is_settled() {
        // Nothing while it is played.
        assert!(card(&sheet(Stand::Point)).is_none());
        let c = card(&sheet(Stand::Final)).unwrap();
        assert_eq!((c.outcome.as_str(), c.score.as_str(), c.map.as_str(), c.playlist.as_str()), ("WIN", "4 \u{2013} 2", "Clubhouse", "Ranked"));
        assert_eq!(c.figures.len(), 15);
        // None of it came from stats.cc, so it says nothing of them, and has no rank.
        assert!(c.credit.is_empty() && c.rank.is_empty() && c.points.is_empty() && c.art.is_none());
        let (w, h, dots) = crate::toast::render_card(&c, 1.0);
        assert!(w > 200 && h > 200 && dots.len() == (w * h * 4) as usize);
    }

    #[test]
    fn the_card_adds_up_the_whole_match() {
        let row = |you: bool, sums: [u32; 4]| Row { you, sums, rounds: 7, kills: sums[1], ..Default::default() };
        let mut me = Row { dealt: 903, headshots: 4, opened: 2, fell: 1, trades: 3, clutches: 1, lived: 3, ..row(true, [4210, 9, 4, 3]) };
        me.each = [1, 0, 4, 0, 2, 1, 1].iter().enumerate().map(|(n, k)| crate::board::Each { number: n as u32, kills: *k, ..Default::default() }).collect();
        let team = |score: u32, rows: Vec<Row>| Team { score, rows, ..Default::default() };
        let mut t = Sheet { map: "Kanal".into(), kind: "Ranked".into(), rounds: [6, 3], result: Some(Outcome::Loss), ..Default::default() };
        t.teams = [team(3, vec![row(false, [2000, 11, 6, 1]), me]), team(5, vec![row(false, [3900, 25, 20, 9])])];
        let c = card(&t).unwrap();
        assert_eq!((c.outcome.as_str(), c.score.as_str()), ("LOSS", "3 \u{2013} 5"));
        let all = [("Kills", "9"), ("Deaths", "4"), ("Assists", "3"), ("K/D", "2.25"), ("Score", "4,210"), ("Headshots", "44%"), ("First kills", "2"), ("First deaths", "1"), ("Trades", "3"), ("Clutches", "1"), ("Damage", "903"), ("Damage a round", "129"), ("Survived", "3 / 7"), ("Part in kills", "60%"), ("Kills by team", "20 \u{2013} 25")];
        assert_eq!(c.figures.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect::<Vec<_>>(), all);
        assert_eq!(c.tags.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["4K", "Clutch", "Top score", "Overtime"]);
        // Somebody of the others did as well: then it is nobody's.
        t.teams[1].rows[0].sums[0] = 4210;
        assert!(card(&t).unwrap().tags.iter().all(|t| t.0 != "Top score"));
        // Without a kill there is no share of them, and a match that was called off has no winner.
        t.teams[0].rows[1].kills = 0;
        t.result = Some(Outcome::Over);
        let c = card(&t).unwrap();
        assert_eq!((value(&c, "Headshots"), c.outcome.as_str()), ("\u{2013}", "MATCH OVER"));
        // One you only watched is none of yours.
        t.teams[0].rows.pop();
        assert!(card(&t).is_none());
    }
}
