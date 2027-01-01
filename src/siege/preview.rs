//! A panel as it would look over the game, drawn from made-up rounds (`samples`) with whatever
//! settings are being tried out: for the settings page. The drawing is the real one, so what is
//! seen there is what comes up in the game; nothing of a match that is on is looked at.

use super::cfg::{Cfg, Which};
use super::kit::{Area, Merged, Pal, Piece, Sheet, merge, tip_spot};
use super::names::{Kin, hidden};
use super::{samples, sketch, spot};
use super::body::Zone;
use crate::fights::closer::{self, Near, Over};
use crate::fights::page::{self, Hot, Open, View};

/// Which side of a panel to show.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pose {
    #[default]
    Fights,
    Lobby,
    Round,
    /// What opens beside it: one fight.
    Fight,
    /// And one player's round.
    Player,
    /// A round with little in it, and one with nothing.
    Quiet,
    Empty,
    /// A fight between two others, and what the pointer says over a body and over the hits.
    Others,
    Body,
    Graph,
    /// The scoreboard: the match, the careers, and then the operators and the details of one.
    Match,
    Career,
    History,
    Details,
    /// The match further on.
    Point,
    Overtime,
    Final,
    Alone,
    /// The application overlay: its pages.
    Home,
    Profile,
    Boards,
    Live,
}

impl Pose {
    pub fn of(self) -> Which {
        use Pose::*;
        match self {
            Fights | Lobby | Round | Fight | Player | Quiet | Empty | Others | Body | Graph => Which::Report,
            Home | Profile | Boards | Live => Which::App,
            _ => Which::Board,
        }
    }

    /// Whether it is about what opens beside the report.
    pub fn beside(self) -> bool {
        matches!(self, Pose::Fight | Pose::Player | Pose::Others | Pose::Body | Pose::Graph)
    }

    /// All that can be shown of a panel, with its name.
    pub fn list(of: Which) -> &'static [(Pose, &'static str)] {
        use Pose::*;
        match of {
            Which::Report => &[(Fights, "Your Fights"), (Quiet, "A quiet round"), (Empty, "A round without damage"), (Lobby, "Whole Lobby"), (Round, "Round"), (Fight, "One fight"), (Others, "Two other players"), (Body, "Pointing at a body"), (Graph, "Pointing at a hit"), (Player, "One player")],
            Which::Board => &[(Match, "The match"), (Career, "The careers"), (History, "Operators of a player"), (Details, "Details of a player"), (Point, "Match point"), (Overtime, "Overtime"), (Final, "The match is over"), (Alone, "Free For All")],
            Which::App => &[(Home, "Home"), (Profile, "Profile"), (Boards, "Leaderboards"), (Live, "Live Match")],
        }
    }
}

/// How wide, how high, and the dots: red, green, blue and how solid, the colours already
/// multiplied with that.
pub type Picture = (usize, usize, Vec<u8>);

/// How high a panel may get when nothing else limits it, in its own measure.
const HIGH: f32 = 1064.0;

/// A panel, what goes beside it and what the pointer would say, each by itself: they are laid
/// together once it is known where the panel stands.
pub struct Scene {
    pub main: Sheet<()>,
    /// And how far down the panel its line is.
    near: Option<(Sheet<()>, i32)>,
    /// And what of that one it is about.
    tip: Option<(Sheet<()>, Area)>,
}

fn plainly<H>(s: Sheet<H>) -> Sheet<()> {
    Sheet { w: s.w, h: s.h, dots: s.dots, panel: s.panel, hots: Vec::new() }
}

impl Scene {
    pub fn size(&self) -> [i32; 2] {
        let p = self.main.panel;
        [p[2] - p[0], p[3] - p[1]]
    }

    /// All of it, with the panel's own corner there.
    pub fn laid(&self, cfg: &Cfg, screen: Area, unit: f32, corner: [i32; 2]) -> Merged {
        let (p, [w, h]) = (self.main.panel, self.size());
        let mut all = vec![Piece::of(&self.main, [corner[0] - p[0], corner[1] - p[1]], 1.0)];
        if let Some((n, row)) = &self.near {
            let size = [n.panel[2] - n.panel[0], n.panel[3] - n.panel[1]];
            let at = crate::fights::beside(cfg.detail.side, screen, [corner[0], corner[1], corner[0] + w, corner[1] + h], size, corner[1] + row, (5.0 * unit).round() as i32, (8.0 * unit) as i32);
            let from = [at[0] - n.panel[0], at[1] - n.panel[1]];
            all.push(Piece::of(n, from, 1.0));
            if let Some((t, of)) = &self.tip {
                let of = [of[0] + from[0], of[1] + from[1], of[2] + from[0], of[3] + from[1]];
                let to = tip_spot(of, [t.panel[2] - t.panel[0], t.panel[3] - t.panel[1]], screen, (5.0 * unit).round() as i32);
                all.push(Piece::of(t, [to[0] - t.panel[0], to[1] - t.panel[1]], 1.0));
            }
        }
        merge(&all)
    }
}

