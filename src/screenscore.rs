//! The score, read off the screen. For games that give out no score of their own, Padloom looks
//! at two small parts of the screen the game is on, the ones the user drew round each team's
//! number, and reads the digits with the text reader built into Windows. A game that shows its
//! score in more than one place has them looked at in turn. It only looks: the game is not
//! touched, and nothing it sees is saved or sent anywhere.

use crate::model::{Area, ScoreAreas, ScorePlace};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

/// A picture: red, green, blue, alpha for each dot, row after row.
#[derive(Clone, PartialEq, Debug)]
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

/// A picture of the whole screen the game was on, to draw the two areas over.
pub struct Still {
    pub id: u64,
    pub shot: Shot,
    /// The game that was running when it was taken.
    pub game: Option<String>,
}

/// How soon a number just read is looked at again, to see it twice before it counts.
const EVERY: Duration = Duration::from_millis(1500);
/// How often the screen is looked at when a game is watched live, while its score is showing and
/// while it isn't.
const LIVE: Duration = Duration::from_millis(300);
const LIVE_WAITING: Duration = Duration::from_millis(600);
/// How long what was read of a box watched live is good for, when nothing about it changes.
const LIVE_GOOD: Duration = Duration::from_secs(10);
/// How often a game's clock is looked at.
const CLOCK_EVERY: Duration = Duration::from_secs(3);
/// How tall a number is made before it is read: small digits read badly.
const READ_HEIGHT: usize = 72;
/// How many times the number is laid side by side: one digit alone is often read as nothing.
const COPIES: usize = 5;

static WANT: Mutex<Option<ScoreAreas>> = Mutex::new(None);
/// The game, the score read from it, and which of its places that was in.
static NOW: Mutex<Option<(String, [u32; 2], usize)>> = Mutex::new(None);
static CLOCK: Mutex<Option<(String, Clock, Instant)>> = Mutex::new(None);
static STILL: Mutex<Option<Arc<Still>>> = Mutex::new(None);
static TAKE_AT: Mutex<Option<Instant>> = Mutex::new(None);
static CHECK: Mutex<Option<[Area; 3]>> = Mutex::new(None);
static CHECKED: Mutex<Option<(u64, [Area; 3], Checked)>> = Mutex::new(None);

/// What was read in the picture taken: your number, theirs, and the clock.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Checked {
    pub score: [Option<u32>; 2],
    pub clock: Option<Clock>,
}
static TROUBLE: Mutex<Option<String>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Says what to read: the areas of the game running, or nothing. Called often; costs nothing.
pub fn sync(areas: Option<ScoreAreas>) {
    let areas = areas.filter(ScoreAreas::is_ready);
    if areas.is_some() {
        start();
    }
    let mut now = lock(&NOW);
    if now.as_ref().map(|n| &n.0) != areas.as_ref().map(|a| &a.game) {
        *now = None;
        *lock(&CLOCK) = None;
    }
    *lock(&WANT) = areas;
}

/// The score last read from the game running, yours first.
pub fn current() -> Option<[u32; 2]> {
    lock(&NOW).as_ref().map(|n| n.1)
}

/// Which of the game's places that score was read in, counted from 0.
pub fn current_place() -> Option<usize> {
    lock(&NOW).as_ref().map(|n| n.2)
}

/// The first place where both numbers are there, and what they are. A place showing only one
/// of them, or neither, is passed over: the game is showing its score somewhere else.
fn score_in(places: &[ScorePlace], mut number: impl FnMut(Area) -> Option<u32>) -> Option<(usize, [u32; 2])> {
    places.iter().enumerate().filter(|(_, p)| p.has_score()).find_map(|(i, p)| Some((i, [number(p.mine)?, number(p.theirs)?])))
}

/// The clock from the first place where there is one.
fn clock_in(places: &[ScorePlace], mut clock: impl FnMut(Area) -> Option<Clock>) -> Option<Clock> {
    places.iter().filter(|p| p.clock.is_set()).find_map(|p| clock(p.clock))
}

/// The game's clock as last read, while that was a moment ago.
pub fn current_clock() -> Option<Clock> {
    lock(&CLOCK).as_ref().filter(|c| c.2.elapsed() < Duration::from_secs(12)).map(|c| c.1)
}

/// Takes a picture of the screen in front after `wait`, for the areas to be drawn on.
pub fn take_picture_in(wait: Duration) {
    start();
    *lock(&TAKE_AT) = Some(Instant::now() + wait);
}

/// A picture of the game alone: its own window as the game draws it, with nothing that stands
/// over it on the desktop. Where Windows cannot give that, the screen where the game is, as
/// long as the game is what is in front.
pub fn game_picture() -> Option<Shot> {
    crate::platform::game_window()
        .and_then(screen::window_picture)
        .or_else(|| crate::platform::foreground_is_game().then(|| screen::window_in_front().or_else(screen::monitor_in_front).and_then(screen::grab)).flatten())
}

/// The inside of the window in front as it stands on the desktop now.
pub fn window_shot() -> Option<Shot> {
    screen::grab(screen::window_in_front()?)
}

/// Forgets the picture taken, so a new one is asked for.
pub fn forget_still() {
    *lock(&STILL) = None;
}

/// Seconds left before the picture is taken, while one is on its way.
pub fn picture_in() -> Option<f32> {
    lock(&TAKE_AT).map(|t| t.saturating_duration_since(Instant::now()).as_secs_f32())
}

pub fn still() -> Option<Arc<Still>> {
    lock(&STILL).clone()
}

/// Asks what the reader makes of these areas of the picture taken: your number, theirs, the
/// clock. Called often.
pub fn check(areas: [Area; 3]) {
    *lock(&CHECK) = Some(areas);
}

/// What was read in the picture taken, for those areas.
pub fn checked(areas: [Area; 3]) -> Option<Checked> {
    let id = still()?.id;
    lock(&CHECKED).as_ref().filter(|c| c.0 == id && c.1 == areas).map(|c| c.2)
}

/// Dev aid, for test pictures of the page: reads the areas of a picture there and then.
pub fn check_now(shot: &Shot, areas: [Area; 3]) -> Checked {
    let Ok(reader) = Reader::new() else { return Checked::default() };
    let number = |a: Area| a.is_set().then(|| crop(shot, a)).and_then(|s| reader.number(&s));
    Checked { score: [number(areas[0]), number(areas[1])], clock: areas[2].is_set().then(|| crop(shot, areas[2])).and_then(|s| reader.clock(&s)) }
}

/// Dev aid: a picture file put up as the picture taken of a game, for test pictures of the page.
pub fn set_still(path: &str, game: &str) {
    if let Ok(img) = image::open(path) {
        let img = img.to_rgba8();
        *lock(&STILL) = Some(Arc::new(Still { id: 1, shot: Shot { w: img.width() as usize, h: img.height() as usize, rgba: img.into_raw() }, game: Some(game.to_string()) }));
    }
}

/// Why nothing can be read at all, such as Windows having no text reader installed.
pub fn trouble() -> Option<String> {
    lock(&TROUBLE).clone()
}

fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-screen-score".into()).spawn(run);
    });
}

