//! Your row of a game's scoreboard, read off the screen, for games that give out no figures of
//! their own. While such a game is in front Padloom looks at it every few seconds, and at once
//! when Tab or the controller's scoreboard button is held. It finds the row your name is in and
//! the headings above it (K, D, A, Score and so on), and reads the numbers where they meet. It
//! only looks: the game isn't touched, and nothing it sees is saved or sent anywhere.

use crate::matches::{News, Outcome};
use crate::screenscore::{Reader, Shot};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A figure a scoreboard can have a column of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stat {
    Goals,
    Shots,
    Kills,
    Deaths,
    Assists,
    Saves,
    Damage,
    Score,
}

/// The figures of one row, in the order a card shows them.
pub type Row = Vec<(Stat, u32)>;

impl Stat {
    pub const ALL: [Stat; 8] = [Stat::Goals, Stat::Shots, Stat::Kills, Stat::Deaths, Stat::Assists, Stat::Saves, Stat::Damage, Stat::Score];

    pub fn label(self) -> &'static str {
        match self {
            Stat::Goals => "Goals",
            Stat::Shots => "Shots",
            Stat::Kills => "Kills",
            Stat::Deaths => "Deaths",
            Stat::Assists => "Assists",
            Stat::Saves => "Saves",
            Stat::Damage => "Damage",
            Stat::Score => "Score",
        }
    }

    /// The headings a column of it goes by, in the languages games come in most.
    fn headings(self) -> &'static [&'static str] {
        match self {
            Stat::Goals => &["goals", "goal", "tore", "goles", "buts", "gols"],
            Stat::Shots => &["shots", "schüsse", "tiros", "tirs", "chutes"],
            Stat::Kills => &["k", "kills", "kill", "elims", "elim", "eliminations", "frags", "bajas", "abates", "éliminations"],
            Stat::Deaths => &["d", "deaths", "death", "tode", "muertes", "morts", "mortes"],
            Stat::Assists => &["a", "assists", "assist", "ast", "vorlagen", "asistencias", "passes", "assistências"],
            Stat::Saves => &["saves", "paraden", "paradas", "arrêts", "defesas"],
            Stat::Damage => &["damage", "dmg", "schaden", "daño", "dégâts", "dano"],
            Stat::Score => &["score", "points", "pts", "punkte", "puntos", "puntuación", "pontos", "pontuação"],
        }
    }

    fn of_heading(word: &str) -> Option<Stat> {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        Stat::ALL.into_iter().find(|s| s.headings().contains(&word.as_str()))
    }
}

/// A word read off the screen, and where it stands: left, top, width, height.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub at: [f32; 4],
}

impl Word {
    fn middle(&self) -> (f32, f32) {
        (self.at[0] + self.at[2] / 2.0, self.at[1] + self.at[3] / 2.0)
    }

    /// Whether two words stand on one line.
    fn beside(&self, o: &Word) -> bool {
        (self.middle().1 - o.middle().1).abs() < self.at[3].max(o.at[3]) * 0.6
    }
}

/// A name as it is compared: letters and digits only, and those a reader mixes up made one.
fn bare(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'i' | '1' | 'j' => 'l',
            '0' => 'o',
            '5' => 's',
            '8' => 'b',
            '2' => 'z',
            c => c,
        })
        .collect()
}

/// Whether what was read is this name. A long one may have one letter wrong.
fn is_name(read: &str, name: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (bare(read).chars().collect(), bare(name).chars().collect());
    if b.is_empty() || a == b {
        return !b.is_empty();
    }
    if b.len() < 5 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[same..], &b[same..]);
    let rest = |x: &[char], n: usize| x.get(n..).unwrap_or(&[]).to_vec();
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Equal => rest(ra, 1) == rest(rb, 1),
        std::cmp::Ordering::Greater => rest(ra, 1) == rb,
        std::cmp::Ordering::Less => ra == rest(rb, 1),
    }
}

/// A whole number as a scoreboard writes it.
fn whole(text: &str) -> Option<u32> {
    let digits: String = text.chars().filter(|c| !matches!(c, ',' | '.' | ' ' | '\'')).collect();
    (!digits.is_empty() && digits.len() <= 6 && digits.chars().all(|c| c.is_ascii_digit())).then(|| digits.parse().ok()).flatten()
}