/// A panel as it would stand on a screen so large, `unit` dots to a measure of all panels.
pub fn scene(pose: Pose, cfg: &Cfg, screen: Area, unit: f32) -> Option<Scene> {
    let [wide, high] = [(screen[2] - screen[0]) as f32, (screen[3] - screen[1]) as f32];
    match pose.of() {
        Which::Report => {
            let scale = unit * cfg.look(Which::Report).scale;
            parts(pose, cfg, scale, high / scale - 16.0, high / (scale * cfg.detail.scale) - 16.0)
        }
        Which::Board => {
            // One that wouldn't fit on the screen is drawn smaller, as it is in the game.
            let scale = unit * cfg.look(Which::Board).scale;
            let first = stood(pose, cfg, scale)?;
            let [w, h] = first.size().map(|v| v as f32);
            let fits = ((wide - 8.0) / w).min((high - 8.0) / h);
            if fits >= 1.0 { Some(first) } else { stood(pose, cfg, scale * fits * 0.998) }
        }
        Which::App => {
            let s = super::app::stand(cfg, &spot::Screen { area: screen, ..Default::default() });
            Some(Scene { main: sketch::draw(pose, cfg, s.size, s.scale), near: None, tip: None })
        }
    }
}

/// The scoreboard as one drawing.
fn stood(pose: Pose, cfg: &Cfg, scale: f32) -> Option<Scene> {
    let s = made_up(pose, cfg, scale);
    let (all, panel) = (s.picture()?, s.panel()?);
    let main = Sheet { w: all.size[0], h: all.size[1], dots: all.dots, panel: [panel[0] - all.at[0], panel[1] - all.at[1], panel[2] - all.at[0], panel[3] - all.at[1]], hots: Vec::new() };
    Some(Scene { main, near: None, tip: None })
}

/// The report and what is open beside it, `scale` dots to a measure. `room` is how high the
/// report may get, `tall` how high the other.
fn parts(pose: Pose, cfg: &Cfg, scale: f32, room: f32, tall: f32) -> Option<Scene> {
    let mut rounds: Vec<_> = samples::rounds().iter().map(|r| r.seen(&cfg.report)).collect();
    let last = rounds.last_mut()?;
    let me = last.me()?;
    match pose {
        // Two of your fights, and none of them.
        Pose::Quiet => last.hits.retain(|h| h.of != me && h.by != Some(me) || [h.of, h.by.unwrap_or(me)].contains(&6)),
        Pose::Empty => {
            last.hits.retain(|h| h.of != me && h.by != Some(me));
            last.kills.retain(|k| k.of != me && k.by != Some(me));
            last.kills.iter_mut().for_each(|k| k.assists.clear());
        }
        _ => {}
    }
    if pose == Pose::Quiet {
        last.kills.retain(|k| k.of != me && (k.by != Some(me) || k.of == 6));
        last.kills.iter_mut().for_each(|k| k.assists.clear());
    }
    let cfg = &stand_ins(cfg, &mut rounds);
    let r = rounds.last()?;
    let (pal, here) = (Pal::of(cfg, Which::Report), samples::here(r));
    let key = cfg.keys.report.as_ref().map(|k| k.label()).unwrap_or_default();
    let most = |all: Vec<crate::fights::Fight>| all.into_iter().max_by_key(|f| (f.out.hits.len().min(f.into.hits.len()), f.out.hits.len() + f.into.hits.len())).map(|f| f.key());
    let open = match pose {
        // The fight with the most in it.
        Pose::Fight | Pose::Body | Pose::Graph => Some(Open::Fight(most(r.fights())?)),
        Pose::Others => Some(Open::Fight(most(r.everybodys().into_iter().filter(|f| f.a != me && f.b != me).collect())?)),
        Pose::Player => Some(Open::Player(me)),
        _ => None,
    };
    let tab = match pose {
        Pose::Lobby | Pose::Others => 1,
        Pose::Round => 2,
        _ => 0,
    };
    let view = View { cfg, pal: &pal, rounds: &rounds, picked: rounds.len() - 1, tab, list: false, scroll: 0.0, over: None, open, pinned: false, room, reach: false, taken: false, key: &key, here: &here, within: false };
    let main = page::draw(&view, scale)?.sheet;
    let row = open.and_then(|o| main.hots.iter().find(|h| h.1.opens().is_some_and(|other| crate::fights::matches(other, o)))).map_or(main.panel[1], |h| h.0[1]) - main.panel[1];
    let near_scale = scale * cfg.detail.scale;
    let draw = |over: Over| -> Option<Near> { closer::draw(&view, open?, over, 0.0, false, tall, near_scale) };
    let near = draw(Over::default());
    // Pointed at, a part lights up, and beside it is what there is to say about it.
    let hot = near.as_ref().and_then(|n| {
        n.sheet.hots.iter().map(|h| h.1).find(|h| match pose {
            Pose::Body => matches!(h, Hot::Zone(true, Zone::Head)),
            Pose::Graph => matches!(h, Hot::Dot(_)),
            _ => false,
        })
    });
    let near = if hot.is_some() { draw(Over { hot, ring: 1.0 }) } else { near };
    let tip = near.as_ref().zip(hot).and_then(|(n, h)| Some((closer::tip(&view, h, &n.groups)?.draw(&pal, scale, 260.0), n.sheet.place(|o| *o == h)?)));
    Some(Scene { main: plainly(main), near: near.map(|n| (plainly(n.sheet), row)), tip })
}