fn run() {
    let reader = match Reader::new() {
        Ok(r) => r,
        Err(e) => {
            *lock(&TROUBLE) = Some(e);
            return;
        }
    };
    let mut looked = Instant::now() - EVERY;
    // A score counts once it has been read the same twice running.
    let mut last: Option<[u32; 2]> = None;
    let mut settled = true;
    let mut clock_before: Option<(Clock, Instant)> = None;
    let mut clock_looked = Instant::now() - CLOCK_EVERY;
    let mut known = Known::default();
    // Whether the last look found a score at all.
    let mut showing = false;
    let mut live = false;
    let mut next_id = 1u64;
    loop {
        std::thread::sleep(Duration::from_millis(if live { 100 } else { 200 }));
        let due = lock(&TAKE_AT).is_some_and(|t| Instant::now() >= t);
        if due {
            *lock(&TAKE_AT) = None;
            if let Some(shot) = game_picture() {
                *lock(&STILL) = Some(Arc::new(Still { id: next_id, shot, game: crate::platform::running_game() }));
                next_id += 1;
            }
        }
        let ask = *lock(&CHECK);
        if let (Some(areas), Some(still)) = (ask, still()) {
            let done = lock(&CHECKED).as_ref().is_some_and(|c| c.0 == still.id && c.1 == areas);
            if !done {
                let number = |a: Area| a.is_set().then(|| crop(&still.shot, a)).and_then(|s| reader.number(&s));
                let read = Checked { score: [number(areas[0]), number(areas[1])], clock: areas[2].is_set().then(|| crop(&still.shot, areas[2])).and_then(|s| reader.clock(&s)) };
                *lock(&CHECKED) = Some((still.id, areas, read));
            }
        }
        let want = lock(&WANT).clone();
        let Some(want) = want else {
            last = None;
            clock_before = None;
            settled = true;
            live = false;
            known = Known::default();
            continue;
        };
        live = want.live;
        // The game's own wait between looks; a number not yet seen twice is checked again sooner.
        let wait = if settled { Duration::from_secs_f32(want.every_secs.clamp(*ScoreAreas::EVERY.start(), *ScoreAreas::EVERY.end())) } else { EVERY };
        let places = want.places();
        let has_clock = places.iter().any(|p| p.clock.is_set());
        // A clock moves all the time: it is looked at every few seconds whatever the score's wait.
        let wait = if has_clock { wait.min(CLOCK_EVERY) } else { wait };
        let wait = if !live { wait } else if showing { LIVE } else { LIVE_WAITING };
        if looked.elapsed() < wait || !crate::platform::foreground_is_game() {
            continue;
        }
        looked = Instant::now();
        // The game's own window is what the boxes were drawn on: one that fills its screen
        // has the screen's place, one in a window its own.
        let Some(mon) = screen::window_in_front().or_else(screen::monitor_in_front) else { continue };
        if has_clock && (!live || clock_looked.elapsed() >= CLOCK_EVERY) {
            clock_looked = Instant::now();
            let read = clock_in(&places, |a| screen::grab(within(mon, a)).and_then(|s| reader.clock(&s)));
            // A clock counts once it follows on from the one read before: the same, or as far
            // on (up or down) as the time between the two looks. One misread digit does not.
            let follows = |was: &(Clock, Instant), now: Clock| {
                let (moved, passed) = ((was.0.secs as f32 - now.secs as f32).abs(), was.1.elapsed().as_secs_f32());
                was.0.overtime == now.overtime && moved <= passed + 2.0
            };
            if let Some(now) = read {
                if clock_before.as_ref().is_some_and(|was| follows(was, now)) && lock(&WANT).as_ref().is_some_and(|w| w.game == want.game) {
                    *lock(&CLOCK) = Some((want.game.clone(), now, Instant::now()));
                }
                clock_before = Some((now, Instant::now()));
            }
        }
        let read = score_in(&places, |a| {
            let shot = screen::grab(within(mon, a))?;
            if live { known.number(a, &shot, |found| reader.number_in(found)) } else { reader.number(&shot) }
        });
        showing = read.is_some();
        let Some((place, pair)) = read else {
            settled = true;
            continue;
        };
        settled = last == Some(pair);
        if settled {
            let mut now = lock(&NOW);
            // Only if this game is still the one wanted.
            if lock(&WANT).as_ref().is_some_and(|w| w.game == want.game) {
                *now = Some((want.game.clone(), pair, place));
            }
        }
        last = Some(pair);
    }
}

/// What was read of each box watched live. Looking is cheap and reading is not: the text reader
/// is only asked again when the digits in a box have changed.
#[derive(Default)]
struct Known(Vec<Seen>);

/// A box, the digits in it as they stood out from the ground, the number they were read as, and
/// when that was.
struct Seen {
    area: Area,
    ink: Vec<bool>,
    number: Option<u32>,
    at: Instant,
}

impl Known {
    fn number(&mut self, area: Area, shot: &Shot, read: impl FnOnce(&[Found]) -> Option<u32>) -> Option<u32> {
        if shot.w < 2 || shot.h < 2 {
            return None;
        }
        let found = looks(shot, false);
        // Nothing standing out is no number, and there is nothing to read.
        let ink = &found.first()?.ink;
        if let Some(seen) = self.0.iter().find(|s| s.area == area && s.at.elapsed() < LIVE_GOOD && same_ink(&s.ink, ink)) {
            return seen.number;
        }
        let number = read(&found);
        self.0.retain(|s| s.area != area);
        self.0.push(Seen { area, ink: ink.clone(), number, at: Instant::now() });
        number
    }
}

/// Whether two pictures' digits are the same ones. The rims of still digits shimmer a little as
/// the game moves behind them; another digit moves far more of the ink than that.
fn same_ink(a: &[bool], b: &[bool]) -> bool {
    let ink = a.iter().filter(|&&i| i).count();
    a.len() == b.len() && a.iter().zip(b).filter(|(a, b)| a != b).count() * 100 <= ink * 5
}

/// The dots an area covers on a screen at (left, top) of the size given: [x, y, w, h].
fn within(mon: [i32; 4], a: Area) -> [i32; 4] {
    let (w, h) = (mon[2] as f32, mon[3] as f32);
    [mon[0] + (a.x * w).round() as i32, mon[1] + (a.y * h).round() as i32, ((a.w * w).round() as i32).max(2), ((a.h * h).round() as i32).max(2)]
}

/// The part of a picture an area covers.
pub fn crop(shot: &Shot, a: Area) -> Shot {
    let [x, y, w, h] = within([0, 0, shot.w as i32, shot.h as i32], a);
    let x = (x.max(0) as usize).min(shot.w.saturating_sub(1));
    let y = (y.max(0) as usize).min(shot.h.saturating_sub(1));
    let w = (w as usize).min(shot.w - x);
    let h = (h as usize).min(shot.h - y);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        rgba.extend_from_slice(&shot.rgba[(row * shot.w + x) * 4..(row * shot.w + x + w) * 4]);
    }
    Shot { w, h, rgba }
}

/// The game's clock as read off the screen: what it shows in seconds, and whether a plus stands
/// before it, as games mark overtime.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Clock {
    pub secs: u32,
    pub overtime: bool,
}

impl Clock {
    /// As a game shows it: "4:12", or "+0:32" in overtime.
    pub fn text(&self) -> String {
        format!("{}{}:{:02}", if self.overtime { "+" } else { "" }, self.secs / 60, self.secs % 60)
    }
}

/// A picture grown to the height numbers read well at, as grey dots.
fn grown(shot: &Shot) -> (Vec<u8>, usize, usize) {
    let grey: Vec<u8> = shot.rgba.chunks_exact(4).map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8).collect();
    let by = (READ_HEIGHT as f32 / shot.h.max(1) as f32).clamp(1.0, 12.0);
    let (w, h) = (((shot.w as f32 * by) as usize).max(1), ((shot.h as f32 * by) as usize).max(1));
    let big = image::GrayImage::from_raw(shot.w as u32, shot.h as u32, grey).map(|g| image::imageops::resize(&g, w as u32, h as u32, image::imageops::FilterType::CatmullRom).into_raw()).unwrap_or_else(|| vec![255; w * h]);
    (big, w, h)
}

/// What stands along one line of a picture, before any of it is read: the line itself, its ink
/// at reading size, and the separate pieces the ink falls into, from left to right.
struct Along {
    part: Shot,
    ink: Vec<bool>,
    bw: usize,
    bh: usize,
    pieces: Vec<(usize, usize)>,
}

/// None when fewer than two things stand on the line.
fn along(shot: &Shot, [x, y, w, h]: [f32; 4]) -> Option<Along> {
    let share = |v: f32, of: usize| (v / of as f32).clamp(0.0, 1.0);
    let part = crop(shot, Area { x: share(x, shot.w), y: share(y, shot.h), w: share(w, shot.w), h: share(h, shot.h) });
    if part.w < 8 || part.h < 6 {
        return None;
    }
    let (big, bw, bh) = grown(&part);
    // Each stretch against its own ground: beside a scoreboard's dark panel is the bright game.
    let mut ink = vec![false; bw * bh];
    for from in (0..bw).step_by(bh * 2) {
        let to = (from + bh * 2).min(bw);
        let stretch: Vec<u8> = (0..bh).flat_map(|r| big[r * bw + from..r * bw + to].iter().copied()).collect();
        for (i, on) in ink_of(&stretch, true).into_iter().flatten().enumerate() {
            ink[i / (to - from) * bw + from + i % (to - from)] = on;
        }
    }
    // The pieces along the line: runs of columns with ink, near ones taken together.
    let full: Vec<usize> = (0..bw).map(|c| (0..bh).filter(|r| ink[r * bw + c]).count()).collect();
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for c in (0..bw).filter(|c| (1..bh * 9 / 10).contains(&full[*c])) {
        match pieces.last_mut() {
            Some(p) if c - p.1 <= bh / 4 => p.1 = c,
            _ => pieces.push((c, c)),
        }
    }
    // A letter stands clear of the line's upper and lower edge; what runs through is no letter.
    let clear = |p: &(usize, usize)| (p.0..=p.1).all(|c| !ink[c] || !ink[(bh - 1) * bw + c]);
    pieces.retain(|p| p.1 - p.0 >= bh / 16 && clear(p));
    if pieces.len() < 2 || pieces.len() > 60 {
        return None;
    }
    Some(Along { part, ink, bw, bh, pieces })
}