/// Your row: where one of your names stands with headings above it, and the figures under them.
/// `marks` says whether separate things stand along a line of the picture, `line` reads one
/// closer, for headings of a single letter, and `cell` one spot of it, for a number the first look
/// made nothing of. `heads` is how high up the picture headings were found that way before: they
/// stay where they are, so they are looked for there first.
fn row_in(words: &[Word], names: &[String], heads: &mut Option<f32>, marks: impl Fn([f32; 4]) -> bool, mut line: impl FnMut([f32; 4]) -> Vec<Word>, mut cell: impl FnMut([f32; 4]) -> Option<u32>) -> Option<Row> {
    // A name of several words is read as several: up to three on one line are taken together.
    let mut spots: Vec<Word> = Vec::new();
    for (i, first) in words.iter().enumerate() {
        let (mut text, mut end) = (String::new(), first.at[0]);
        for w in words[i..].iter().take(3).take_while(|w| w.beside(first)) {
            text.push_str(&w.text);
            end = end.max(w.at[0] + w.at[2]);
            if names.iter().any(|n| is_name(&text, n)) {
                spots.push(Word { text: text.clone(), at: [first.at[0], first.at[1], end - first.at[0], first.at[3]] });
                break;
            }
        }
    }
    spots.iter().find_map(|me| {
        if let Some(row) = row_at(words, me, &mut cell).filter(|r| r.len() >= 2) {
            return Some(row);
        }
        let (tall, from) = (me.at[3], me.at[0] + me.at[2]);
        // A name with nothing after it is not a scoreboard's row: it is on screen all match long.
        if !marks([from, me.at[1] - tall * 0.25, f32::MAX, tall * 1.5]) {
            return None;
        }
        // Lines above the name, one after another, until one holds headings.
        let up = (1..=UP).map(|k| me.middle().1 - tall * 0.75 * k as f32 - tall).take_while(|y| *y > tall);
        let before = heads.filter(|y| *y < me.middle().1 - tall);
        before.into_iter().chain(up).find_map(|y| {
            let found = line([from, y - tall * 0.75, f32::MAX, tall * 1.5]);
            if found.iter().filter(|w| Stat::of_heading(&w.text).is_some()).count() < 2 {
                return None;
            }
            let all: Vec<Word> = words.iter().filter(|w| Stat::of_heading(&w.text).is_none()).cloned().chain(found).collect();
            let row = row_at(&all, me, &mut cell).filter(|r| r.len() >= 2)?;
            *heads = Some(y);
            Some(row)
        })
    })
}

/// How many steps up from your name headings are looked for: a full team and a bit.
const UP: usize = 34;

fn row_at(words: &[Word], me: &Word, cell: &mut impl FnMut([f32; 4]) -> Option<u32>) -> Option<Row> {
    let tall = me.at[3];
    // The headings: the nearest line above with two or more of them. Both teams may have their own.
    let heads: Vec<(Stat, &Word)> = words.iter().filter(|w| w.middle().1 < me.middle().1 - tall * 0.8).filter_map(|w| Some((Stat::of_heading(&w.text)?, w))).collect();
    let mut line: Vec<(Stat, f32)> = Vec::new();
    let mut nearest = f32::MIN;
    for (_, w) in &heads {
        let mut on: Vec<(Stat, f32)> = Vec::new();
        for (s, o) in heads.iter().filter(|(_, o)| o.beside(w)) {
            if !on.iter().any(|x| x.0 == *s) {
                on.push((*s, o.middle().0));
            }
        }
        if on.len() >= 2 && w.middle().1 > nearest + 1.0 {
            (nearest, line) = (w.middle().1, on);
        }
    }
    // "12/3/4" in one piece says which is which by itself.
    let mut row = Row::new();
    let joined = words.iter().filter(|w| w.beside(me)).find_map(|w| {
        let parts: Vec<u32> = w.text.split('/').map(whole).collect::<Option<_>>()?;
        (parts.len() == 3).then(|| [parts[0], parts[1], parts[2]])
    });
    if let Some([k, d, a]) = joined {
        row.extend([(Stat::Kills, k), (Stat::Deaths, d), (Stat::Assists, a)]);
    }
    let columns: Vec<f32> = line.iter().map(|l| l.1).collect();
    for (stat, x) in line {
        if row.iter().any(|r| r.0 == stat) {
            continue;
        }
        // A column reaches half way to the next one, and no further than a number is wide.
        let half = columns.iter().filter(|c| (**c - x).abs() > 1.0).map(|c| (c - x).abs() / 2.0).fold(tall * 3.0, f32::min);
        let within = |w: &&Word| w.beside(me) && (w.middle().0 - x).abs() < half;
        let read = words.iter().filter(within).find_map(|w| whole(&w.text));
        if let Some(v) = read.or_else(|| cell([x - half, me.middle().1 - tall, half * 2.0, tall * 2.0])) {
            row.push((stat, v));
        }
    }
    row.sort_by_key(|r| Stat::ALL.iter().position(|s| *s == r.0));
    Some(row)
}

