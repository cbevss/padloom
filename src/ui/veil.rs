//! What the pages over the game do differently from the same pages in Padloom's own window: while
//! others are watching they keep to themselves what streamer mode is to hide, and their charts
//! grow in. Both are the choice of the overlay's settings, so neither reaches the app.

use crate::model::Player;
use crate::siege::cfg::{Cfg, Hide};
use crate::siege::names;
use std::cell::RefCell;
use std::sync::Arc;

struct Over {
    cfg: Arc<Cfg>,
    me: Option<Player>,
    grows: bool,
}

thread_local! {
    static OVER: RefCell<Option<Over>> = const { RefCell::new(None) };
}

/// The pages are over the game for as long as this is held.
pub(super) struct Worn(());

impl Drop for Worn {
    fn drop(&mut self) {
        OVER.set(None);
    }
}

/// From here on what is drawn is over the game. `grows` is whether charts may.
pub(super) fn wear(cfg: Arc<Cfg>, me: Option<Player>, grows: bool) -> Worn {
    OVER.set(Some(Over { cfg, me, grows }));
    Worn(())
}

fn with<T>(or: T, f: impl FnOnce(&Over) -> T) -> T {
    OVER.with_borrow(|o| o.as_ref().map(f)).unwrap_or(or)
}

/// Whether something is kept to oneself right now.
pub(super) fn hides(what: impl FnOnce(&Hide) -> bool) -> bool {
    with(false, |o| o.cfg.hide.streamer && what(&o.cfg.hide))
}

/// Whether charts grow in, over the game. None in the app, whose charts decide for themselves.
pub(super) fn grows() -> Option<bool> {
    with(None, |o| Some(o.grows))
}

fn is_me(o: &Over, who: &Player) -> bool {
    o.me.as_ref().is_some_and(|me| me.is(who))
}

/// Whether somebody's name and picture are kept to oneself.
pub(super) fn hidden(who: &Player) -> bool {
    with(false, |o| names::hidden_on_page(&o.cfg, is_me(o, who)))
}

/// What somebody is called on a page.
pub(super) fn called(who: &Player) -> String {
    with(None, |o| Some(names::on_page(&o.cfg, &who.username, is_me(o, who)))).unwrap_or_else(|| who.username.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(name: &str) -> Player {
        Player { platform: "pc".into(), username: name.into(), id: format!("id-{name}"), ..Default::default() }
    }

    #[test]
    fn the_app_itself_hides_nothing() {
        let mut c = Cfg::default();
        c.hide.streamer = true;
        assert_eq!((called(&who("Birch")), hidden(&who("Birch")), hides(|_| true), grows()), ("Birch".into(), false, false, None));
        let worn = wear(Arc::new(c), Some(who("Nordwind")), false);
        assert_eq!((called(&who("Nordwind")), hidden(&who("Nordwind")), hides(|h| h.match_id), hides(|h| h.ranks), grows()), ("You".into(), true, true, false, Some(false)));
        // The same stand-in as on the scoreboard, whichever side they are on.
        let other = called(&who("Birch"));
        assert!(other.starts_with("Player ") && other == names::on_page(&Cfg { hide: Hide { streamer: true, ..Default::default() }, ..Default::default() }, "Birch", false));
        drop(worn);
        assert_eq!(called(&who("Birch")), "Birch");
    }

    #[test]
    fn only_whom_it_is_asked_for_is_hidden() {
        let mut c = Cfg::default();
        let _worn = wear(Arc::new(c.clone()), None, true);
        assert_eq!((called(&who("Rook1")), hides(|_| true), grows()), ("Rook1".into(), false, Some(true)));
        // Somebody on a page may be of either side, so one of the two is enough.
        (c.hide.streamer, c.hide.foes, c.hide.you) = (true, false, false);
        let _worn = wear(Arc::new(c.clone()), Some(who("Nordwind")), true);
        assert_eq!((hidden(&who("Rook1")), called(&who("Nordwind"))), (true, "Nordwind".into()));
        assert!(called(&who("Rook1")).starts_with("Player "));
    }
}