/// One of the panels, `scale` dots to a measure of its own. None for those that can't be drawn
/// from samples yet.
pub fn picture(which: Which, cfg: &Cfg, scale: f32) -> Option<Picture> {
    match which {
        Which::Report => report(Pose::Fights, cfg, scale, HIGH),
        Which::Board => board(Pose::Match, cfg, scale),
        Which::App => app(Pose::Home, cfg, scale),
    }
}

/// The application overlay, as a drawing of it: its own window is another kind of thing.
pub fn app(pose: Pose, cfg: &Cfg, scale: f32) -> Option<Picture> {
    let size = [cfg.app.wide, cfg.app.high].map(|v| (v * scale).round() as i32);
    Some(dots(sketch::draw(pose, cfg, size, scale * cfg.look(Which::App).letters)))
}

/// The scoreboard of a made-up match.
pub fn board(pose: Pose, cfg: &Cfg, scale: f32) -> Option<Picture> {
    let all = made_up(pose, cfg, scale).picture()?;
    Some(dots(Sheet::<()> { w: all.size[0], h: all.size[1], dots: all.dots, panel: [0; 4], hots: Vec::new() }))
}

fn made_up(pose: Pose, cfg: &Cfg, scale: f32) -> crate::board::state::State {
    use crate::board::sample::Stand;
    use crate::board::state::{Open, State};
    let stand = match pose {
        Pose::Point => Stand::Point,
        Pose::Overtime => Stand::Overtime,
        Pose::Final => Stand::Final,
        Pose::Alone => Stand::Alone,
        _ => Stand::Regular,
    };
    let open = match pose {
        Pose::History => Some(Open::History),
        Pose::Details => Some(Open::Details),
        _ => None,
    };
    State::sample(&std::sync::Arc::new(cfg.clone()), stand, pose == Pose::Career, open, scale)
}

/// The damage report turned to one of its pages, or what opens beside it. `room` is how high it
/// may get.
pub fn report(pose: Pose, cfg: &Cfg, scale: f32, room: f32) -> Option<Picture> {
    let near = cfg.detail.scale;
    // What opens beside it is shown by itself, as large as the report is.
    let s = parts(pose, cfg, if pose.beside() { scale / near } else { scale }, room, room)?;
    let Some((n, _)) = s.near else { return Some(dots(s.main)) };
    let Some((t, of)) = &s.tip else { return Some(dots(n)) };
    let to = tip_spot(*of, [t.panel[2] - t.panel[0], t.panel[3] - t.panel[1]], [0, 0, n.w, n.h], (5.0 * scale) as i32);
    let all = merge(&[Piece::of(&n, [0, 0], 1.0), Piece::of(t, [to[0] - t.panel[0], to[1] - t.panel[1]], 1.0)]);
    Some(dots(Sheet::<()> { w: all.size[0], h: all.size[1], dots: all.dots, panel: [0; 4], hots: Vec::new() }))
}