/// Words a game puts up large when a match ends, and what they mean for you.
fn ending_in(words: &[Word], screen_h: f32) -> Option<Outcome> {
    const WON: [&str; 7] = ["victory", "sieg", "victoria", "victoire", "vitória", "vittoria", "победа"];
    const LOST: [&str; 7] = ["defeat", "niederlage", "derrota", "défaite", "sconfitta", "поражение", "defeated"];
    const DRAWN: [&str; 5] = ["draw", "unentschieden", "empate", "égalité", "ничья"];
    words.iter().filter(|w| w.at[3] > screen_h * 0.028).find_map(|w| {
        let word = w.text.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        let has = |list: &[&str]| list.contains(&word.as_str());
        if has(&WON) { Some(Outcome::Win) } else if has(&LOST) { Some(Outcome::Loss) } else if has(&DRAWN) { Some(Outcome::Draw) } else { None }
    })
}

/// A match followed from look to look.
#[derive(Default)]
struct Follow {
    row: Row,
    /// Lower figures than before, seen once: twice running is a new match.
    lower: bool,
    ended: Option<(Instant, Outcome)>,
    told: Option<Instant>,
}

/// How long after the end is first seen the scoreboard is still waited for.
const WAIT_FOR_ROW: Duration = Duration::from_secs(8);
/// How long after an end was last on screen the next one is a new one.
const REST: Duration = Duration::from_secs(60);

impl Follow {
    /// One look: the row, the end, and the score as the screen has them. Gives the match once it
    /// is over: how it ended, and your last figures.
    fn see(&mut self, now: Instant, row: Option<Row>, end: Option<Outcome>, score: Option<[u32; 2]>) -> Option<(Outcome, Row)> {
        let fresh = row.is_some();
        if let Some(row) = row {
            let was = |s: Stat| self.row.iter().find(|r| r.0 == s).map(|r| r.1);
            let less = row.iter().any(|(s, v)| was(*s).is_some_and(|w| *v < w));
            if less && !self.lower {
                self.lower = true;
            } else {
                if less {
                    // A new match: nothing of the last one stands.
                    *self = Follow::default();
                }
                self.lower = false;
                for (s, v) in row {
                    match self.row.iter_mut().find(|r| r.0 == s) {
                        Some(r) => r.1 = v,
                        None => self.row.push((s, v)),
                    }
                }
                self.row.sort_by_key(|r| Stat::ALL.iter().position(|s| *s == r.0));
            }
        }
        if self.told.is_some_and(|t| now.duration_since(t) < REST) {
            // However long the end screen stays up, it is the same end.
            if end.is_some() {
                self.told = Some(now);
            }
            return None;
        }
        if let (Some(how), None) = (end, self.ended) {
            self.ended = Some((now, how));
        }
        let (since, how) = self.ended?;
        if !fresh && now.duration_since(since) < WAIT_FOR_ROW {
            return None;
        }
        self.ended = None;
        // The word alone, with nothing known of a match, may be part of a menu.
        if self.row.is_empty() && score.is_none() {
            return None;
        }
        self.told = Some(now);
        Some((how, std::mem::take(&mut self.row)))
    }
}

/// Whether the controller's scoreboard button (View, Share, Create) is held.
static HELD: AtomicBool = AtomicBool::new(false);

pub fn button(held: bool) {
    HELD.store(held, Ordering::Relaxed);
}

/// Why no scoreboard can be read at all, such as Windows having no text reader installed.
static TROUBLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn trouble() -> Option<String> {
    TROUBLE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-scoreboard".into()).spawn(run);
    });
}

/// Whether a game's figures come from somewhere better than the screen: its own feed, or for
/// Siege the replays it saves.
fn told_elsewhere(game: &str) -> bool {
    game.to_lowercase().contains("rainbow six") || crate::livescore::feeds(game)
}

