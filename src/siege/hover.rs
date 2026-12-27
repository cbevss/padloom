//! What opens beside a panel when the pointer rests on something, and when that goes: not at
//! once, not while the pointer is on its way there, and not at all once it is pinned.

use super::cfg::Touch;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Open<T> {
    pub what: T,
    pub since: Instant,
    pub pinned: bool,
}

/// Where the pointer is, in any measure, and what of the panels it is on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look<T> {
    pub at: Option<[f32; 2]>,
    /// The thing under it that something opens for.
    pub over: Option<T>,
    /// It is on what opened, or on a tooltip of that.
    pub inside: bool,
    /// Where what opened stands.
    pub beside: Option<[f32; 4]>,
}

pub struct Hover<T> {
    open: Option<Open<T>>,
    /// What the pointer rests on, and since when.
    next: Option<(T, Instant)>,
    /// Since when it is on nothing of ours.
    away: Option<Instant>,
    /// Where it left the thing that is open, and when it last came nearer to what opened.
    left_at: Option<[f32; 2]>,
    nearer: Option<(f32, Instant)>,
}

impl<T> Default for Hover<T> {
    fn default() -> Self {
        Self { open: None, next: None, away: None, left_at: None, nearer: None }
    }
}

/// A pointer on its way that stops for so long wants what is under it after all.
const RESTS: f32 = 0.16;

impl<T: Copy + PartialEq> Hover<T> {
    pub fn open(&self) -> Option<Open<T>> {
        self.open
    }

    pub fn pinned(&self) -> bool {
        self.open.is_some_and(|o| o.pinned)
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }

    pub fn unpin(&mut self) {
        if let Some(o) = &mut self.open {
            o.pinned = false;
        }
    }

    /// Opens something without waiting: a click, a key, or going on from what is open.
    pub fn show(&mut self, what: T, pinned: bool, now: Instant) {
        let since = self.open.map_or(now, |o| o.since);
        *self = Self { open: Some(Open { what, since, pinned }), ..Self::default() };
    }

    /// A click on something: pins it, or lets go of it if it was. Says whether anything changed.
    pub fn click(&mut self, t: &Touch, what: T, now: Instant) -> bool {
        match self.open {
            Some(o) if o.what == what && o.pinned => self.unpin(),
            Some(o) if o.what == what && !t.pin => {
                // With nothing to pin a click opens and shuts, where pointing doesn't.
                if t.hover {
                    return false;
                }
                self.close();
            }
            _ if t.pin || !t.hover => self.show(what, t.pin, now),
            _ => return false,
        }
        true
    }

    /// Looks at the pointer. Says whether what is open is another thing now.
    pub fn step(&mut self, t: &Touch, look: Look<T>, now: Instant) -> bool {
        let was = self.open.map(|o| o.what);
        self.think(t, look, now);
        self.open.map(|o| o.what) != was
    }

    fn think(&mut self, t: &Touch, look: Look<T>, now: Instant) {
        let gone = |since: Instant, ms: f32| now.duration_since(since).as_secs_f32() * 1000.0 >= ms;
        if self.pinned() {
            (self.next, self.away) = (None, None);
            return;
        }
        if look.inside {
            (self.next, self.away, self.left_at, self.nearer) = (None, None, None, None);
            return;
        }
        let opens = look.over.filter(|_| t.hover);
        if let (Some(o), Some(over)) = (self.open, look.over)
            && o.what == over
        {
            (self.next, self.away, self.left_at, self.nearer) = (None, None, look.at, None);
            return;
        }
        // On its way to what is open it may cross other things, as long as it keeps coming.
        if self.open.is_some() && t.safe && self.on_its_way(look, now) {
            (self.next, self.away) = (None, None);
            return;
        }
        match opens {
            Some(over) => {
                self.away = None;
                let since = match self.next {
                    Some((n, since)) if n == over => since,
                    _ => now,
                };
                self.next = Some((over, since));
                if gone(since, t.hover_ms) {
                    self.show(over, false, now);
                    self.left_at = look.at;
                }
            }
            None => {
                self.next = None;
                let since = *self.away.get_or_insert(now);
                if self.open.is_some() && gone(since, t.gone_ms) {
                    self.close();
                }
            }
        }
    }

