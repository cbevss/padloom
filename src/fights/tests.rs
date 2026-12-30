use super::facts::*;
use super::page::{self, Hot, Open, View};
use super::{Shown, calm, closer};
use crate::siege::body::Zone;
use crate::siege::cfg::{Cfg, View as Page, Which};
use crate::siege::kit::Pal;

/// A made-up round: you, a team mate and two others.
pub fn round(id: &str, number: u32, exact: bool) -> Report {
    let one = |name: &str, operator: &str, you, mate| Someone { id: name.to_lowercase(), name: name.into(), operator: operator.into(), you, mate, guns: vec![("R4-C".into(), "Red Dot A, Muzzle Brake, Vertical Grip, Laser".into())], ..Default::default() };
    let hit = |by, of, lost, left, when: i64| Hit { by, of, lost, left, when, clock: Some(180_000 - when), zone: exact.then_some(Zone::Chest), with: if exact { "R4-C".into() } else { String::new() }, how: if exact { How::Shot } else { How::Unknown }, far: exact.then_some(9.0), rooms: if exact { ["Hall".into(), "Study".into()] } else { Default::default() }, ..Default::default() };
    Report {
        id: id.into(),
        number,
        exact,
        players: vec![one("Nordwind", "ASH", true, true), one("Birch", "THERMITE", false, true), one("Rook1", "SMOKE", false, false), one("Pawn2", "JÄGER", false, false)],
        hits: vec![hit(Some(3), 0, 30, 80, 20_000), hit(Some(0), 3, 60, 65, 20_900), hit(Some(0), 2, 40, 70, 40_000), hit(Some(0), 2, 70, 0, 40_300), hit(Some(1), 3, 65, 0, 50_000), hit(None, 0, 10, 70, 60_000), hit(Some(0), 1, 5, 95, 61_000)],
        kills: vec![Kill { by: Some(0), of: 2, headshot: true, when: 40_300, clock: Some(139_700), ..Default::default() }, Kill { by: Some(1), of: 3, when: 50_000, ..Default::default() }],
        ..Default::default()
    }
}

#[test]
fn a_rounds_fights_are_worked_out_from_its_hits() {
    let r = round("a", 0, true);
    let fights = r.fights();
    let mut told: Vec<_> = fights.iter().map(|f| (f.b, f.out.lost, f.into.lost, f.out.killed, f.died)).collect();
    told.sort();
    assert_eq!(told, [(1, 5, 0, false, false), (2, 110, 0, true, true), (3, 60, 30, false, true)]);
    let two = fights.iter().find(|f| f.b == 2).unwrap();
    assert_eq!((two.out.hits.as_slice(), two.out.with.as_str(), two.out.headshot), (&[2, 3][..], "R4-C", true));
    // Of 170 done to the others 110 went into a kill; a team mate doesn't count.
    assert_eq!((r.converted(), r.other()), (Some(65), 10));
    let sums: Vec<_> = (0..4).map(|p| r.tally(p)).map(|t| [t.dealt, t.taken, t.kills]).collect();
    assert_eq!(sums, [[170, 40, 1], [65, 5, 1], [0, 110, 0], [30, 125, 0]]);
    // What one lost is what others dealt: nothing is counted twice.
    let (dealt, taken): (u32, u32) = sums.iter().fold((0, 0), |s, t| (s.0 + t[0], s.1 + t[1]));
    assert_eq!(taken - dealt, 10 + 5, "only the fall and the team mate's hit are nobody's score");
    assert_eq!((Report::default().fights().len(), Report::default().converted()), (0, None));
}

#[test]
fn a_fight_reads_the_same_from_both_ends_and_is_never_yours_when_it_isnt() {
    let r = round("a", 0, true);
    // Birch and Pawn2: neither is the player.
    let f = r.between(1, 3).unwrap();
    let back = r.between(3, 1).unwrap();
    assert_eq!((f.out.lost, f.into.lost, back.out.lost, back.into.lost), (65, 0, 0, 65));
    assert_eq!(r.fight(f.key()).unwrap().out.hits, f.out.hits);
    assert!(closer::same(f.key(), back.key()) && !closer::same(f.key(), r.between(0, 3).unwrap().key()));
    assert!(f.hits(&r).iter().all(|h| (h.by, h.of) == (Some(1), 3)));
}