const LOOK_HELD: Duration = Duration::from_millis(900);
const LOOK: Duration = Duration::from_secs(5);
/// How long a search for headings that found none isn't made again: it takes many times as long
/// as a look, and your name may stand beside numbers all match long.
const NO_SEARCH: Duration = Duration::from_secs(45);
const NO_SEARCH_HELD: Duration = Duration::from_secs(4);

fn run() {
    // Reading a whole screen takes a moment: it is done behind whatever the game is doing.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
    let reader = match Reader::new() {
        Ok(r) => r,
        Err(e) => {
            *TROUBLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
            return;
        }
    };
    let mut looked = Instant::now();
    let mut held_since: Option<Instant> = None;
    let mut playing = String::new();
    let mut in_vain: Option<Instant> = None;
    let mut heads = None;
    let mut follow = Follow::default();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        // Nothing to look for without a name.
        let Some(want) = crate::matches::want().filter(|w| w.cfg.boards && !w.names.is_empty()) else {
            std::thread::sleep(Duration::from_millis(900));
            continue;
        };
        let held = HELD.load(Ordering::Relaxed) || crate::platform::key_is_down(0x09);
        held_since = if held { held_since.or(Some(Instant::now())) } else { None };
        // A scoreboard takes a moment to come up.
        let open = held_since.is_some_and(|t| t.elapsed() > Duration::from_millis(250));
        if looked.elapsed() < if open { LOOK_HELD } else { LOOK } {
            continue;
        }
        looked = Instant::now();
        let Some(game) = crate::platform::running_game().filter(|g| !told_elsewhere(g)) else { continue };
        if !crate::platform::foreground_is_game() {
            continue;
        }
        if game != playing {
            (playing, follow, in_vain, heads) = (game.clone(), Follow::default(), None, None);
        }
        let Some(shot) = crate::screenscore::window_shot() else { continue };
        let search = in_vain.is_none_or(|t| t.elapsed() > if open { NO_SEARCH_HELD } else { NO_SEARCH });
        let Look { row, end, searched } = look(&reader, &shot, &want.names, search, &mut heads);
        if row.is_some() {
            in_vain = None;
        } else if searched {
            in_vain = Some(Instant::now());
        }
        let score = crate::screenscore::current();
        if let (Some(row), None) = (&row, end) {
            crate::matches::tell(&game, News::Now(crate::matches::board_strip(row)));
        }
        if let Some((how, row)) = follow.see(Instant::now(), row, end, score) {
            crate::matches::tell(&game, News::Over(how, crate::matches::from_board(&game, how, score, &row)));
        }
    }
}

/// What one picture of a game shows: your row, and whether the match is over.
struct Look {
    row: Option<Row>,
    end: Option<Outcome>,
    /// Lines above your name were read one by one for headings.
    searched: bool,
}

fn look(reader: &Reader, shot: &Shot, names: &[String], search: bool, heads: &mut Option<f32>) -> Look {
    let words = reader.page(shot);
    let mut searched = false;
    let across = |[x, y, _, h]: [f32; 4]| [x, y, shot.w as f32 - x, h];
    let line = |at: [f32; 4]| {
        searched = true;
        reader.line(shot, across(at))
    };
    let row = row_in(&words, names, heads, |at| search && crate::screenscore::has_marks(shot, across(at)), line, |[x, y, w, h]| {
        let share = |v: f32, of: usize| (v / of as f32).clamp(0.0, 1.0);
        let area = crate::model::Area { x: share(x, shot.w), y: share(y, shot.h), w: share(w, shot.w), h: share(h, shot.h) };
        reader.figure(&crate::screenscore::crop(shot, area))
    });
    Look { row, end: ending_in(&words, shot.h as f32), searched }
}

/// Dev aid: looks at the game in front once a second and says how long a look takes and what your
/// row reads as, nothing else of the screen: --watch-board SECONDS NAME.
pub fn watch(seconds: u64, name: &str) {
    let Ok(reader) = Reader::new() else { return println!("no reader") };
    let (began, names, mut heads) = (Instant::now(), [name.to_string()], None);
    while began.elapsed().as_secs() < seconds {
        std::thread::sleep(Duration::from_secs(1));
        // Never Siege: a tracker's overlay may be on screen there.
        if !crate::platform::foreground_game().is_some_and(|g| !g.1.to_lowercase().contains("rainbow six")) {
            println!("{:>3} s: no game in front", began.elapsed().as_secs());
            continue;
        }
        let start = Instant::now();
        let Some(shot) = crate::screenscore::window_shot() else { continue };
        let taken = start.elapsed();
        let Look { row, end, .. } = look(&reader, &shot, &names, true, &mut heads);
        println!("{:>3} s: {} x {} taken in {taken:.0?}, read in {:.0?}, row {row:?}, end {end:?}", began.elapsed().as_secs(), shot.w, shot.h, start.elapsed() - taken);
    }
}