/// Whether separate things stand along a line of a picture, as the figures of a table's row do.
pub fn has_marks(shot: &Shot, at: [f32; 4]) -> bool {
    along(shot, at).is_some()
}

/// The dots that stand out from the ground they are on: the lighter ones, or the darker ones.
/// The ground is what most of the picture is; what stands out is taken by how far it is from
/// that, so a number is found on any colour, and a glow or a pattern behind it is left out.
fn ink_of(big: &[u8], light: bool) -> Option<Vec<bool>> {
    let mut sorted = big.to_vec();
    sorted.sort_unstable();
    let ground = sorted[sorted.len() / 2] as i32;
    let off: Vec<i32> = big.iter().map(|&v| if light { v as i32 - ground } else { ground - v as i32 }.max(0)).collect();
    let mut by_size = off.clone();
    by_size.sort_unstable();
    let top = by_size[by_size.len() * 99 / 100];
    if top < 60 {
        return None;
    }
    let cut = (top * 5 / 8).max(36);
    Some(off.iter().map(|&o| o > cut).collect())
}

/// One joined-up shape of ink: the box it fills, how many dots it has, and whether it runs
/// into the edge of the picture.
#[derive(Clone, Copy, Debug)]
struct Glyph {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    n: usize,
    edge: bool,
}

impl Glyph {
    fn w(&self) -> usize {
        self.x1 - self.x0 + 1
    }
    fn h(&self) -> usize {
        self.y1 - self.y0 + 1
    }
    fn holds(&self, o: &Glyph) -> bool {
        o.x0 >= self.x0 && o.x1 <= self.x1 && o.y0 >= self.y0 && o.y1 <= self.y1
    }
}

/// The shapes in a picture's ink, and for every dot which shape it belongs to (0 for none,
/// otherwise the shape's place in the list plus one).
fn glyphs(ink: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<Glyph>) {
    let mut of = vec![0u32; w * h];
    let mut found = Vec::new();
    let mut todo = Vec::new();
    for start in 0..w * h {
        if !ink[start] || of[start] != 0 {
            continue;
        }
        let id = found.len() as u32 + 1;
        let mut g = Glyph { x0: w, y0: h, x1: 0, y1: 0, n: 0, edge: false };
        of[start] = id;
        todo.push(start);
        while let Some(at) = todo.pop() {
            let (x, y) = (at % w, at / w);
            g.x0 = g.x0.min(x);
            g.x1 = g.x1.max(x);
            g.y0 = g.y0.min(y);
            g.y1 = g.y1.max(y);
            g.n += 1;
            g.edge |= x == 0 || y == 0 || x == w - 1 || y == h - 1;
            for (dx, dy) in [(-1i32, -1i32), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let n = ny as usize * w + nx as usize;
                if ink[n] && of[n] == 0 {
                    of[n] = id;
                    todo.push(n);
                }
            }
        }
        found.push(g);
    }
    (of, found)
}

/// Whether a shape is a nought drawn as a hollow box, as some game fonts draw it: ink along
/// most of each of its four sides and nothing in its middle. No other digit is that, and
/// Windows reads a thin one as a letter or as nothing.
fn boxed_nought(of: &[u32], w: usize, id: u32, g: &Glyph) -> bool {
    if g.w() < 6 || g.h() < 8 {
        return false;
    }
    let mine = |x: usize, y: usize| of[y * w + x] == id;
    let (bw, bh) = ((g.w() * 3 / 20).max(1), (g.h() * 3 / 20).max(1));
    let across = |ys: std::ops::Range<usize>| (g.x0..=g.x1).filter(|&x| ys.clone().any(|y| mine(x, y))).count() * 4 >= g.w() * 3;
    let down = |xs: std::ops::Range<usize>| (g.y0..=g.y1).filter(|&y| xs.clone().any(|x| mine(x, y))).count() * 4 >= g.h() * 3;
    let sides = across(g.y0..g.y0 + bh) && across(g.y1 + 1 - bh..g.y1 + 1) && down(g.x0..g.x0 + bw) && down(g.x1 + 1 - bw..g.x1 + 1);
    let middle = (g.y0 + g.h() / 4..=g.y1 - g.h() / 4).all(|y| (g.x0 + g.w() / 4..=g.x1 - g.w() / 4).all(|x| !mine(x, y)));
    sides && middle
}

/// Whether a shape is a nought with a stroke through it, as many game fonts draw it: a ring
/// whose inside is cut in two side by side. No other digit is that (an 8 has one hole above
/// the other), and Windows reads it as nothing at all.
fn struck_nought(of: &[u32], w: usize, h: usize, id: u32, g: &Glyph) -> bool {
    // The shape with a dot of room all round, flooded from outside: what the flood cannot
    // reach is a hole.
    let (lw, lh) = (g.w() + 2, g.h() + 2);
    let solid = |lx: usize, ly: usize| -> bool {
        let (x, y) = (g.x0 as i64 + lx as i64 - 1, g.y0 as i64 + ly as i64 - 1);
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && of[y as usize * w + x as usize] == id
    };
    let mut seen = vec![0u8; lw * lh];
    let flood = |seen: &mut Vec<u8>, start: usize, mark: u8| -> [usize; 5] {
        let mut b = [lw, lh, 0, 0, 0];
        let mut todo = vec![start];
        seen[start] = mark;
        while let Some(at) = todo.pop() {
            let (x, y) = (at % lw, at / lw);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y), b[4] + 1];
            for (dx, dy) in [(0i32, -1i32), (-1, 0), (1, 0), (0, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= lw as i32 || ny >= lh as i32 {
                    continue;
                }
                let n = ny as usize * lw + nx as usize;
                if seen[n] == 0 && !solid(nx as usize, ny as usize) {
                    seen[n] = mark;
                    todo.push(n);
                }
            }
        }
        b
    };
    flood(&mut seen, 0, 1);
    let mut holes = Vec::new();
    for at in 0..lw * lh {
        if seen[at] == 0 && !solid(at % lw, at / lw) {
            let b = flood(&mut seen, at, 2);
            if b[4] * 50 >= g.w() * g.h() {
                holes.push(b);
            }
        }
    }
    let [a, b] = holes.as_slice() else { return false };
    let both = (a[3].min(b[3]) as f32 - a[1].max(b[1]) as f32 + 1.0).max(0.0);
    both >= 0.35 * g.h() as f32
}

/// What was found in a picture for one way of looking at it (light ink, or dark).
struct Found {
    /// The ink to read, the size of the picture: the digits alone, a struck nought drawn as a
    /// plain one.
    ink: Vec<bool>,
    w: usize,
    h: usize,
    /// Whether the digits stood clear of the edge of the picture.
    clean: bool,
    /// How tall the tallest digit is.
    tall: usize,
    /// How many digits there are, how many of them stand before the colon, and whether a
    /// plus stands before them all. Only a clock has these.
    digits: usize,
    /// Which of the digits have the shape of a 7.
    sevens: Vec<bool>,
    before_colon: Option<usize>,
    plus: bool,
}

