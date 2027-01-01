//! What the scoreboard's tooltips say.

use super::columns::{Figure, falls, figure, meaning, value};
use super::details::{self, times};
use super::known::{Before, Held, Liked};
use super::page::{Act, Hot, View};
use super::{Game, Out, Row};
use crate::fights::Why;
use crate::lang::{meant, tr};
use crate::siege::cfg::Col;
use crate::siege::kit::{Tip, calm};

/// A day some time ago, as it is said here.
fn day(seconds: u64) -> String {
    let (day, rest) = crate::tracker::day_words(&crate::tracker::local_day(seconds as i64));
    if rest.is_empty() { day } else { format!("{day}, {rest}") }
}

pub fn why(w: Why) -> &'static str {
    match w {
        Why::Kills => tr("Everyone was eliminated"),
        Why::Goal => tr("The objective"),
        Why::Time => tr("Time ran out"),
    }
}

fn rank(h: &Held, what: &'static str) -> Tip {
    let points = if h.points > 0 { details::thousands(h.points) } else { String::new() };
    Tip::new(h.name.clone()).line(tr("Rank"), what).line(tr("System"), h.system().unwrap_or("")).line(tr("Season"), h.season.clone()).line(tr("Ranked points"), points)
}

fn liked(o: &Liked, attack: bool) -> Tip {
    let games = o.wins + o.losses;
    let mut t = Tip::new(o.name.clone()).line(tr("Side"), side(attack)).line(tr("Rounds"), details::thousands(o.rounds)).line(tr("Share of their rounds"), format!("{:.0}%", o.share * 100.0));
    t.icon = o.slug.clone();
    if games > 0 {
        t = t.line(tr("Rounds won"), format!("{:.0}%", 100.0 * o.wins as f32 / games as f32));
    }
    t.line(tr("KD"), format!("{:.2}", crate::tracker::ratio(o.kills as f64, o.deaths as f64)))
}

fn side(attack: bool) -> &'static str {
    if attack { tr("Attack") } else { tr("Defence") }
}

/// What there is of the matches somebody was in before.
pub fn before(b: &Before, name: String, clicks: bool) -> Tip {
    let ends = |[won, lost]: [u32; 2]| if won + lost > 0 { crate::tf!("{} won, {} lost", won, lost) } else { String::new() };
    let count = |n: u32| if n > 0 { n.to_string() } else { String::new() };
    let mut t = Tip::new(name).line(tr("Matches together"), count(b.with)).line(tr("Of those"), ends(b.together)).line(tr("Matches against"), count(b.against)).line(tr("Of these"), ends(b.apart));
    if let Some((when, map, with)) = &b.last {
        t = t.line(tr("Last met"), day(*when)).line(tr("Where"), calm(map)).line(tr("Then"), if *with { tr("On your team") } else { tr("Against you") });
    }
    let [k, d, out, into] = b.duel;
    if k + d + out + into > 0 {
        t = t.line(tr("Kills between you"), format!("{k} – {d}")).line(tr("Damage between you"), format!("{out} – {into}"));
    }
    if b.with + b.against == 0 && b.all > 0 {
        t = t.line(tr("Matches"), b.all.to_string()).note(tr("From stats.cc, which doesn't say whose team they were on."));
    } else if clicks {
        t = t.note(tr("Click for all of them."));
    }
    t
}