/// Dev aid: what is read of a picture file: --read-board FILE NAME.
pub fn describe(path: &str, name: &str) -> String {
    let img = match image::open(path) {
        Ok(i) => i.to_rgba8(),
        Err(e) => return e.to_string(),
    };
    let shot = Shot { w: img.width() as usize, h: img.height() as usize, rgba: img.into_raw() };
    let reader = match Reader::new() {
        Ok(r) => r,
        Err(e) => return e,
    };
    let began = Instant::now();
    let words = reader.page(&shot);
    let took = began.elapsed();
    let mut heads = None;
    look(&reader, &shot, &[name.to_string()], true, &mut heads);
    let again = Instant::now();
    let Look { row, end, .. } = look(&reader, &shot, &[name.to_string()], true, &mut heads);
    let (looked, again) = (again - began - took, again.elapsed());
    let list: Vec<String> = words.iter().map(|w| format!("{}@{:.0},{:.0}", w.text, w.at[0], w.at[1])).collect();
    format!("{} words in {took:.0?}, looked in {looked:.0?} and again in {again:.0?}: {}\nrow: {row:?}\nend: {end:?}", words.len(), list.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f32, y: f32) -> Word {
        Word { text: text.into(), at: [x, y, text.len() as f32 * 12.0, 24.0] }
    }

    fn names() -> Vec<String> {
        vec!["Kestrel7".into(), "Kes".into()]
    }

    #[test]
    fn your_row_is_found_by_name_and_read_under_the_headings() {
        let board = [
            word("SCORE", 600.0, 100.0), word("GOALS", 760.0, 100.0), word("SHOTS", 920.0, 100.0), word("PING", 1080.0, 100.0),
            word("Nordwind", 100.0, 160.0), word("512", 610.0, 160.0), word("2", 780.0, 160.0), word("5", 940.0, 160.0),
            word("[TAG]", 30.0, 220.0), word("KestreI7", 100.0, 220.0), word("1,374", 605.0, 220.0), word("3", 940.0, 220.0),
        ];
        // The goals weren't read the first time: that one spot is looked at again.
        let mut asked = Vec::new();
        let row = row_in(&board, &names(), &mut None, |_| false, |_| Vec::new(), |at| {
            asked.push(at);
            Some(1)
        });
        assert_eq!(row, Some(vec![(Stat::Goals, 1), (Stat::Shots, 3), (Stat::Score, 1374)]));
        assert_eq!(asked.len(), 1);
        assert!(asked[0][0] < 790.0 && asked[0][0] + asked[0][2] > 790.0 && asked[0][1] < 232.0);
        // Nobody of that name, or a name with no headings above it: no row.
        assert_eq!(row_in(&board, &["Birch".into()], &mut None, |_| false, |_| Vec::new(), |_| Some(1)), None);
        assert_eq!(row_in(&board[8..], &names(), &mut None, |_| false, |_| Vec::new(), |_| Some(1)), None);
    }

    #[test]
    fn single_letter_headings_are_looked_for_line_by_line_above_the_name() {
        let board = [word("Nordwind", 100.0, 160.0), word("Kes", 100.0, 220.0), word("12", 600.0, 220.0)];
        let (mut asked, mut heads) = (Vec::new(), None);
        let line = |at: [f32; 4]| {
            asked.push(at[1]);
            // They stand at about 100.
            if (at[1]..at[1] + at[3]).contains(&112.0) { vec![word("K", 604.0, 100.0), word("D", 704.0, 100.0), word("K", 604.0, 100.0)] } else { vec![word("9", 604.0, at[1])] }
        };
        assert_eq!(row_in(&board, &names(), &mut heads, |_| true, line, |_| Some(0)), Some(vec![(Stat::Kills, 12), (Stat::Deaths, 0)]));
        assert!(asked.len() > 1 && asked.windows(2).all(|w| w[1] < w[0]), "{asked:?}");
        // The next look goes to where they were at once, and searches when they are gone from there.
        assert!(heads.is_some());
        let mut again = Vec::new();
        row_in(&board, &names(), &mut heads, |_| true, |at| { again.push(at[1]); Vec::new() }, |_| Some(0));
        assert_eq!((again[0], again[1]), (*asked.last().unwrap(), asked[0]));
        // A name with nothing after it isn't searched above at all.
        assert_eq!(row_in(&board, &names(), &mut None, |_| false, |_| panic!("searched"), |_| Some(0)), None);
    }

    #[test]
    fn three_figures_with_strokes_between_say_themselves_what_they_are() {
        let board = [word("Kes", 100.0, 220.0), word("12/3/4", 600.0, 220.0), word("K/D/A", 600.0, 160.0)];
        assert_eq!(row_in(&board, &names(), &mut None, |_| false, |_| Vec::new(), |_| None), Some(vec![(Stat::Kills, 12), (Stat::Deaths, 3), (Stat::Assists, 4)]));
    }

    #[test]
    fn a_name_may_have_one_letter_misread_when_it_is_long() {
        assert!(is_name("KestreI7", "Kestrel7") && is_name("kestre17", "Kestrel7") && is_name("Kestrl7", "Kestrel7") && is_name("Kesttrel7", "Kestrel7"));
        assert!(!is_name("Kestrels", "Kestrel7x") && !is_name("Kestrel", "Kestrel789") && !is_name("Kex", "Kes") && !is_name("", "Kes") && !is_name("Kes", ""));
        assert!(is_name("B1rch", "Birch") && is_name("r00k", "Rook"));
    }

    #[test]
    fn the_end_is_a_large_word_and_not_a_small_one() {
        let end = |text: &str, tall: f32| ending_in(&[Word { text: text.into(), at: [500.0, 80.0, 400.0, tall] }], 1080.0);
        assert_eq!(end("VICTORY!", 70.0), Some(Outcome::Win));
        assert_eq!((end("Niederlage", 60.0), end("DRAW", 60.0)), (Some(Outcome::Loss), Some(Outcome::Draw)));
        assert_eq!((end("Victory", 18.0), end("Victor", 70.0)), (None, None));
    }

    #[test]
    fn a_match_is_told_once_with_the_last_row_seen() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let row = |k: u32, d: u32| Some(vec![(Stat::Kills, k), (Stat::Deaths, d)]);
        let mut f = Follow::default();
        assert_eq!(f.see(at(0), row(2, 1), None, None), None);
        assert_eq!(f.see(at(60), row(5, 2), None, None), None);
        // One look with lower figures is a misread and is passed over.
        assert_eq!(f.see(at(61), row(1, 2), None, None), None);
        assert_eq!(f.see(at(62), row(6, 2), None, None), None);
        // The end: the scoreboard is waited for, and what it says last counts.
        assert_eq!(f.see(at(90), None, Some(Outcome::Win), None), None);
        assert_eq!(f.see(at(93), row(7, 2), Some(Outcome::Win), None), Some((Outcome::Win, row(7, 2).unwrap())));
        // The same end screen is not another match.
        assert_eq!(f.see(at(96), row(7, 2), Some(Outcome::Win), None), None);
        assert_eq!(f.see(at(150), row(7, 2), Some(Outcome::Win), None), None);
        assert_eq!(f.see(at(200), row(7, 2), Some(Outcome::Win), None), None);
        // The next match starts from nothing. No scoreboard at its end: the last one seen stands.
        assert_eq!(f.see(at(300), row(0, 1), None, None), None);
        assert_eq!(f.see(at(400), row(3, 4), None, None), None);
        assert_eq!(f.see(at(500), None, Some(Outcome::Loss), None), None);
        assert_eq!(f.see(at(509), None, None, None), Some((Outcome::Loss, row(3, 4).unwrap())));
        // The word alone, with nothing known of a match, is not one; with a score on screen it is.
        let mut f = Follow::default();
        assert_eq!((f.see(at(0), None, Some(Outcome::Win), None), f.see(at(9), None, None, None)), (None, None));
        assert_eq!((f.see(at(20), None, Some(Outcome::Win), Some([3, 1])), f.see(at(29), None, None, Some([3, 1]))), (None, Some((Outcome::Win, vec![]))));
    }

    #[test]
    fn new_figures_that_stay_lower_are_a_new_match() {
        let now = Instant::now();
        let row = |k: u32| Some(vec![(Stat::Kills, k), (Stat::Deaths, 0)]);
        let mut f = Follow::default();
        for k in [9, 1, 2] {
            assert_eq!(f.see(now, row(k), None, None), None);
        }
        assert_eq!(f.row, row(2).unwrap());
    }
}