/// Gives the players of the samples their own "Player 1" and so on where names are hidden: the
/// numbers `names` hands out are for the players of real matches.
fn stand_ins(cfg: &Cfg, rounds: &mut [crate::fights::Report]) -> Cfg {
    let mut c = cfg.clone();
    if !(c.hide.streamer && c.hide.aliases) {
        return c;
    }
    for r in rounds {
        for (n, p) in r.players.iter_mut().enumerate().filter(|(_, p)| !p.you) {
            if hidden(cfg, Kin::of(p.you, p.mate)) {
                p.name = crate::tf!("Player {}", n);
            }
        }
    }
    (c.hide.mates, c.hide.foes) = (false, false);
    c
}

/// How much of a picture's edge is there for the shadow.
pub fn edge(cfg: &Cfg, pose: Pose) -> f32 {
    match pose.of() {
        // Its drawing has none.
        Which::App => 0.0,
        which => Pal::of(cfg, which).edge(),
    }
}

fn dots<H>(sheet: Sheet<H>) -> Picture {
    let mut dots = sheet.dots;
    dots.chunks_exact_mut(4).for_each(|d| d.swap(0, 2));
    (sheet.w.max(0) as usize, sheet.h.max(0) as usize, dots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_is_the_real_panel_and_follows_the_settings() {
        let mut c = Cfg::default();
        let (w, h, before) = picture(Which::Report, &c, 1.0).unwrap();
        assert_eq!(before.len(), w * h * 4);
        assert!(w as f32 >= c.looks.report_wide && h > 150);
        // The colours are multiplied already: none is brighter than it is solid.
        assert!(before.chunks_exact(4).all(|d| d[..3].iter().all(|v| *v <= d[3])));
        c.looks.report_wide = 440.0;
        assert_eq!(picture(Which::Report, &c, 1.0).unwrap().0, w + 72);
        c = Cfg::default();
        c.looks.blue = [0x80, 0x20, 0x90];
        assert_ne!(picture(Which::Report, &c, 1.0).unwrap().2, before);
        assert_eq!(picture(Which::App, &c, 0.5).map(|p| (p.0, p.1)), Some((710, 438)));
        // The scoreboard is as large as it is over the game, and what opens over it changes it.
        let c = Cfg::default();
        let all = [Pose::Match, Pose::Career, Pose::History, Pose::Details, Pose::Point, Pose::Overtime, Pose::Final, Pose::Alone].map(|p| board(p, &c, 0.5).unwrap());
        // The one list of a free for all is not as high as two teams with their rounds between them.
        assert!(all.iter().all(|(w, h, dots)| (600..660).contains(w) && *h > 320 && dots.len() == w * h * 4));
        assert!(all[..7].iter().all(|a| a.1 > all[7].1));
        assert!((1..all.len()).all(|n| all[..n].iter().all(|o| o.2 != all[n].2)));
    }

    #[test]
    fn hidden_players_get_numbers_of_their_own_here() {
        crate::lang::set(crate::lang::Lang::English);
        let mut c = Cfg::default();
        let (names, shown) = (|r: &crate::fights::Report| r.players.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), samples::rounds());
        let mut rounds = shown.clone();
        assert!(stand_ins(&c, &mut rounds) == c && names(&rounds[0]) == names(&shown[0]));
        (c.hide.streamer, c.hide.foes, c.hide.mates, c.hide.aliases) = (true, true, false, true);
        stand_ins(&c, &mut rounds);
        for (now, was) in rounds.iter().flat_map(|r| &r.players).zip(shown.iter().flat_map(|r| &r.players)) {
            assert_eq!(now.name.starts_with("Player "), !was.you && !was.mate, "{}", was.name);
        }
    }

    #[test]
    fn every_page_of_it_can_be_shown_and_no_live_round_is_touched() {
        let c = Cfg::default();
        let (held, turn) = (crate::fights::rounds().len(), crate::fights::turn());
        for pose in [Pose::Fights, Pose::Lobby, Pose::Round, Pose::Fight, Pose::Player] {
            let (w, h, all) = report(pose, &c, 0.5, 500.0).unwrap();
            assert!(w > 100 && h > 60 && h <= 260 && all.iter().any(|v| *v > 0), "{pose:?} {w} {h}");
        }
        assert_eq!((crate::fights::rounds().len(), crate::fights::turn()), (held, turn));
    }
}