#[test]
fn however_often_two_meet_it_is_one_fight() {
    crate::lang::set(crate::lang::Lang::English);
    let mut r = round("a", 0, true);
    // Pawn2 again, a minute and a half after the first time, and once more: this time it is over.
    let one = r.hits[0].clone();
    let again = |by, of, lost, left, when: i64| Hit { by: Some(by), of, lost, left, when, ..one.clone() };
    r.hits.retain(|h| (h.by, h.of) != (Some(1), 3));
    let more = [again(3, 0, 20, 50, 110_000), again(0, 3, 15, 50, 110_400), again(0, 3, 50, 0, 150_000)];
    r.hits.extend(more);
    r.kills[1] = Kill { by: Some(0), of: 3, when: 150_000, ..Default::default() };
    let names = |all: Vec<Fight>| all.iter().map(|f| (f.a, f.b)).collect::<Vec<_>>();
    assert_eq!(names(r.fights()), [(0, 3), (0, 2), (0, 1)]);
    let mut lobby = names(r.everybodys());
    lobby.sort();
    assert_eq!(lobby, [(0, 1), (0, 2), (0, 3)]);
    // All of it is in the one, and it is the most recent, though it began first.
    let f = r.between(0, 3).unwrap();
    assert_eq!((f.out.lost, f.into.lost, f.out.killed, f.out.hits.len(), f.into.hits.len(), f.from, f.to), (125, 50, true, 3, 2, 20_000, 150_000));
    let mut cfg = Cfg::default();
    cfg.report.opens = crate::siege::cfg::Opens::Newest;
    assert_eq!(page::first_open(&cfg, &r), Some(Open::Fight(f.key())));
    // Every hit is still a dot of its own on the chart, the ones a moment apart as well.
    let (pal, rounds) = (Pal::of(&cfg, Which::Report), [r]);
    let view = View { cfg: &cfg, pal: &pal, rounds: &rounds, picked: 0, tab: 0, list: false, scroll: 0.0, over: None, open: None, pinned: false, room: 900.0, reach: true, taken: false, key: "", here: &[], within: false };
    assert_eq!(page::listed(&view, &rounds[0]).len(), 3);
    let near = closer::draw(&view, Open::Fight(f.key()), Default::default(), 0.0, false, 900.0, 1.0).unwrap();
    assert_eq!(near.groups.len(), 5);
    let mut at: Vec<(usize, i32)> = near.sheet.hots.iter().filter_map(|h| if let Hot::Dot(n) = h.1 { Some((n, (h.0[0] + h.0[2]) / 2)) } else { None }).collect();
    at.sort();
    assert!(at.windows(2).all(|w| w[0].1 < w[1].1), "{at:?}");
}

#[test]
fn rounds_are_kept_in_order_and_the_better_report_of_one_stands() {
    let mut s = Shown::default();
    assert!(s.take(round("a", 1, false), true, true));
    // An earlier round comes in while this one is looked at.
    assert!(s.take(round("a", 0, false), false, true));
    assert_eq!((s.rounds.len(), s.picked, s.rounds[s.picked].number), (2, 1, 1));
    // The same again changes nothing; one listed hit by hit does, and then stands.
    assert!(!s.take(round("a", 1, false), true, true));
    assert!(s.take(round("a", 1, true), true, true));
    assert!(!s.take(round("a", 1, false), true, true) && s.rounds[1].exact);
    // What the replays still have of an old match doesn't push out the one being played.
    assert!(!s.take(round("old", 5, false), false, true) && s.rounds.len() == 2);
    // The next match begins afresh.
    s.scroll = [40.0; 3];
    assert!(s.take(round("b", 0, false), true, true));
    assert_eq!((s.rounds.len(), s.picked, s.list, s.scroll), (1, 0, false, [0.0; 3]));
}