/// The digits in a picture's ink. Shapes cut off by the edge of the picture are left out when
/// others stand clear of it: they are the frame, or the clock beside a score spilling in. For a
/// clock the colon and a plus are found too, and left out of what is read.
fn find(big: &[u8], w: usize, h: usize, light: bool, clock: bool) -> Option<Found> {
    let ink = ink_of(big, light)?;
    let (of, all) = glyphs(&ink, w, h);
    let least = if clock { h / 12 } else { h / 4 };
    let big_enough = |g: &Glyph| g.n >= 6 && g.h() >= least.max(3);
    let ids: Vec<usize> = (0..all.len()).filter(|&i| big_enough(&all[i])).collect();
    let clear: Vec<usize> = ids.iter().copied().filter(|&i| !all[i].edge).collect();
    let clean = !clear.is_empty();
    let pool = if clean { clear } else { ids };
    // A plus is known by its shape: a cross, with nothing in its corners.
    let cross = |i: usize| -> bool {
        let g = &all[i];
        let shape = g.w() as f32 / g.h() as f32;
        if !clock || !(0.6..=1.8).contains(&shape) || g.w() < 5 || g.h() < 5 {
            return false;
        }
        let mine = |x: usize, y: usize| of[y * w + x] == i as u32 + 1;
        let (cw, ch) = ((g.w() / 4).max(1), (g.h() / 4).max(1));
        let corners = [(g.x0, g.y0), (g.x1 + 1 - cw, g.y0), (g.x0, g.y1 + 1 - ch), (g.x1 + 1 - cw, g.y1 + 1 - ch)];
        let empty = corners.iter().all(|&(cx, cy)| (cy..cy + ch).all(|y| (cx..cx + cw).all(|x| !mine(x, y))));
        let (mx, my) = ((g.x0 + g.x1) / 2, (g.y0 + g.y1) / 2);
        empty && (g.x0..=g.x1).filter(|&x| mine(x, my)).count() * 10 >= g.w() * 8 && (g.y0..=g.y1).filter(|&y| mine(mx, y)).count() * 10 >= g.h() * 8
    };
    let crosses: Vec<usize> = pool.iter().copied().filter(|&i| cross(i)).collect();
    let tall = pool.iter().filter(|i| !crosses.contains(i)).map(|&i| all[i].h()).max()?;
    // Half the tallest and over is a digit: some fonts draw 0, 1 and 2 shorter than 6 and 8.
    let digit_h = tall as f32 * 0.5;
    let mut tall_ones: Vec<usize> = pool.iter().copied().filter(|i| !crosses.contains(i) && all[*i].h() as f32 >= digit_h).collect();
    // A shape inside another's box is part of it: the dot in a dotted nought.
    let whole = tall_ones.clone();
    tall_ones.retain(|&i| !whole.iter().any(|&o| o != i && all[o].holds(&all[i]) && all[o].n > all[i].n));
    tall_ones.sort_by_key(|&i| all[i].x0);
    // Some fonts draw a digit in pieces, one above another: pieces that share their place
    // along the row are one digit.
    let mut digits: Vec<(Vec<usize>, Glyph)> = Vec::new();
    for i in tall_ones {
        let g = all[i];
        match digits.last_mut() {
            Some((ids, d)) if (d.x1.min(g.x1) as i64 - d.x0.max(g.x0) as i64 + 1) * 2 > d.w().min(g.w()) as i64 => {
                ids.push(i);
                *d = Glyph { x0: d.x0.min(g.x0), y0: d.y0.min(g.y0), x1: d.x1.max(g.x1), y1: d.y1.max(g.y1), n: d.n + g.n, edge: d.edge || g.edge };
            }
            _ => digits.push((vec![i], g)),
        }
    }
    // Digits stand in a row: one well above or below the tallest is something else.
    let lead = digits.iter().map(|(_, d)| *d).max_by_key(|d| d.h())?;
    digits.retain(|(_, d)| {
        let mid = (d.y0 + d.y1) / 2;
        mid >= lead.y0 && mid <= lead.y1
    });
    let most = if clock { 4 } else { 3 };
    if digits.is_empty() || digits.len() > most {
        return None;
    }
    let (mut before_colon, mut plus) = (None, false);
    if clock {
        let small: Vec<usize> = pool.iter().copied().filter(|i| !crosses.contains(i) && !digits.iter().any(|(ids, d)| ids.contains(i) || d.holds(&all[*i]))).collect();
        let mid_x = |g: &Glyph| (g.x0 + g.x1) as f32 / 2.0;
        // The colon: two small dots, one above the other.
        let colon = small.iter().find_map(|&a| {
            small.iter().find(|&&b| b != a && (mid_x(&all[a]) - mid_x(&all[b])).abs() <= 0.25 * tall as f32 && all[b].y0 > all[a].y1 && (all[a].h() as f32) < 0.45 * tall as f32 && (all[b].h() as f32) < 0.45 * tall as f32).map(|_| a)
        });
        if let Some(a) = colon {
            before_colon = Some(digits.iter().filter(|(_, d)| mid_x(d) < mid_x(&all[a])).count());
        }
        // The plus stands before the first digit.
        plus = crosses.iter().any(|&i| mid_x(&all[i]) < mid_x(&digits[0].1));
        // Anything else of a size beside the digits is one that was not made out: better no
        // clock than one with a digit missing.
        let dots = |i: usize| (all[i].h() as f32) < 0.45 * tall as f32 && (all[i].w() as f32) < 0.45 * tall as f32;
        if small.iter().any(|&i| !dots(i) && all[i].h() as f32 >= 0.3 * tall as f32) {
            return None;
        }
    }
    let mut ink = vec![false; w * h];
    for (ids, g) in &digits {
        let zero = if ids.len() == 1 && (struck_nought(&of, w, h, ids[0] as u32 + 1, g) || boxed_nought(&of, w, ids[0] as u32 + 1, g)) { font_glyph('0', g.h()) } else { None };
        for y in g.y0..=g.y1 {
            for x in g.x0..=g.x1 {
                match &zero {
                    Some((dots, zw)) => ink[y * w + x] = dots[(y - g.y0) * zw + ((x - g.x0) * zw / g.w()).min(zw - 1)],
                    None => ink[y * w + x] |= of[y * w + x] != 0 && ids.contains(&(of[y * w + x] as usize - 1)),
                }
            }
        }
    }
    // Windows reads the 7 of some heavy fonts as a 1. A 7 is known by its shape: a bar right
    // across the top, and a narrow foot under its left or middle (a 1 stands under its right).
    let sevens = digits
        .iter()
        .map(|(_, g)| {
            // How wide the ink is in some rows, and where its middle is, as shares of 100 of the digit's width.
            let span = |rows: std::ops::RangeInclusive<usize>| -> (usize, usize) {
                let xs: Vec<usize> = (g.x0..=g.x1).filter(|&x| rows.clone().any(|y| ink[y * w + x])).collect();
                xs.last().map_or((0, 0), |l| ((l - xs[0] + 1) * 100 / g.w(), ((l + xs[0]) / 2 - g.x0) * 100 / g.w()))
            };
            let part = (g.h() / 7).max(1);
            let (top, foot) = (span(g.y0..=g.y0 + part - 1), span(g.y1 + 1 - part..=g.y1));
            g.h() >= 8 && top.0 >= 80 && foot.0 <= 60 && foot.1 <= 55 && g.w() * 100 >= g.h() * 28
        })
        .collect();
    Some(Found { ink, w, h, clean, tall, digits: digits.len(), sevens, before_colon, plus })
}

/// The ways of looking at a picture that found digits, the likeliest first: digits standing
/// clear of the edge before ones cut by it, then the taller.
fn looks(shot: &Shot, clock: bool) -> Vec<Found> {
    let (big, w, h) = grown(shot);
    let mut found: Vec<Found> = [true, false].into_iter().filter_map(|light| find(&big, w, h, light, clock)).collect();
    found.sort_by_key(|f| (!f.clean, std::cmp::Reverse(f.tall)));
    found
}

/// Digits made ready to read: only they are kept, black on white, laid side by side `COPIES`
/// times with a mark between. Gives grey dots, and the size.
fn lay_out(ink: &[bool], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    // Only the digits themselves are kept: the rows and columns with ink in them.
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| ink[y * w + x])).collect();
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| ink[y * w + x])).collect();
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) = (cols.first(), cols.last(), rows.first(), rows.last()) else { return (vec![255; 4], 2, 2) };
    let (gw, gh) = (x1 - x0 + 1, y1 - y0 + 1);
    // Between the copies stands an 8 Padloom draws itself. Windows reads a run of mixed digits
    // far better than one digit said over, a lone "1" above all.
    let mark = font_glyph(MARK, gh);
    let mw = mark.as_ref().map_or(0, |m| m.1);
    let gap = (gh as f32 * 0.15) as usize;
    let pad = (gh as f32 * 0.6) as usize;
    let step = gw + gap + if mw > 0 { mw + gap } else { 0 };
    let (tw, th) = (COPIES * step + mw + 2 * pad, gh + 2 * pad);
    let mut out = vec![255u8; tw * th];
    for y in 0..gh {
        if let Some((dots, _)) = &mark {
            for x in (0..mw).filter(|x| dots[y * mw + x]) {
                for c in 0..=COPIES {
                    out[(y + pad) * tw + pad + c * step + x] = 0;
                }
            }
        }
        let from = pad + if mw > 0 { mw + gap } else { 0 };
        for x in (0..gw).filter(|x| ink[(y + y0) * w + x + x0]) {
            for c in 0..COPIES {
                out[(y + pad) * tw + from + c * step + x] = 0;
            }
        }
    }
    (out, tw, th)
}

