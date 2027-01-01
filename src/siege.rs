//! Everything Padloom shows over Rainbow Six Siege, and how the parts get along: the damage
//! report, the scoreboard, and the whole tracker over the game. What each may look like and when
//! it may show is in `cfg`; which of them is on screen right now is decided in one place, `show`;
//! where they stand is worked out in `spot`.

#[macro_use]
pub mod cfg;
pub mod after;
pub mod app;
pub mod beside;
pub mod body;
pub mod defuser;
pub mod health;
pub mod editor;
pub mod hand;
pub mod here;
pub mod hover;
pub mod ink;
pub mod keys;
pub mod kit;
pub mod names;
pub mod notes;
pub mod pace;
pub mod presence;
pub mod preview;
pub mod samples;
pub mod show;
pub mod sign;
pub mod sketch;
pub mod spot;
pub mod table;
pub mod windows;

use std::sync::{Arc, Mutex, OnceLock, RwLock};

static NOW: OnceLock<RwLock<Arc<cfg::Cfg>>> = OnceLock::new();

fn cell() -> &'static RwLock<Arc<cfg::Cfg>> {
    NOW.get_or_init(|| RwLock::new(Arc::new(cfg::Cfg::default())))
}

/// The settings as they are now, for the windows over the game.
pub fn now() -> Arc<cfg::Cfg> {
    cell().read().unwrap_or_else(|e| e.into_inner()).clone()
}

type Change = Arc<dyn Fn(&mut cfg::Cfg) + Send + Sync>;

/// What the panels over the game changed of their own settings: where they were dragged to, a
/// column that was sorted by. First what the engine still has to write into the settings it has,
/// then what only holds until Padloom is closed.
static CHANGES: Mutex<Vec<Change>> = Mutex::new(Vec::new());
static HELD: Mutex<Vec<Change>> = Mutex::new(Vec::new());
/// The settings as the engine told them last.
static TOLD: Mutex<Option<cfg::Cfg>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn put(c: cfg::Cfg) {
    *cell().write().unwrap_or_else(|e| e.into_inner()) = Arc::new(c);
}

/// Changes the settings from a panel over the game. It counts at once; `keep` says whether it is
/// written down as well.
pub fn change(keep: bool, f: impl Fn(&mut cfg::Cfg) + Send + Sync + 'static) {
    let mut c = (*now()).clone();
    f(&mut c);
    put(c);
    let mut all = lock(if keep { &CHANGES } else { &HELD });
    if !keep && all.len() > 40 {
        // Dragged about over and over: the last places are the ones that count.
        all.remove(0);
    }
    all.push(Arc::new(f));
}

/// Whether there is anything to write into the settings.
pub fn waiting() -> bool {
    !lock(&CHANGES).is_empty() || show::wished()
}

/// Writes what was changed into the settings, what the keys ask of them too. Says whether there
/// was anything.
pub fn changes(c: &mut cfg::Cfg) -> bool {
    let all = std::mem::take(&mut *lock(&CHANGES));
    let wishes = show::wishes();
    let any = !all.is_empty() || !wishes.is_empty();
    all.into_iter().for_each(|f| f(c));
    for w in wishes {
        match w {
            show::Wish::All => c.general.on = !c.general.on,
            show::Wish::Streamer => c.hide.streamer = !c.hide.streamer,
            show::Wish::Reset => {
                c.place = cfg::Place::default();
                lock(&HELD).clear();
            }
        }
    }
    any
}

/// The settings, told by the engine over and over: costs next to nothing while they stay the
/// same.
pub fn set(c: &cfg::Cfg) {
    let mut told = lock(&TOLD);
    // What a panel changed just now isn't in there yet.
    if told.as_ref() == Some(c) || !lock(&CHANGES).is_empty() {
        return;
    }
    // Where a panel was left for now gives way to a place chosen in the settings.
    let panels = |c: &cfg::Cfg| {
        let mut place = c.place.clone();
        [&mut place.spots].into_iter().chain(place.own.values_mut()).for_each(|s| s.app = Default::default());
        place
    };
    if told.as_ref().is_some_and(|t| panels(t) != panels(c)) {
        lock(&HELD).clear();
    }
    *told = Some(c.clone());
    let mut c = c.clone();
    lock(&HELD).iter().for_each(|f| f(&mut c));
    if *now() != c {
        put(c);
    }
}

/// Tests that touch what there is only one of go one after the other.
#[cfg(test)]
pub(crate) static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_panel_changes_counts_at_once_and_is_kept() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept = cfg::Cfg::default();
        set(&kept);
        change(true, |c| c.looks.report_wide = 400.0);
        assert_eq!(now().looks.report_wide, 400.0);
        // Told of the settings as they were before it is written into them.
        set(&kept);
        assert_eq!(now().looks.report_wide, 400.0);
        assert!(changes(&mut kept) && !changes(&mut kept) && kept.looks.report_wide == 400.0);
        set(&kept);
        // Not to be kept, it holds through other changes and is in no settings.
        change(false, |c| c.looks.report.scale = 1.2);
        kept.hide.streamer = true;
        set(&kept);
        assert_eq!((now().looks.report.scale, now().hide.streamer, kept.looks.report.scale), (1.2, true, 1.0));
        // A place that is chosen in the settings counts more than where a panel was left for now.
        change(false, |c| c.place.spots.report.x = 300.0);
        kept.place.spots.app.x = 5.0;
        set(&kept);
        assert_eq!(now().place.spots.report.x, 300.0);
        kept.place.spots.report.x = 40.0;
        set(&kept);
        assert_eq!(now().place.spots.report.x, 40.0);
        lock(&HELD).clear();
        *lock(&TOLD) = None;
        put(cfg::Cfg::default());
    }
}