#[test]
fn a_new_match_begins_without_the_rounds_of_the_last() {
    let mut s = Shown::default();
    s.take(round("a", 6, true), true, true);
    s.clear();
    assert!(s.rounds.is_empty());
    // The replays still offer its last round for a few minutes, as news and to look back at.
    assert!(!s.take(round("a", 6, false), true, true) && !s.take(round("a", 6, true), false, true));
    assert!(s.take(round("b", 0, false), true, true) && s.take(round("b", 1, false), true, true));
    // It is no different when only the replays tell of the next one.
    assert!(s.take(round("c", 0, false), true, true) && !s.take(round("b", 1, true), true, true));
    assert_eq!((s.rounds.len(), s.rounds[0].id.as_str()), (1, "c"));
}

#[test]
fn a_body_without_a_mark_says_why() {
    let mut r = round("a", 0, true);
    assert_eq!(closer::nowhere(&r, &[]), "No hits");
    r.hits[2].zone = None;
    assert_eq!(closer::nowhere(&r, &[2]), "Place unknown");
    r.hits[2].how = How::Blast;
    assert!(r.hits[2].gadget());
    assert!(!["No hits", "Place unknown"].contains(&closer::nowhere(&r, &[2])));
}

#[test]
fn a_correction_keeps_what_is_looked_at() {
    let mut s = Shown::default();
    for n in 0..3 {
        s.take(round("a", n, true), true, true);
    }
    s.pick(1);
    s.scroll = [25.0; 3];
    // The same round told better, and another one's correction: neither moves anything.
    let mut better = round("a", 1, true);
    better.hits[0].lost = 31;
    assert!(s.take(better, true, true));
    let mut other = round("a", 2, true);
    other.map = "Coastline".into();
    assert!(s.take(other, true, true));
    assert_eq!((s.picked, s.scroll, s.rounds[1].hits[0].lost), (1, [25.0; 3], 31));
    // Set to stay with the round one looks back at, a new one doesn't take its place.
    s.take(round("a", 3, true), true, false);
    assert_eq!((s.picked, s.rounds.len()), (1, 4));
    // As it is by default the newest round is what comes up.
    s.take(round("a", 4, true), true, true);
    assert_eq!((s.picked, s.looking_back), (4, false));
}

#[test]
fn the_mouse_picks_rounds_and_pages() {
    let mut s = Shown::default();
    for n in 0..3 {
        s.take(round("a", n, true), true, true);
    }
    s.press(Some(Hot::Tab(1)));
    s.press(Some(Hot::Rounds));
    assert_eq!((s.tab, s.list, s.picked), (1, true, 2));
    s.press(Some(Hot::Round(0)));
    assert_eq!((s.tab, s.list, s.picked), (1, false, 0));
    // A press anywhere shuts the list, and another on its button does.
    for on in [None, Some(Hot::Rounds), Some(Hot::Row(1))] {
        s.press(Some(Hot::Rounds));
        s.press(on);
        assert!(!s.list);
    }
    s.press(Some(Hot::Later));
    s.press(Some(Hot::Later));
    s.press(Some(Hot::Later));
    assert_eq!(s.picked, 2, "there is nothing after the last round");
    s.press(Some(Hot::Earlier));
    assert_eq!((s.picked, s.looking_back), (1, true));
    // The next round that ends opens on the page that is set, or stays on the one last seen.
    let mut c = crate::siege::cfg::Report { view: Page::Round, remember_view: false, ..Default::default() };
    s.come_up(&c);
    assert_eq!(s.tab, 2);
    s.turn_to(1);
    c.remember_view = true;
    s.come_up(&c);
    assert_eq!(s.tab, 1);
}

fn names(p: &page::Drawn) -> Vec<Hot> {
    p.sheet.hots.iter().map(|h| h.1).collect()
}