/// A number's picture made ready to read, as the reader will first look at it.
pub fn prepare(shot: &Shot) -> (Vec<u8>, usize, usize) {
    match looks(shot, false).first() {
        Some(f) => lay_out(&f.ink, f.w, f.h),
        None => (vec![255; 4], 2, 2),
    }
}

/// The digit that stands between the copies.
const MARK: char = '8';

/// A digit drawn `h` dots tall in a font every Windows has: its ink, row after row, and its
/// width. None when no such font is there; the copies then stand alone.
fn font_glyph(c: char, h: usize) -> Option<(Vec<bool>, usize)> {
    use ab_glyph::{Font, FontVec, PxScale};
    static FONT: std::sync::OnceLock<Option<FontVec>> = std::sync::OnceLock::new();
    let font = FONT
        .get_or_init(|| {
            let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
            ["arialbd.ttf", "segoeuib.ttf", "arial.ttf"].iter().find_map(|f| FontVec::try_from_vec(std::fs::read(dir.join(f)).ok()?).ok())
        })
        .as_ref()?;
    // Drawn once to see how tall it comes out, then again at the height wanted.
    let tall = font.outline_glyph(font.glyph_id(c).with_scale(PxScale::from(100.0)))?.px_bounds().height();
    let glyph = font.outline_glyph(font.glyph_id(c).with_scale(PxScale::from(100.0 * h as f32 / tall)))?;
    let b = glyph.px_bounds();
    let w = (b.width().ceil() as usize).max(1);
    let mut dots = vec![false; w * h];
    glyph.draw(|x, y, cover| {
        if cover > 0.5 && (x as usize) < w && (y as usize) < h && h > 0 {
            dots[y as usize * w + x as usize] = true;
        }
    });
    Some((dots, w))
}

/// The digits in what was read off the copies laid side by side, when there are no more than
/// `most` of them. Letters often mistaken for digits are taken as those digits; anything else
/// is no number.
pub fn digits_in(words: &[String], most: usize) -> Option<String> {
    let digits = |w: &str| -> Option<String> {
        // Specks read as marks (a stray ' or .) are not part of the number.
        let s: String = w.chars().filter(|c| !matches!(c, '\'' | '.' | ',' | '`' | '"' | '-' | '_' | ':' | ';')).map(|c| match c { 'O' | 'o' | 'D' | 'Q' | 'ø' | 'Ø' | 'Ü' | 'ü' | 'U' | '□' | '口' | 'ロ' => '0', 'I' | 'l' | '|' | 'i' | '!' => '1', 'S' | 's' => '5', 'B' => '8', 'Z' | 'z' => '2', c => c }).collect();
        s.chars().all(|c| c.is_ascii_digit()).then_some(s)
    };
    // Read as one run, an 8 between every copy: "8787878787 8" for a 7. It counts when it is
    // that pattern exactly, one number said `COPIES` times over, and not otherwise.
    let mut run = String::new();
    for w in words {
        run.push_str(&digits(w)?);
    }
    digits_in_run(&run, true, most).or_else(|| digits_in_run(&run, false, most))
}

/// The number in what was read off the copies laid side by side.
#[cfg(test)]
pub fn number_in(words: &[String]) -> Option<u32> {
    digits_in(words, 3)?.parse().ok()
}

fn digits_in_run(run: &str, marked: bool, most: usize) -> Option<String> {
    let marks = if marked { COPIES + 1 } else { 0 };
    let n = run.len().checked_sub(marks)? / COPIES;
    if n * COPIES + marks != run.len() || !(1..=most).contains(&n) {
        return None;
    }
    let step = n + marked as usize;
    let unit = &run[marked as usize..step];
    let fits = (0..COPIES).all(|c| run[c * step + marked as usize..(c + 1) * step] == *unit) && (!marked || (0..=COPIES).all(|c| run.as_bytes()[c * step] == MARK as u8));
    fits.then(|| unit.to_string())
}

/// The text reader built into Windows.
pub struct Reader(windows::Media::Ocr::OcrEngine);

impl Reader {
    pub fn new() -> Result<Self, String> {
        use windows::Media::Ocr::OcrEngine;
        OcrEngine::TryCreateFromUserProfileLanguages()
            .or_else(|_| OcrEngine::TryCreateFromLanguage(&OcrEngine::AvailableRecognizerLanguages()?.GetAt(0)?))
            .map(Reader)
            .map_err(|_| "Windows has no text reader for your language. Add one in Windows Settings, under Time & language, Language & region: open your language's options and add \"Optical character recognition\".".to_string())
    }

    fn read(&self, grey: &[u8], w: usize, h: usize) -> windows::core::Result<windows::Media::Ocr::OcrResult> {
        use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
        let writer = windows::Storage::Streams::DataWriter::new()?;
        let bgra: Vec<u8> = grey.iter().flat_map(|&g| [g, g, g, 255]).collect();
        writer.WriteBytes(&bgra)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
        self.0.RecognizeAsync(&bitmap)?.join()
    }

    /// The words Windows reads in a grey picture.
    fn words(&self, grey: &[u8], w: usize, h: usize) -> windows::core::Result<Vec<String>> {
        let mut words = Vec::new();
        for line in self.read(grey, w, h)?.Lines()? {
            for word in line.Words()? {
                words.push(word.Text()?.to_string());
            }
        }
        Ok(words)
    }

    /// Every word in a picture of a whole screen, and where it stands.
    pub fn page(&self, shot: &Shot) -> Vec<crate::scoreboard::Word> {
        // Small print reads badly: a screen of few lines is doubled first.
        let twice = if shot.h < 1000 { 2 } else { 1 };
        let grey = |x: usize, y: usize| {
            let p = &shot.rgba[(y * shot.w + x) * 4..];
            ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8
        };
        let (w, h) = (shot.w * twice, shot.h * twice);
        let dots: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| grey(x / twice, y / twice)).collect();
        let read = || -> windows::core::Result<Vec<crate::scoreboard::Word>> {
            let mut words = Vec::new();
            for line in self.read(&dots, w, h)?.Lines()? {
                for word in line.Words()? {
                    let (r, by) = (word.BoundingRect()?, twice as f32);
                    words.push(crate::scoreboard::Word { text: word.Text()?.to_string(), at: [r.X / by, r.Y / by, r.Width / by, r.Height / by] });
                }
            }
            Ok(words)
        };
        read().unwrap_or_default()
    }

    /// The words along one line of a picture that has at least two, [left, top, width, height], single letters far
    /// apart too. Windows passes those over, so what stands on the line is drawn close together
    /// first; where each word stood is worked back.
    pub fn line(&self, shot: &Shot, [x, y, w, h]: [f32; 4]) -> Vec<crate::scoreboard::Word> {
        let Some(Along { part, ink, bw, bh, mut pieces }) = along(shot, [x, y, w, h]) else { return Vec::new() };
        // Three letters alone are often read as nothing: a short line is laid out several times.
        let once = pieces.len();
        while pieces.len() < 12 {
            pieces.extend_from_within(..once);
        }
        let gap = bh / 2;
        let wide = pieces.iter().map(|p| p.1 - p.0 + 1 + gap).sum::<usize>() + gap;
        let tall = bh + gap;
        let mut dots = vec![255u8; wide * tall];
        let mut starts = Vec::new();
        let mut at = gap;
        for p in &pieces {
            starts.push(at);
            for r in 0..bh {
                for c in p.0..=p.1 {
                    if ink[r * bw + c] {
                        dots[(r + gap / 2) * wide + at + c - p.0] = 0;
                    }
                }
            }
            at += p.1 - p.0 + 1 + gap;
        }
        let read = || -> windows::core::Result<Vec<crate::scoreboard::Word>> {
            let mut words = Vec::new();
            for l in self.read(&dots, wide, tall)?.Lines()? {
                for word in l.Words()? {
                    let (r, text) = (word.BoundingRect()?, word.Text()?.to_string());
                    let by = part.h as f32 / bh as f32;
                    let mut put = |text: String, from: usize, to: usize| words.push(crate::scoreboard::Word { text, at: [x + pieces[from].0 as f32 * by, y, (pieces[to].1 - pieces[from].0 + 1) as f32 * by, h] });
                    // The pieces the word takes in. As many as it has letters: each was one of its own.
                    let under: Vec<usize> = (0..pieces.len()).filter(|k| (r.X..r.X + r.Width).contains(&(starts[*k] as f32 + (pieces[*k].1 - pieces[*k].0) as f32 / 2.0))).collect();
                    match (under.first(), under.last()) {
                        (Some(a), Some(b)) if a == b || text.chars().count() != under.len() => put(text, *a, *b),
                        (Some(_), Some(_)) => under.iter().zip(text.chars()).for_each(|(k, c)| put(c.to_string(), *k, *k)),
                        _ => {}
                    }
                }
            }
            Ok(words)
        };
        read().unwrap_or_default()
    }

    /// The number in one cell of a table, up to five digits.
    pub fn figure(&self, shot: &Shot) -> Option<u32> {
        if shot.w < 2 || shot.h < 2 {
            return None;
        }
        looks(shot, false).iter().find_map(|f| self.digits(f, 5)?.parse().ok())
    }

    /// The number shown in a picture of nothing but that number.
    pub fn number(&self, shot: &Shot) -> Option<u32> {
        if shot.w < 2 || shot.h < 2 {
            return None;
        }
        self.number_in(&looks(shot, false))
    }

    /// The number, from the ways of looking at its picture.
    fn number_in(&self, found: &[Found]) -> Option<u32> {
        found.iter().find_map(|f| self.digits(f, 3)?.parse().ok())
    }

    /// The digits in one way of looking at a picture, when all of them were read.
    fn digits(&self, f: &Found, most: usize) -> Option<String> {
        let (grey, w, h) = lay_out(&f.ink, f.w, f.h);
        let read = digits_in(&self.words(&grey, w, h).ok()?, most).filter(|d| d.len() == f.digits)?;
        Some(read.chars().zip(&f.sevens).map(|(c, &seven)| if c == '1' && seven { '7' } else { c }).collect())
    }

    /// The clock shown in a picture of nothing but a game's clock.
    pub fn clock(&self, shot: &Shot) -> Option<Clock> {
        if shot.w < 2 || shot.h < 2 {
            return None;
        }
        looks(shot, true).iter().find_map(|f| clock_of(&self.digits(f, 4)?, f.before_colon, f.plus))
    }
}