pub fn tip(v: &View, h: Hot) -> Option<Tip> {
    let s = v.sheet?;
    let who = |k: u64| v.row(k);
    let team_name = |t: usize| if t == 0 { tr("Your team") } else { tr("Opponents") };
    Some(match h {
        Hot::Head(c) => {
            let sorted = v.sort.filter(|s| s.0 == c);
            let order = match sorted {
                _ if !v.cfg.board.sorting => String::new(),
                Some((_, true)) => tr("Sorted, the highest first").into(),
                Some((_, false)) => tr("Sorted, the lowest first").into(),
                None if falls(c) => tr("Click to sort, the highest first").into(),
                None => tr("Click to sort, the lowest first").into(),
            };
            Tip { note: format!("{}{}{order}", meaning(c), if order.is_empty() { "" } else { " " }), ..Tip::new(tr(crate::siege::cfg::Col::NAMES[c.place()])) }
        }
        Hot::Cell(k, what, n) => {
            let (_, r) = who(k)?;
            return cell(v, r, what, n);
        }
        Hot::Season(n) => {
            let r = who(v.open?)?.1;
            rank(details::seasons(r).get(n)?, tr("The highest that season"))
        }
        Hot::Liked(side, n) => liked(who(v.open?)?.1.career.as_ref()?.liked.get(side)?.get(n)?, side == 0),
        Hot::Played(n) => {
            let all = details::played(v, who(v.open?)?.1);
            let (attack, p) = all.into_iter().flat_map(|(a, l)| l.into_iter().map(move |p| (a, p))).nth(n)?;
            let t = Tip::new(calm(&p.operator));
            let mut t = if details::rounds(v) { t.line(tr("Side"), side(attack)).line(tr("Played"), times(p.rounds)) } else { t };
            t.icon = p.operator;
            t
        }
        Hot::Each(n) => {
            let r = who(v.open?)?.1;
            let e = r.each.get(n)?;
            let [k, d, out, into] = e.duel;
            let t = Tip::new(crate::tf!("Round {}", e.number + 1)).line(tr("Kills"), e.kills.to_string()).line(tr("Damage"), e.dealt.to_string()).line(tr("Outcome"), if e.died { tr("Died") } else { tr("Survived") });
            if k + d + out + into > 0 { t.line(tr("Kills between you"), format!("{k} – {d}")).line(tr("Damage between you"), format!("{out} – {into}")) } else { t }
        }
        Hot::Name(k) => {
            let (team, r) = who(k)?;
            if !v.cfg.board.details || v.open == Some(k) {
                return None;
            }
            Tip::new(v.name(r, team)).note(match () {
                _ if !v.leads() => tr("Click for their ranks, figures and fights."),
                _ if super::known::opens(v.cfg, r, team) => tr("Click to open their profile."),
                _ if !super::known::open(r) => tr("They hide their name, so there is no profile to open."),
                _ => return None,
            })
        }
        Hot::Met(k) => {
            let (team, r) = who(k)?;
            before(&r.met, v.name(r, team), v.leads() && super::known::opens(v.cfg, r, team))
        }
        Hot::Party(k) => {
            let (team, r) = who(k)?;
            let with: Vec<String> = s.teams[team].rows.iter().filter(|o| o.squad == r.squad).map(|o| v.name(o, team)).collect();
            Tip::new(crate::tf!("Playing together, {} players", with.len())).note(with.join(", "))
        }
        Hot::Slot(k) => Tip::new(crate::tf!("Slot {}", who(k)?.1.mark)).note(tr("The number their pings and markers have in the game.")),
        Hot::Sign(_) => return v.cfg.presence.tips.then(|| Tip::new(tr("Currently using Padloom"))),
        Hot::Reversed(k) if who(k)?.1.reversed == super::Reversed::GoesOn => Tip::new(tr("Reverse friendly fire")).note(tr("What they do to their own team comes back to them. They came into their last match with it already on. The first round to finish says whether it still is.")),
        Hot::Reversed(_) => Tip::new(tr("Reverse friendly fire")).note(tr("What they do to their own team comes back to them. As the last finished round left it.")),
        Hot::Places => Tip::new(meant("Place", "Place in a free for all")).note(tr("The most kills first. With the same kills, fewer deaths go first, then more assists.")),
        Hot::Side(t) if s.game != Game::Rounds => Tip::new(team_name(t)).line(tr("Kills"), s.teams[t].score.to_string()),
        Hot::Side(t) => {
            let w = super::rules::way([s.teams[t].score, s.teams[1 - t].score], s.rounds);
            let need = w.need[0].filter(|n| *n > 0 && !s.over).map(|n| if n == 1 { tr("1 round").to_string() } else { crate::tf!("{} rounds", n) }).unwrap_or_default();
            let now = s.attack.map(|a| side(a == (t == 0))).unwrap_or_default();
            Tip::new(team_name(t)).line(tr("Rounds won"), s.teams[t].score.to_string()).line(tr("Still to win"), need).line(tr("Side"), now)
        }
        Hot::Round(n) => {
            if !v.cfg.rounds.tips {
                return None;
            }
            let slot = s.slots.get(n)?;
            let over = s.regular > 0 && n >= s.regular;
            let head = if over { crate::tf!("Round {}, overtime", n + 1) } else { crate::tf!("Round {}", n + 1) };
            let sides = slot.attack.map(|a| side(a).to_string()).unwrap_or_default();
            let t = Tip::new(head).line(tr("Won by"), slot.won.map(|w| team_name(!w as usize)).unwrap_or_default()).line(tr("How"), slot.why.map(why).unwrap_or_default()).line(tr("Your side"), sides).line(tr("Site"), slot.site.clone()).line(tr("Time"), slot.long.map(|l| format!("{}:{:02}", l / 60_000, l / 1000 % 60)).unwrap_or_default());
            let score = [s.teams[0].score, s.teams[1].score];
            let w = super::rules::way(score, s.rounds);
            let wins: Vec<&str> = (0..2).filter(|t| w.clinch(*t, (score[0] + score[1]) as usize) == Some(n) && !s.over).map(team_name).collect();
            if slot.won.is_some() && slot.why.is_none() && !crate::fights::has_round(&s.id, n as u32) {
                t.note(tr("Siege's replays don't say how it was won."))
            } else if slot.won.is_some() {
                let there = v.cfg.board.review && crate::fights::has_round(&s.id, n as u32);
                t.note(if there { tr("Click for its damage report.") } else { "" })
            } else if slot.now && s.live {
                t.note(tr("Being played."))
            } else if let [one] = wins[..] {
                t.note(crate::tf!("{} can win the match here at the earliest.", one))
            } else if wins.len() == 2 {
                t.note(tr("Whoever wins this round wins the match."))
            } else if over && score[0] + score[1] < s.rounds[0] {
                t.note(tr("Only played if the match is level after the regular rounds."))
            } else {
                t
            }
        }
        Hot::Gold => Tip::new(tr("Match-winning round")).note(tr("The earliest round in which a team can win the match from the score as it is.")),
        Hot::Average(n) => {
            let (head, how) = [(tr("Average matches"), Col::Matches), (tr("Average KD"), Col::Kd), (tr("Average kills a match"), Col::Kpm), (tr("Average win rate"), Col::Wr)].into_iter().nth(n)?;
            let of = |t: usize| crate::tf!("{} of {} players", s.teams[t].counted, s.teams[t].rows.len());
            Tip::new(head).line(tr("Your team"), of(0)).line(tr("Opponents"), of(1)).note(format!("{} {}", meaning(how), tr("Players without figures aren't counted.")))
        }
        Hot::Ban(side_of, n) => {
            let attack = side_of == 0;
            match s.bans.as_ref()?[side_of].get(n) {
                Some(Out::Banned(name, by)) => {
                    let mut t = Tip::new(calm(name)).line(tr("Banned"), side(attack)).line(tr("By"), by.map(|b| team_name(!b as usize)).unwrap_or_default());
                    t.icon = name.clone();
                    t
                }
                Some(Out::Voting) => Tip::new(tr("The vote is on")).line(tr("Side"), side(attack)),
                Some(Out::Unknown) => Tip::new(tr("Not known yet")).line(tr("Side"), side(attack)).note(tr("Bans made for this round show once it is over.")),
                None => Tip::new(tr("No operator is banned")).line(tr("Side"), side(attack)),
            }
        }
        Hot::Credit => Tip::new("stats.cc").note(tr("Ranks and seasons come from stats.cc. Click to open it.")),
        Hot::Id => Tip::new(tr("Match ID")).note(tr("Click to copy it.")),
        Hot::Pin => Tip::new("").note(tr("Keep this open")),
        Hot::Act(Act::Damage) => Tip::new("").note(tr("Everything they did in the last round")),
        Hot::Act(Act::Fights) => Tip::new("").note(tr("The last fight between you")),
        _ => return None,
    })
}

