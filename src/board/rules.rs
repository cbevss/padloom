//! How a match can still go: what each side needs to win it, from the score and the rules the
//! match itself is played by. Nothing here knows about Siege's playlists; the number of rounds
//! and of overtime rounds comes with the match, and `replay::over` says when one ends.

use crate::replay::over;

/// How it stands, for the side whose score is first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Standing {
    #[default]
    Regular,
    /// One side, or the other, needs one more round.
    Point,
    Overtime,
    /// Whoever wins this round wins the match.
    Last,
    Won,
    Lost,
    Drawn,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Way {
    /// How many rounds in a row from here win the match; none where it can't be won any more.
    pub need: [Option<u32>; 2],
    pub overtime: bool,
    pub over: bool,
    pub standing: Standing,
}

/// How many rounds one side has to win from here on, every one of them, to win the match.
fn need(score: [u32; 2], rounds: [u32; 2], side: usize) -> Option<u32> {
    if over(score, rounds) {
        return None;
    }
    let mut s = score;
    (1..=rounds[0] + rounds[1]).find_map(|n| {
        s[side] += 1;
        over(s, rounds).then_some((n, s[side] > s[1 - side]))
    }).filter(|w| w.1).map(|w| w.0)
}

pub fn way(score: [u32; 2], rounds: [u32; 2]) -> Way {
    if rounds[0] == 0 {
        // Nobody knows how long it goes.
        return Way::default();
    }
    let done = over(score, rounds);
    let overtime = rounds[1] > 0 && score[0] + score[1] >= rounds[0];
    let need = [0, 1].map(|s| need(score, rounds, s));
    let standing = match () {
        _ if done && score[0] > score[1] => Standing::Won,
        _ if done && score[0] < score[1] => Standing::Lost,
        _ if done => Standing::Drawn,
        _ if need == [Some(1); 2] => Standing::Last,
        _ if need.contains(&Some(1)) => Standing::Point,
        _ if overtime => Standing::Overtime,
        _ => Standing::Regular,
    };
    Way { need, overtime, over: done, standing }
}

impl Way {
    /// The first round, from 0, in which a side could win the match, when so many were played.
    pub fn clinch(&self, side: usize, played: usize) -> Option<usize> {
        self.need[side].map(|n| played + n as usize - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANKED: [u32; 2] = [6, 3];

    /// Every score a ranked match can stand at, reached one round after another.
    fn reachable() -> Vec<[u32; 2]> {
        let mut all = vec![[0, 0]];
        let mut n = 0;
        while n < all.len() {
            let s = all[n];
            if !over(s, RANKED) {
                for t in [[s[0] + 1, s[1]], [s[0], s[1] + 1]] {
                    if !all.contains(&t) {
                        all.push(t);
                    }
                }
            }
            n += 1;
        }
        all
    }

    #[test]
    fn what_each_side_needs_at_every_ranked_score() {
        let said = [
            ([0, 0], 4, 4), ([1, 0], 3, 4), ([1, 1], 3, 3), ([2, 0], 2, 4), ([2, 1], 2, 3), ([2, 2], 2, 2),
            ([3, 0], 1, 5), ([3, 1], 1, 4), ([3, 2], 1, 3), ([3, 3], 2, 2), ([4, 3], 1, 2), ([4, 4], 1, 1),
        ];
        let ends = [[4, 0], [4, 1], [4, 2], [5, 3], [5, 4]];
        let mut seen = 0;
        for s in reachable() {
            let w = way(s, RANKED);
            let (hi, turned) = if s[0] >= s[1] { (s, false) } else { ([s[1], s[0]], true) };
            if ends.contains(&hi) {
                assert_eq!((w.over, w.need, w.standing), (true, [None; 2], if turned { Standing::Lost } else { Standing::Won }), "{s:?}");
            } else {
                let (_, a, b) = *said.iter().find(|x| x.0 == hi).unwrap_or_else(|| panic!("{s:?}"));
                assert_eq!(w.need, if turned { [Some(b), Some(a)] } else { [Some(a), Some(b)] }, "{s:?}");
                assert!(!w.over && w.overtime == (s[0] + s[1] >= 6));
            }
            seen += 1;
        }
        // All of them were met: twelve that go on, five that end, and the same turned round.
        assert_eq!(seen, 2 * (12 + 5) - 5);
    }

    #[test]
    fn the_gold_ones_are_the_first_rounds_that_could_end_it() {
        let gold = |s: [u32; 2]| [0, 1].map(|t| way(s, RANKED).clinch(t, (s[0] + s[1]) as usize));
        assert_eq!((gold([0, 0]), gold([3, 0]), gold([0, 3])), ([Some(3), Some(3)], [Some(3), Some(7)], [Some(7), Some(3)]));
        assert_eq!((gold([3, 2]), gold([3, 3]), gold([4, 3]), gold([4, 4])), ([Some(5), Some(7)], [Some(7), Some(7)], [Some(7), Some(8)], [Some(8), Some(8)]));
        assert_eq!((gold([5, 4]), gold([4, 2])), ([None, None], [None, None]));
        let standing = |s| way(s, RANKED).standing;
        assert_eq!([[0, 0], [3, 1], [3, 3], [3, 4], [4, 4], [5, 3], [2, 4]].map(standing), [Standing::Regular, Standing::Point, Standing::Overtime, Standing::Point, Standing::Last, Standing::Won, Standing::Lost]);
    }

    #[test]
    fn other_matches_go_by_their_own_rules() {
        // The first to three of five, without overtime.
        assert_eq!((way([0, 0], [5, 0]).need, way([2, 2], [5, 0]).need, way([3, 1], [5, 0]).over), ([Some(3); 2], [Some(1); 2], true));
        // Six rounds without overtime can end level: who is three down can't win any more.
        assert_eq!((way([3, 0], [6, 0]).need, way([3, 3], [6, 0]).standing), ([Some(1), None], Standing::Drawn));
        // A match of twelve with overtime of three.
        assert_eq!((way([0, 0], [12, 3]).need, way([6, 0], [12, 3]).need), ([Some(7); 2], [Some(1), Some(8)]));
        // One nobody knows the length of says nothing.
        assert_eq!((way([2, 1], [0, 0]), way([2, 1], [0, 0]).clinch(0, 3)), (Way::default(), None));
    }
}