/// The clock a run of digits is, by how many of them stood before the colon. With no colon
/// seen, the last two are the seconds.
fn clock_of(digits: &str, before_colon: Option<usize>, overtime: bool) -> Option<Clock> {
    let split = before_colon.unwrap_or(digits.len().saturating_sub(2)).min(digits.len());
    let (mins, secs) = digits.split_at(split);
    if secs.is_empty() || secs.len() > 2 || mins.len() > 2 || (!mins.is_empty() && secs.len() != 2) {
        return None;
    }
    let (mins, secs): (u32, u32) = (if mins.is_empty() { 0 } else { mins.parse().ok()? }, secs.parse().ok()?);
    (secs < 60).then_some(Clock { secs: mins * 60 + secs, overtime })
}

/// Dev aid: reads the boxes a folder's list.txt names in its pictures, and saves a sheet of
/// each box as it is and as it was made ready.
pub fn read_cards(dir: &std::path::Path) -> String {
    let reader = match Reader::new() {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut out = String::new();
    let mut tiles: Vec<image::RgbaImage> = Vec::new();
    for line in std::fs::read_to_string(dir.join("list.txt")).unwrap_or_default().lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 13 {
            continue;
        }
        let Ok(img) = image::open(dir.join(format!("{}.png", f[0]))) else { continue };
        let img = img.to_rgba8();
        let shot = Shot { w: img.width() as usize, h: img.height() as usize, rgba: img.into_raw() };
        let n: Vec<f32> = f[1..13].iter().map(|s| s.parse().unwrap_or(0.0)).collect();
        out.push_str(f[0]);
        for (k, b) in n.chunks(4).enumerate() {
            let area = Area { x: b[0] / shot.w as f32, y: b[1] / shot.h as f32, w: b[2] / shot.w as f32, h: b[3] / shot.h as f32 };
            let part = crop(&shot, area);
            let look = looks(&part, k == 2);
            let (grey, w, h) = look.first().map_or((vec![255; 4], 2, 2), |f| lay_out(&f.ink, f.w, f.h));
            let words = reader.words(&grey, w, h).unwrap_or_default();
            if k == 2 {
                out.push_str(&format!("  {:?} {:?}", reader.clock(&part).map(|c| c.text()), words));
            } else {
                out.push_str(&format!("  {:?} {:?}", reader.number(&part), words));
            }
            if let Some(raw) = image::RgbaImage::from_raw(part.w as u32, part.h as u32, part.rgba.clone()) {
                tiles.push(image::imageops::resize(&raw, (part.w * 64 / part.h.max(1)) as u32, 64, image::imageops::FilterType::Triangle));
            }
            if let Some(g) = image::GrayImage::from_raw(w as u32, h as u32, grey) {
                let g = image::DynamicImage::ImageLuma8(g).to_rgba8();
                tiles.push(image::imageops::resize(&g, (w * 64 / h.max(1)) as u32, 64, image::imageops::FilterType::Triangle));
            }
        }
        out.push('\n');
    }
    // Six tiles a row: each picture's three boxes, raw then ready.
    let row_w = 1900u32;
    let mut sheet = image::RgbaImage::from_pixel(row_w, (tiles.len() as u32).div_ceil(6) * 70 + 6, image::Rgba([40, 40, 40, 255]));
    for (i, t) in tiles.iter().enumerate() {
        let x = [6i64, 110, 480, 584, 960, 1180][i % 6];
        image::imageops::overlay(&mut sheet, t, x, (i as i64 / 6) * 70 + 6);
    }
    let _ = sheet.save(dir.join("sheet.png"));
    // Every picture with its boxes drawn on it, one under another.
    let mut pics = Vec::new();
    for line in std::fs::read_to_string(dir.join("list.txt")).unwrap_or_default().lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let Ok(img) = image::open(dir.join(format!("{}.png", f.first().copied().unwrap_or("")))) else { continue };
        let mut img = img.to_rgba8();
        let n: Vec<u32> = f[1..].iter().map(|s| s.parse().unwrap_or(0)).collect();
        for (k, b) in n.chunks(4).enumerate().filter(|(_, b)| b.len() == 4) {
            let c = image::Rgba([[255, 255, 0, 255], [0, 255, 0, 255], [255, 0, 255, 255]][k % 3]);
            for x in b[0]..(b[0] + b[2]).min(img.width()) {
                for y in [b[1], (b[1] + b[3]).min(img.height()) - 1] {
                    img.put_pixel(x, y.min(img.height() - 1), c);
                }
            }
            for y in b[1]..(b[1] + b[3]).min(img.height()) {
                for x in [b[0], (b[0] + b[2]).min(img.width()) - 1] {
                    img.put_pixel(x.min(img.width() - 1), y, c);
                }
            }
        }
        pics.push(img);
    }
    let mut all = image::RgbaImage::from_pixel(pics.iter().map(|p| p.width()).max().unwrap_or(1), pics.iter().map(|p| p.height() + 4).sum::<u32>().max(1), image::Rgba([40, 40, 40, 255]));
    let mut y = 0i64;
    for p in &pics {
        image::imageops::overlay(&mut all, p, 0, y);
        y += p.height() as i64 + 4;
    }
    let _ = all.save(dir.join("boxes.png"));
    out
}

/// Dev aid: what the reader makes of an area of a picture file.
pub fn describe(path: &str, area: Area) -> String {
    let img = match image::open(path) {
        Ok(i) => i.to_rgba8(),
        Err(e) => return format!("could not open the picture: {e}"),
    };
    let shot = Shot { w: img.width() as usize, h: img.height() as usize, rgba: img.into_raw() };
    let part = crop(&shot, area);
    let reader = match Reader::new() {
        Ok(r) => r,
        Err(e) => return e,
    };
    let (grey, w, h) = prepare(&part);
    if let Ok(out) = std::env::var("PADLOOM_READ_SCORE_OUT") {
        let _ = image::GrayImage::from_raw(w as u32, h as u32, grey.clone()).map(|g| g.save(out));
    }
    let words = reader.words(&grey, w, h);
    // As a clock: each way of looking at it, what was found and what Windows read there.
    let as_clock: Vec<String> = looks(&part, true)
        .iter()
        .enumerate()
        .map(|(n, f)| {
            let (g, gw, gh) = lay_out(&f.ink, f.w, f.h);
            if let Ok(out) = std::env::var("PADLOOM_READ_CLOCK_OUT") {
                let _ = image::GrayImage::from_raw(gw as u32, gh as u32, g.clone()).map(|i| i.save(format!("{out}{n}.png")));
            }
            format!("{} digits, colon after {:?}, plus {}: {:?}", f.digits, f.before_colon, f.plus, reader.words(&g, gw, gh))
        })
        .collect();
    format!("area {}x{} dots, words {:?}, number {:?}, clock {:?}, as a clock {:?}", part.w, part.h, words, reader.number(&part), reader.clock(&part).map(|c| c.text()), as_clock)
}