fn cell(v: &View, r: &Row, what: Col, n: u8) -> Option<Tip> {
    let known = |t: &'static str| Tip::new(tr(crate::siege::cfg::Col::NAMES[what.place()])).note(t);
    Some(match (figure(v.cfg, what, r), what) {
        (Figure::Rank(h), Col::Flex | Col::Solo) => rank(h, tr("Right now")),
        // It may be of another playlist than the one being played: that is said.
        (Figure::Rank(h), Col::Rank) => {
            use crate::siege::cfg::Playlist::{self, *};
            let of = [Flex, Solo, Legend][r.career.as_ref()?.now.min(2)];
            rank(h, tr("Right now")).line(tr("Playlist"), tr(Playlist::NAMES[of.place()]))
        }
        (Figure::Rank(h), _) => rank(h, match what {
            Col::Max2 => tr("Their best in Ranked 2.0"),
            Col::Max3 => tr("Their best in Ranked 3.0"),
            _ => tr("The best they ever had"),
        }),
        (Figure::Operators(all), _) => liked(all.get(n as usize)?, what == Col::Atk),
        (Figure::Unknown, Col::Atk | Col::Def) => known(tr("stats.cc doesn't list their operators.")),
        (Figure::Unranked(_), Col::Flex | Col::Solo | Col::Rank) => known(tr("No rank this season.")),
        (Figure::Unknown, Col::Ping) => known(tr("Only known while the match is followed live.")),
        (Figure::Unranked(_), _) => known(tr("Never ranked in it, as far as stats.cc knows.")),
        (Figure::Unknown, _) => known(tr("Not known yet.")),
        (_, Col::Ping) => Tip::new(crate::tf!("{} ms", r.ping?)).note(meaning(what)),
        (_, Col::Kpr | Col::Dpr | Col::Srv | Col::Apr | Col::Dea) => {
            let sum = match what {
                Col::Kpr => r.kills,
                Col::Dpr => r.dealt,
                Col::Srv => r.lived,
                Col::Apr => r.assists,
                _ => r.rounds - r.lived,
            };
            let _ = value(what, r)?;
            Tip::new("").line(tr("Over the match"), sum.to_string()).line(tr("Rounds"), r.rounds.to_string())
        }
        _ => return None,
    })
}