#[test]
fn every_page_is_drawn_at_any_size_and_knows_what_the_mouse_is_on() {
    crate::lang::set(crate::lang::Lang::English);
    for exact in [true, false] {
        let mut rounds: Vec<Report> = (0..9).map(|n| round("a", n, exact)).collect();
        rounds[8].hits.clear();
        rounds[8].kills.clear();
        let cfg = Cfg::default();
        let pal = Pal::of(&cfg, Which::Report);
        for scale in [1.0, 1.25, 2.0] {
            let draw = |picked, tab, list, room| page::draw(&View { cfg: &cfg, pal: &pal, rounds: &rounds, picked, tab, list, scroll: 0.0, over: None, open: None, pinned: false, room, reach: true, taken: false, key: "Alt + N", here: &[], within: false }, scale).unwrap();
            for tab in 0..3 {
                let p = draw(4, tab, false, 900.0);
                assert_eq!(p.sheet.dots.len(), (p.sheet.w * p.sheet.h * 4) as usize);
                let [l, t, r, b] = p.sheet.panel;
                assert!(p.sheet.hots.iter().all(|(a, _)| a[0] >= l && a[1] >= t && a[2] <= r && a[3] <= b && a[0] < a[2] && a[1] < a[3]), "{:?}", p.sheet.hots);
                let fights = names(&p).iter().filter(|h| matches!(h, Hot::Fight(_))).count();
                assert!(if tab == 2 { fights > 0 } else { fights >= 3 }, "{tab}: {fights}");
                assert_eq!((p.sheet.under((l - 1, t + 40)), p.sheet.under((r, t + 40))), (None, None));
                // On a low screen the page scrolls under its title, and the panel fits.
                let low = draw(4, tab, false, 260.0);
                let high = (low.sheet.panel[3] - low.sheet.panel[1]) as f32 / scale;
                assert!(high <= 262.0 && (low.seen < low.all || low.all <= 200.0), "{tab}: {high} {} {}", low.seen, low.all);
                assert!(names(&low).contains(&Hot::Tab(2)) && names(&low).contains(&Hot::Hide));
            }
            // With the list open there is every round, the last one first.
            let p = draw(4, 0, true, 900.0);
            let top = |n: usize| p.sheet.hots.iter().find(|h| h.1 == Hot::Round(n)).unwrap().0[1];
            assert!((1..9).all(|n| top(n) < top(n - 1)));
            // A round with nothing in it is drawn too.
            assert!((0..3).all(|tab| draw(8, tab, false, 900.0).sheet.h > 0));
        }
        let none = View { cfg: &cfg, pal: &pal, rounds: &[], picked: 0, tab: 0, list: false, scroll: 0.0, over: None, open: None, pinned: false, room: 700.0, reach: true, taken: false, key: "", here: &[], within: false };
        assert!(page::draw(&none, 1.0).is_none());
    }
}

