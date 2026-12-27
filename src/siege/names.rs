//! What players are called on the panels: their names, or while others are watching, what stands
//! in for them, the same everywhere.

use super::cfg::Cfg;
use crate::lang::meant;
use std::sync::Mutex;

/// Everybody a stand-in was given to so far, in that order.
static GIVEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
const KEPT: usize = 400;

/// Who somebody is to the player.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kin {
    You,
    Mate,
    Foe,
}

impl Kin {
    pub fn of(you: bool, mate: bool) -> Kin {
        if you { Kin::You } else if mate { Kin::Mate } else { Kin::Foe }
    }
}

/// Whether a name is kept to oneself right now.
pub fn hidden(c: &Cfg, kin: Kin) -> bool {
    let h = &c.hide;
    h.streamer
        && match kin {
            Kin::You => h.you,
            Kin::Mate => h.mates,
            Kin::Foe => h.foes,
        }
}

/// Whether the name of somebody on a page is kept to oneself, where nothing says which side they
/// were on: they may be of either.
pub fn hidden_on_page(c: &Cfg, you: bool) -> bool {
    hidden(c, Kin::of(you, true)) || !you && hidden(c, Kin::Foe)
}

/// What to write for them there.
pub fn on_page(c: &Cfg, name: &str, you: bool) -> String {
    said(c, name, "", if you { Kin::You } else if c.hide.foes { Kin::Foe } else { Kin::Mate })
}

/// The number somebody goes by, always the same one while Padloom runs.
fn number(name: &str) -> usize {
    let mut given = GIVEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = given.iter().position(|g| g == name) {
        return n + 1;
    }
    if given.len() >= KEPT {
        given.clear();
    }
    given.push(name.to_string());
    given.len()
}

/// What to write for somebody. `operator` stands in where there is no name at all.
pub fn said(c: &Cfg, name: &str, operator: &str, kin: Kin) -> String {
    let operator = || super::kit::calm(operator);
    if hidden(c, kin) {
        return match kin {
            Kin::You => meant("You", "You, the player").to_string(),
            _ if !c.hide.aliases && !operator().is_empty() => operator(),
            _ if name.is_empty() => operator(),
            _ => crate::tf!("Player {}", number(name)),
        };
    }
    if name.is_empty() { operator() } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_name_is_nowhere_and_always_the_same() {
        let mut c = Cfg::default();
        assert_eq!((said(&c, "Birch", "ASH", Kin::Mate), said(&c, "", "ASH", Kin::Foe)), ("Birch".into(), "Ash".into()));
        c.hide.streamer = true;
        let first = said(&c, "Birch", "ASH", Kin::Mate);
        assert!(first.starts_with("Player ") && first == said(&c, "Birch", "MIRA", Kin::Foe) && first != said(&c, "Rook1", "ASH", Kin::Foe));
        assert_eq!(said(&c, "Nordwind", "ASH", Kin::You), "You");
        c.hide.aliases = false;
        assert_eq!(said(&c, "Birch", "ASH", Kin::Mate), "Ash");
        // Only whom it is asked for.
        (c.hide.foes, c.hide.you) = (false, false);
        assert_eq!((said(&c, "Rook1", "ASH", Kin::Foe), said(&c, "Nordwind", "ASH", Kin::You)), ("Rook1".into(), "Nordwind".into()));
    }
}