    fn on_its_way(&mut self, look: Look<T>, now: Instant) -> bool {
        let (Some(at), Some(from), Some([l, top, r, b])) = (look.at, self.left_at, look.beside) else { return false };
        // The side of it that faces the pointer.
        let side = if from[0] >= r { r } else if from[0] <= l { l } else { return false };
        // Between the lines from where it left to that side's two ends, with a little to spare.
        let whole = side - from[0];
        let along = (at[0] - from[0]) / if whole == 0.0 { 1.0 } else { whole };
        let spare = 12.0;
        let (up, down) = (from[1] + (top - from[1]) * along - spare, from[1] + (b - from[1]) * along + spare);
        if !(-0.02..=1.05).contains(&along) || at[1] < up || at[1] > down {
            self.nearer = None;
            return false;
        }
        let far = (side - at[0]).abs();
        match self.nearer {
            Some((was, _)) if far < was - 0.5 => self.nearer = Some((far, now)),
            None => self.nearer = Some((far, now)),
            _ => {}
        }
        self.nearer.is_some_and(|n| now.duration_since(n.1).as_secs_f32() < RESTS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Rows 400 wide with what opens to the left of them.
    struct Table {
        h: Hover<usize>,
        t: Touch,
        now: Instant,
    }

    impl Table {
        fn new() -> Self {
            Self { h: Hover::default(), t: Touch::default(), now: Instant::now() }
        }
        /// The pointer at a place for so long, looked at every 10 ms.
        fn at(&mut self, x: f32, y: f32, ms: u64) {
            for _ in 0..(ms / 10).max(1) {
                self.now += Duration::from_millis(10);
                let over = ((400.0..800.0).contains(&x) && y >= 0.0).then_some((y / 50.0) as usize);
                let beside = self.h.open().map(|_| [0.0, 0.0, 390.0, 500.0]);
                let inside = beside.is_some() && (0.0..390.0).contains(&x) && (0.0..500.0).contains(&y);
                self.h.step(&self.t, Look { at: Some([x, y]), over, inside, beside }, self.now);
            }
        }
        fn open(&self) -> Option<usize> {
            self.h.open().map(|o| o.what)
        }
    }

    #[test]
    fn it_waits_before_it_opens_and_before_it_goes() {
        let mut t = Table::new();
        t.at(600.0, 75.0, 100);
        assert_eq!(t.open(), None);
        t.at(600.0, 75.0, 60);
        assert_eq!(t.open(), Some(1));
        t.at(900.0, 75.0, 150);
        assert_eq!(t.open(), Some(1));
        t.at(900.0, 75.0, 100);
        assert_eq!(t.open(), None);
        // Going over the rows quickly opens none of them.
        for y in 0..10 {
            t.at(600.0, y as f32 * 50.0 + 10.0, 40);
        }
        assert_eq!(t.open(), None);
    }

    #[test]
    fn it_can_be_reached_across_other_rows() {
        let mut t = Table::new();
        t.at(650.0, 25.0, 200);
        // Slanting down to the middle of what opened, over the rows below.
        for n in 1..=26 {
            t.at(650.0 - n as f32 * 10.0, 25.0 + n as f32 * 9.0, 10);
            assert_eq!(t.open(), Some(0), "{n}");
        }
        t.at(200.0, 260.0, 2000);
        assert_eq!(t.open(), Some(0));
        // Resting on another row on the way is wanting that one.
        t.at(600.0, 25.0, 400);
        t.at(560.0, 60.0, 400);
        assert_eq!(t.open(), Some(1));
        // Away from it, the next row opens as usual.
        t.at(700.0, 120.0, 200);
        assert_eq!(t.open(), Some(2));
        t.t.safe = false;
        t.at(650.0, 175.0, 200);
        for n in 1..=10 {
            t.at(650.0 - n as f32 * 10.0, 175.0 + n as f32 * 9.0, 40);
        }
        assert_ne!(t.open(), Some(3));
    }

    #[test]
    fn pinned_it_stays() {
        let mut t = Table::new();
        t.at(600.0, 25.0, 200);
        assert!(t.h.click(&t.t, 0, t.now) && t.h.pinned());
        t.at(600.0, 175.0, 900);
        t.at(900.0, 900.0, 900);
        assert_eq!(t.open(), Some(0));
        // A click on another takes its place, and another on that one lets go.
        assert!(t.h.click(&t.t, 2, t.now) && t.h.pinned() && t.open() == Some(2));
        assert!(t.h.click(&t.t, 2, t.now) && !t.h.pinned());
        t.at(900.0, 900.0, 300);
        assert_eq!(t.open(), None);
        // By clicks alone.
        (t.t.hover, t.t.pin) = (false, false);
        t.at(600.0, 25.0, 900);
        assert_eq!(t.open(), None);
        t.h.click(&t.t, 0, t.now);
        t.at(600.0, 25.0, 900);
        assert_eq!(t.open(), Some(0));
        t.h.click(&t.t, 0, t.now);
        assert_eq!(t.open(), None);
    }
}