#[test]
fn a_closer_look_is_there_for_any_two_and_for_a_player() {
    crate::lang::set(crate::lang::Lang::English);
    let cfg = Cfg::default();
    let pal = Pal::of(&cfg, Which::Report);
    let rounds = vec![round("a", 0, true)];
    let mut view = View { cfg: &cfg, pal: &pal, rounds: &rounds, picked: 0, tab: 1, list: false, scroll: 0.0, over: None, open: None, pinned: false, room: 900.0, reach: true, taken: false, key: "", here: &[], within: false };
    for r in rounds[0].everybodys() {
        view.open = Some(Open::Fight(r.key()));
        let near = closer::draw(&view, Open::Fight(r.key()), Default::default(), 0.0, false, 900.0, 1.0).unwrap();
        let hots: Vec<Hot> = near.sheet.hots.iter().map(|h| h.1).collect();
        let dots = hots.iter().filter(|h| matches!(h, Hot::Dot(_))).count();
        assert!(dots >= 1 && hots.iter().any(|h| matches!(h, Hot::Zone(..))) && hots.iter().any(|h| matches!(h, Hot::Row(_))));
        // Every hit of the two is behind one of the dots.
        let mut told: Vec<usize> = near.groups.iter().flatten().copied().collect();
        told.sort();
        let mut there: Vec<usize> = r.out.hits.iter().chain(&r.into.hits).copied().collect();
        there.sort();
        assert_eq!(told, there);
        // Everything the pointer can be on has something to say, or is plain to see.
        for h in hots.iter().filter(|h| matches!(h, Hot::Dot(_) | Hot::Zone(..) | Hot::Row(_))) {
            assert!(closer::tip(&view, *h, &near.groups).is_some_and(|t| t.lines.len() >= 3), "{h:?}");
        }
    }
    for p in 0..4 {
        view.open = Some(Open::Player(p));
        let near = closer::draw(&view, Open::Player(p), Default::default(), 0.0, false, 900.0, 1.0).unwrap();
        assert_eq!(near.sheet.hots.iter().filter(|h| matches!(h.1, Hot::Fight(_))).count(), rounds[0].fights_of(p).len());
    }
    // Lower than it is, it scrolls.
    let k = rounds[0].fights()[0].key();
    let low = closer::draw(&view, Open::Fight(k), Default::default(), 0.0, false, 220.0, 1.0).unwrap();
    assert!(low.seen < low.all && (low.sheet.panel[3] - low.sheet.panel[1]) <= 222);
    assert!(closer::draw(&view, Open::Player(9), Default::default(), 0.0, false, 900.0, 1.0).is_none());
}

#[test]
fn no_panel_is_outlined_for_being_reached_or_pinned() {
    crate::lang::set(crate::lang::Lang::English);
    let cfg = Cfg::default();
    let pal = Pal::of(&cfg, Which::Report);
    let rounds = vec![round("a", 0, true)];
    let what = Open::Fight(rounds[0].fights()[0].key());
    // The dots round the middle of a panel's upper and left edge.
    let rim = |s: &crate::siege::kit::Sheet<Hot>| -> Vec<Vec<u8>> {
        let ([l, t, r, b], dot) = (s.panel, |x: i32, y: i32| s.dots[((y * s.w + x) * 4) as usize..][..4].to_vec());
        (-2..3).flat_map(|n| [dot((l + r) / 2, t + n), dot(l + n, (t + b) / 2)]).collect()
    };
    let drawn = [false, true].map(|on| {
        let view = View { cfg: &cfg, pal: &pal, rounds: &rounds, picked: 0, tab: 0, list: false, scroll: 0.0, over: None, open: Some(what), pinned: on, room: 900.0, reach: on, taken: false, key: "", here: &[], within: false };
        [rim(&page::draw(&view, 1.0).unwrap().sheet), rim(&closer::draw(&view, what, Default::default(), 0.0, false, 900.0, 1.0).unwrap().sheet)]
    });
    assert_eq!(drawn[0], drawn[1]);
}

#[test]
fn what_is_left_out_is_left_out_of_every_sum() {
    let r = round("a", 0, true);
    let mut c = crate::siege::cfg::Report::default();
    let all = r.seen(&c);
    assert_eq!(all.hits.len(), 7);
    c.friendly = false;
    c.surroundings = false;
    let some = r.seen(&c);
    assert_eq!((some.hits.len(), some.other(), some.tally(1).taken), (5, 0, 0));
}

#[test]
fn names_in_capitals_are_written_as_names() {
    for (was, now) in [("552 COMMANDO", "552 Commando"), ("MUZZLE BRAKE", "Muzzle Brake"), ("RED DOT A", "Red Dot A"), ("MP5", "MP5"), ("IQ", "IQ"), ("ASH", "Ash"), ("JÄGER", "Jäger"), ("AR-15.50", "AR-15.50"), ("Mk 14 EBR", "Mk 14 EBR"), ("", "")] {
        assert_eq!(calm(was), now);
    }
}