mod screen {
    use super::Shot;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    /// The screen the window in front is on: [left, top, width, height].
    pub fn monitor_in_front() -> Option<[i32; 4]> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
                return None;
            }
            let r = info.rcMonitor;
            Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
        }
    }

    /// Where the inside of the window in front is on the desktop: [left, top, width, height].
    /// A game filling its screen has the screen's own; a game in a window has less.
    pub fn window_in_front() -> Option<[i32; 4]> {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut r = std::mem::zeroed();
            if hwnd.is_null() || GetClientRect(hwnd, &mut r) == 0 {
                return None;
            }
            let mut at = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
            if ClientToScreen(hwnd, &mut at) == 0 || r.right < 320 || r.bottom < 200 {
                return None;
            }
            Some([at.x, at.y, r.right, r.bottom])
        }
    }

    /// A picture of the inside of one window and nothing else: what the window itself draws,
    /// whatever stands over it on the desktop. None where Windows cannot give one (a game in
    /// exclusive full screen), or gives only black.
    pub fn window_picture(hwnd: isize) -> Option<Shot> {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PrintWindow(hwnd: *mut core::ffi::c_void, dc: HDC, flags: u32) -> i32;
        }
        // Only the inside of the window, and drawn in full: what a game draws with its
        // graphics card is left out otherwise.
        const INSIDE_IN_FULL: u32 = 1 | 2;
        unsafe {
            let hwnd = hwnd as *mut core::ffi::c_void;
            let mut r = std::mem::zeroed();
            if GetClientRect(hwnd, &mut r) == 0 || r.right < 320 || r.bottom < 200 {
                return None;
            }
            let (w, h) = (r.right, r.bottom);
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bitmap);
            let drawn = PrintWindow(hwnd, mem, INSIDE_IN_FULL) != 0;
            SelectObject(mem, old);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
            let mut dots = vec![0u8; w as usize * h as usize * 4];
            let rows = if drawn { GetDIBits(mem, bitmap, 0, h as u32, dots.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) } else { 0 };
            DeleteObject(bitmap);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            if rows != h {
                return None;
            }
            for p in dots.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
            // All black is no picture.
            dots.chunks_exact(4).step_by(97).any(|p| p[0] > 24 || p[1] > 24 || p[2] > 24).then_some(Shot { w: w as usize, h: h as usize, rgba: dots })
        }
    }

    /// A picture of part of the desktop: [left, top, width, height].
    pub fn grab([x, y, w, h]: [i32; 4]) -> Option<Shot> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bitmap);
            let copied = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY) != 0;
            SelectObject(mem, old);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
            let mut dots = vec![0u8; w as usize * h as usize * 4];
            let rows = if copied { GetDIBits(mem, bitmap, 0, h as u32, dots.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) } else { 0 };
            DeleteObject(bitmap);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            if rows != h {
                return None;
            }
            for p in dots.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
            Some(Shot { w: w as usize, h: h as usize, rgba: dots })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_number_is_the_one_every_copy_says() {
        assert_eq!(number_in(&words(&["87878787878"])), Some(7));
        assert_eq!(number_in(&words(&["8128128128128128"])), Some(12));
        assert_eq!(number_in(&words(&["878787", "87878"])), Some(7));
        assert_eq!(number_in(&words(&["88888888888"])), Some(8));
        // Without the marks between (no font to draw them with), the copies alone.
        assert_eq!(number_in(&words(&["77777"])), Some(7));
        // A copy read wrongly, or missed, is no number: better none than a wrong one.
        assert_eq!(number_in(&words(&["87878187878"])), None);
        assert_eq!(number_in(&words(&["878787878"])), None);
        assert_eq!(number_in(&words(&["7"])), None);
        // Letters that look like digits count as them; other text is no number.
        assert_eq!(number_in(&words(&["8O8080808o8"])), Some(0));
        assert_eq!(number_in(&words(&["BlB1BIB|818"])), Some(1));
        assert_eq!(number_in(&words(&["VSVSVSVSVS"])), None);
        assert_eq!(number_in(&[]), None);
    }

    #[test]
    fn places_are_looked_at_in_order_until_one_has_both_numbers() {
        let spot = |x: f32| Area { x, y: 0.0, w: 0.1, h: 0.1 };
        let place = |x: f32| ScorePlace { mine: spot(x), theirs: spot(x + 0.1), clock: spot(x + 0.2) };
        let places = [place(0.0), ScorePlace { clock: spot(0.9), ..Default::default() }, place(0.5)];
        // What shows on screen: numbers by where they are.
        let on = |shown: &'static [(f32, u32)]| move |a: Area| shown.iter().find(|s| (s.0 - a.x).abs() < 0.01).map(|s| s.1);
        assert_eq!(score_in(&places, on(&[(0.0, 3), (0.1, 2)])), Some((0, [3, 2])));
        assert_eq!(score_in(&places, on(&[(0.5, 4), (0.6, 1)])), Some((2, [4, 1])));
        // Both showing: the first in order. Half of one place never joins half of another.
        assert_eq!(score_in(&places, on(&[(0.0, 3), (0.1, 2), (0.5, 4), (0.6, 1)])), Some((0, [3, 2])));
        assert_eq!(score_in(&places, on(&[(0.0, 3), (0.5, 4), (0.6, 1)])), Some((2, [4, 1])));
        assert_eq!(score_in(&places, on(&[(0.0, 3), (0.6, 1)])), None);
        assert_eq!(score_in(&[], on(&[])), None);
        // The clock may stand somewhere without a score.
        let time = |at: f32| move |a: Area| ((a.x - at).abs() < 0.01).then_some(Clock { secs: 61, overtime: false });
        assert_eq!(clock_in(&places, time(0.9)).map(|c| c.secs), Some(61));
        assert_eq!(clock_in(&places, time(0.3)), None);
    }

    #[test]
    fn watched_live_a_number_is_read_again_only_when_it_changes() {
        let spot = Area { x: 0.1, y: 0.1, w: 0.1, h: 0.1 };
        let number = |text: &str, ground: [u8; 3]| drawn("segoeuib.ttf", text, [245, 245, 245], ground, (60, 60), 40.0).expect("the font");
        let mut known = Known::default();
        let reads = std::cell::Cell::new(0);
        let mut look = |shot: &Shot, says: Option<u32>| {
            let got = known.number(spot, shot, |_| {
                reads.set(reads.get() + 1);
                says
            });
            (got, reads.get())
        };
        assert_eq!(look(&number("3", [40, 90, 190]), Some(3)), (Some(3), 1));
        // The same number, still there; then with the game moving behind it.
        assert_eq!(look(&number("3", [40, 90, 190]), None), (Some(3), 1));
        assert_eq!(look(&number("3", [48, 84, 170]), None), (Some(3), 1));
        // Every other digit is told from the one before it.
        let mut last = 1;
        for d in [8u32, 0, 6, 5, 9, 3, 2, 7, 1, 4, 10, 11] {
            last += 1;
            assert_eq!(look(&number(&d.to_string(), [40, 90, 190]), Some(d)), (Some(d), last), "{d}");
        }
        // No number showing is nothing to read, and the next one is read as new.
        let bare = Shot { w: 60, h: 60, rgba: [40, 90, 190, 255].repeat(3600) };
        assert_eq!(look(&bare, Some(1)), (None, last));
    }

    /// The same with Windows' own text reader and pictures of a game showing its score at the
    /// top, then on a scoreboard: `cargo test -- --ignored wherever_it_shows`.
    #[test]
    #[ignore]
    fn a_score_is_read_wherever_it_shows() {
        let reader = Reader::new().expect("Windows' text reader");
        let (w, h) = (1280usize, 720usize);
        let at = |x: usize, y: usize| Area { x: x as f32 / w as f32, y: y as f32 / h as f32, w: 60.0 / w as f32, h: 60.0 / h as f32 };
        let places = [ScorePlace { mine: at(500, 10), theirs: at(720, 10), clock: Area::default() }, ScorePlace { mine: at(200, 300), theirs: at(200, 420), clock: Area::default() }];
        let scene = |numbers: &[(&str, usize, usize)]| {
            let mut shot = Shot { w, h, rgba: (0..w * h).flat_map(|_| [24u8, 30, 44, 255]).collect() };
            for (text, x, y) in numbers {
                let one = drawn("segoeuib.ttf", text, [245, 245, 245], [40, 90, 190], (60, 60), 40.0).expect("the font");
                for row in 0..one.h {
                    let to = ((y + row) * w + x) * 4;
                    shot.rgba[to..to + one.w * 4].copy_from_slice(&one.rgba[row * one.w * 4..(row + 1) * one.w * 4]);
                }
            }
            shot
        };
        let read = |shot: &Shot| score_in(&places, |a| reader.number(&crop(shot, a)));
        assert_eq!(read(&scene(&[("3", 500, 10), ("2", 720, 10)])), Some((0, [3, 2])));
        assert_eq!(read(&scene(&[("4", 200, 300), ("7", 200, 420)])), Some((1, [4, 7])));
        assert_eq!(read(&scene(&[])), None);
    }

    #[test]
    fn a_number_is_made_black_on_white_whatever_its_colours() {
        // A light bar on a dark ground, and a dark bar on a light one, come out the same.
        let bar = |fg: u8, bg: u8| {
            let mut rgba = Vec::new();
            for _y in 0..20 {
                for x in 0..20 {
                    let v = if (8..12).contains(&x) { fg } else { bg };
                    rgba.extend([v, v, v, 255]);
                }
            }
            Shot { w: 20, h: 20, rgba }
        };
        let (a, w, h) = prepare(&bar(240, 30));
        let (b, ..) = prepare(&bar(20, 200));
        assert_eq!(a, b);
        assert!(w > h);
        let black = a.iter().filter(|&&v| v == 0).count();
        assert!(black > 0 && black * 3 < a.len(), "the bar is black, the rest white");
        assert_eq!(a[0], 255);
    }

    #[test]
    fn an_area_is_cut_out_of_a_picture_by_its_share_of_it() {
        let shot = Shot { w: 10, h: 10, rgba: (0..100u32).flat_map(|i| [i as u8, 0, 0, 255]).collect() };
        let part = crop(&shot, Area { x: 0.2, y: 0.5, w: 0.3, h: 0.2 });
        assert_eq!((part.w, part.h), (3, 2));
        assert_eq!(part.rgba[0], 52);
        // An area past the edge is kept inside the picture.
        let edge = crop(&shot, Area { x: 0.9, y: 0.9, w: 0.5, h: 0.5 });
        assert_eq!((edge.w, edge.h), (1, 1));
        assert_eq!(within([100, 50, 1920, 1080], Area { x: 0.5, y: 0.0, w: 0.1, h: 0.1 }), [1060, 50, 192, 108]);
    }

    /// Text drawn in a Windows font onto a ground of one colour, as a game's scoreboard has it.
    fn drawn(font: &str, text: &str, ink: [u8; 3], ground: [u8; 3], size: (usize, usize), tall: f32) -> Option<Shot> {
        use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
        let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
        let font = FontVec::try_from_vec(std::fs::read(dir.join(font)).ok()?).ok()?;
        let scaled = font.as_scaled(PxScale::from(tall));
        let wide: f32 = text.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum();
        let (w, h) = size;
        let mut rgba: Vec<u8> = (0..w * h).flat_map(|_| [ground[0], ground[1], ground[2], 255]).collect();
        let mut x = (w as f32 - wide) / 2.0;
        let base = h as f32 / 2.0 + scaled.ascent() * 0.36;
        for c in text.chars() {
            let glyph = font.glyph_id(c).with_scale_and_position(PxScale::from(tall), ab_glyph::point(x, base));
            x += scaled.h_advance(font.glyph_id(c));
            let Some(o) = font.outline_glyph(glyph) else { continue };
            let b = o.px_bounds();
            o.draw(|gx, gy, cover| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    let at = (py as usize * w + px as usize) * 4;
                    for k in 0..3 {
                        rgba[at + k] = (rgba[at + k] as f32 * (1.0 - cover) + ink[k] as f32 * cover) as u8;
                    }
                }
            });
        }
        Some(Shot { w, h, rgba })
    }

    /// Reads numbers and clocks drawn in the fonts Windows comes with, with Windows' own text
    /// reader, so it is run by hand: `cargo test -- --ignored every_digit --nocapture`.
    #[test]
    #[ignore]
    fn every_digit_is_read_in_many_fonts() {
        let reader = Reader::new().expect("a text reader");
        let fonts = ["arialbd.ttf", "arialbi.ttf", "impact.ttf", "bahnschrift.ttf", "consolab.ttf", "seguibl.ttf", "verdanab.ttf", "trebucbd.ttf", "tahomabd.ttf", "georgiab.ttf"];
        let grounds = [([255, 255, 255], [20, 110, 220]), ([255, 255, 255], [240, 110, 20]), ([255, 255, 255], [20, 20, 24]), ([12, 16, 40], [240, 240, 250])];
        let (mut right, mut none, mut wrong) = (0, 0, Vec::new());
        for font in fonts {
            for (k, (ink, ground)) in grounds.iter().enumerate() {
                for n in (0..=15).chain([20, 47, 99]) {
                    let Some(mut shot) = drawn(font, &n.to_string(), *ink, *ground, (110, 80), 52.0) else { continue };
                    // The clock beside the score spilling in at the edge, in the clock's colours.
                    if k % 2 == 0 {
                        for y in 20..60 {
                            for x in 0..5 {
                                shot.rgba[(y * shot.w + x) * 4..(y * shot.w + x) * 4 + 3].copy_from_slice(&[0, 0, 0]);
                            }
                        }
                    }
                    match reader.number(&shot) {
                        Some(read) if read == n => right += 1,
                        Some(read) => wrong.push(format!("{font} {n} read as {read}")),
                        None => none += 1,
                    }
                }
            }
        }
        let (mut clocks, mut clocks_none, mut clocks_wrong) = (0, 0, Vec::new());
        for font in fonts {
            for (ink, ground) in grounds {
                for (text, want) in [("4:59", (299, false)), ("0:07", (7, false)), ("+0:32", (32, true)), ("+10:48", (648, true)), ("12:30", (750, false)), ("2:16", (136, false))] {
                    let Some(shot) = drawn(font, text, ink, ground, (240, 70), 44.0) else { continue };
                    match reader.clock(&shot) {
                        Some(c) if (c.secs, c.overtime) == want => clocks += 1,
                        Some(c) => clocks_wrong.push(format!("{font} {text} read as {}", c.text())),
                        None => clocks_none += 1,
                    }
                }
            }
        }
        println!("numbers: {right} right, {none} not read, wrong {wrong:?}");
        println!("clocks: {clocks} right, {clocks_none} not read, wrong {clocks_wrong:?}");
        // Windows reads the small 7 of the heaviest narrow fonts as a 1, and its shape there
        // is too near a 1's to tell: a few clocks in such a font come out wrong.
        assert!(wrong.is_empty() && clocks_wrong.len() * 20 <= clocks);
        assert!(right > none * 9 && clocks > clocks_none * 4);
    }

    /// Looks at the real screen, so it is run by hand: `cargo test -- --ignored the_screen`.
    #[test]
    #[ignore]
    fn the_screen_can_be_pictured() {
        let mon = screen::monitor_in_front().expect("a screen in front");
        let shot = screen::grab([mon[0], mon[1], 200, 100]).expect("a picture of it");
        assert_eq!((shot.w, shot.h, shot.rgba.len()), (200, 100, 200 * 100 * 4));
        assert!(shot.rgba.chunks_exact(4).all(|p| p[3] == 255));
        // Watched live, this is done several times a second: it has to be quick.
        let began = Instant::now();
        (0..20).for_each(|_| drop(screen::grab([mon[0], mon[1], 60, 60])));
        let each = began.elapsed() / 20;
        println!("one box takes {each:?}");
        let began = Instant::now();
        (0..20).for_each(|_| drop(looks(&crop(&shot, Area { x: 0.0, y: 0.0, w: 0.3, h: 0.6 }), false)));
        println!("telling whether it changed takes {:?}", began.elapsed() / 20);
        assert!(each < Duration::from_millis(60));
    }
}
