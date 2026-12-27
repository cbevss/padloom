//! Where the panels stand: which screen, how large a measure of theirs is on it, and the place on
//! it. The working out is apart from Windows, so that every screen there is can be tried.

use super::cfg::{Cfg, Nine, Place, Spot, Spots, Which};
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// A screen: Windows' name for it, its edges in dots (they can be below nothing), and whether it
/// is the main one.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Screen {
    pub name: String,
    pub area: [i32; 4],
    pub main: bool,
}

impl Screen {
    pub fn wide(&self) -> f32 {
        (self.area[2] - self.area[0]) as f32
    }
    pub fn high(&self) -> f32 {
        (self.area[3] - self.area[1]) as f32
    }
    /// How it is told apart from others in the settings.
    pub fn size(&self) -> String {
        format!("{}x{}", self.wide(), self.high())
    }
}

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe {
            if let Some(s) = about(m) {
                (*(out as *mut Vec<Screen>)).push(s);
            }
            1
        }
    }
    let mut all: Vec<Screen> = Vec::new();
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut all as *mut _ as LPARAM) };
    all
}

fn about(m: HMONITOR) -> Option<Screen> {
    unsafe {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut info as *mut _ as *mut MONITORINFO) == 0 {
            return None;
        }
        let (r, name) = (info.monitorInfo.rcMonitor, info.szDevice);
        let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        Some(Screen { name: String::from_utf16_lossy(&name[..end]), area: [r.left, r.top, r.right, r.bottom], main: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0 })
    }
}

/// Siege's window, as it was last seen in front: while a panel of Padloom's has the keyboard it
/// is still the game's screen that counts.
static GAME: AtomicIsize = AtomicIsize::new(0);

pub fn game_seen(window: isize) {
    GAME.store(window, Ordering::Relaxed);
}

pub fn game() -> Option<isize> {
    Some(GAME.load(Ordering::Relaxed)).filter(|g| *g != 0 && unsafe { IsWindow(*g as HWND) } != 0)
}

/// Whether the game is there but put away.
pub fn minimised() -> bool {
    game().is_some_and(|g| unsafe { IsIconic(g as HWND) } != 0)
}

/// The screen everything is shown on: the one chosen, if it is still there, or the game's.
pub fn screen(c: &Cfg) -> Screen {
    let all = screens();
    // Dev aid: on the screen that isn't the main one, out of the way of a game.
    // Where there is no other, off every screen.
    if std::env::var_os("PADLOOM_NOTES_OTHER_SCREEN").is_some() {
        return all.into_iter().find(|s| !s.main).unwrap_or(Screen { name: "off every screen".into(), area: [-9000, 0, -7080, 1080], main: false });
    }
    if let Some(chosen) = all.iter().find(|s| !c.general.monitor.is_empty() && s.name == c.general.monitor) {
        return chosen.clone();
    }
    let window = game().map_or_else(|| unsafe { GetForegroundWindow() }, |g| g as HWND);
    let near = about(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY) });
    near.or_else(|| all.into_iter().find(|s| s.main)).unwrap_or(Screen { area: [0, 0, 1920, 1080], main: true, ..Default::default() })
}

/// How many dots a measure of the panels' own takes. Growing with the screen, a panel takes the
/// same share of any; on a screen that stands upright its width counts.
pub fn unit(c: &Cfg, s: &Screen) -> f32 {
    if !c.place.adapt {
        return 1.0;
    }
    (s.high() / 1080.0).min(s.wide() / 1280.0).clamp(0.4, 5.0)
}

/// Under which name a screen's own places are kept, if it has any.
fn own(p: &Place, s: &Screen) -> Option<String> {
    match (p.per_monitor, p.per_size) {
        (false, false) => None,
        (true, false) => Some(s.name.clone()),
        (false, true) => Some(s.size()),
        (true, true) => Some(format!("{} {}", s.name, s.size())),
    }
}

/// The places on a screen.
pub fn spots(p: &Place, s: &Screen) -> Spots {
    own(p, s).and_then(|k| p.own.get(&k).copied()).unwrap_or(p.spots)
}

pub fn set_spots(p: &mut Place, s: &Screen, to: Spots) {
    match own(p, s) {
        Some(k) => {
            p.own.insert(k, to);
        }
        None => p.spots = to,
    }
}

pub fn of(spots: &Spots, which: Which) -> Spot {
    match which {
        Which::Report => spots.report,
        Which::Board => spots.board,
        Which::App => spots.app,
    }
}

pub fn of_mut(spots: &mut Spots, which: Which) -> &mut Spot {
    match which {
        Which::Report => &mut spots.report,
        Which::Board => &mut spots.board,
        Which::App => &mut spots.app,
    }
}

/// Where the top left corner of something so wide and high goes, in dots.
pub fn stand(spot: &Spot, area: [i32; 4], [w, h]: [f32; 2], unit: f32, inside: bool) -> [i32; 2] {
    let (l, t, r, b) = (area[0] as f32, area[1] as f32, area[2] as f32, area[3] as f32);
    let edge = spot.margin * unit;
    let (x, y) = if spot.at == Nine::Custom {
        (l + (r - l - w) * spot.free[0], t + (b - t - h) * spot.free[1])
    } else {
        let (across, down) = (spot.at.place() % 3, spot.at.place() / 3);
        let x = [l + edge, (l + r - w) / 2.0, r - edge - w][across];
        let y = [t + edge, (t + b - h) / 2.0, b - edge - h][down];
        (x + spot.x * unit, y + spot.y * unit)
    };
    let (x, y) = if inside { (keep(x, l, r - w), keep(y, t, b - h)) } else { (keep(x, l - w + 60.0, r - 60.0), keep(y, t, b - 40.0)) };
    [x.round() as i32, y.round() as i32]
}

/// Between two ends; where there isn't room for both, the first counts.
fn keep(v: f32, from: f32, to: f32) -> f32 {
    v.min(to).max(from)
}

/// The place of something that was dragged to a corner of so many dots.
pub fn dropped(was: &Spot, area: [i32; 4], [w, h]: [f32; 2], at: [i32; 2]) -> Spot {
    let share = |at: i32, from: i32, to: i32, long: f32| {
        let free = (to - from) as f32 - long;
        if free > 1.0 { ((at - from) as f32 / free).clamp(0.0, 1.0) } else { 0.5 }
    };
    Spot { at: Nine::Custom, x: 0.0, y: 0.0, margin: was.margin, free: [share(at[0], area[0], area[2], w), share(at[1], area[1], area[3], h)] }
}

/// A place of one's own that is just where one of the nine is becomes that one: it then stays
/// right when the panel or the screen gets another size.
pub fn settled(own: Spot, area: [i32; 4], size: [f32; 2], unit: f32, inside: bool) -> Spot {
    let at = stand(&own, area, size, unit, inside);
    let near = |n: &Spot| {
        let there = stand(n, area, size, unit, inside);
        (there[0] - at[0]).abs() <= 2 && (there[1] - at[1]).abs() <= 2
    };
    Nine::ALL.iter().filter(|n| **n != Nine::Custom).map(|n| Spot { margin: own.margin, ..super::cfg::spot(*n) }).find(near).unwrap_or(own)
}

/// A line something snapped to: whether it stands upright, and where.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Guide {
    pub upright: bool,
    pub at: i32,
}

/// Where something dragged comes to rest: at the edge of the screen, its middle, or in line with
/// another panel, when it is as near as that. Everything in dots; `others` are their edges.
pub fn snap(p: &Place, area: [i32; 4], [w, h]: [f32; 2], at: [i32; 2], unit: f32, margin: f32, others: &[[i32; 4]]) -> ([i32; 2], Vec<Guide>) {
    let near = p.snap * unit;
    let mut out = at;
    let mut guides = Vec::new();
    for (axis, long) in [w, h].into_iter().enumerate() {
        let (from, to) = (area[axis] as f32, area[axis + 2] as f32);
        let edge = margin * unit;
        // Where its corner would go, and the line it would then stand on.
        let mut lines: Vec<(f32, f32)> = Vec::new();
        if p.edges {
            lines.extend([(from + edge, from + edge), (to - edge - long, to - edge), (from, from), (to - long, to)]);
        }
        if p.middles {
            lines.push(((from + to - long) / 2.0, (from + to) / 2.0));
        }
        if p.others {
            for o in others {
                let (a, b) = (o[axis] as f32, o[axis + 2] as f32);
                lines.extend([(a, a), (b - long, b), (b + edge / 2.0, b), (a - edge / 2.0 - long, a), ((a + b - long) / 2.0, (a + b) / 2.0)]);
            }
        }
        let v = at[axis] as f32;
        if let Some(best) = lines.into_iter().filter(|l| (l.0 - v).abs() <= near).min_by(|a, b| (a.0 - v).abs().total_cmp(&(b.0 - v).abs())) {
            out[axis] = best.0.round() as i32;
            guides.push(Guide { upright: axis == 0, at: best.1.round() as i32 });
        }
    }
    (out, guides)
}

/// Where the scoreboard is while it is up, for the report to keep clear of it.
static BOARD: Mutex<Option<[i32; 4]>> = Mutex::new(None);

pub fn set_board(at: Option<[i32; 4]>) {
    *BOARD.lock().unwrap_or_else(|e| e.into_inner()) = at;
}

pub fn board() -> Option<[i32; 4]> {
    *BOARD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Moves one thing out of another's way, whichever way is the shortest that keeps it on the
/// screen. Where there is no room for both it goes as far as the edge, to where it covers the
/// least of the other.
pub fn aside(area: [i32; 4], one: [i32; 4], other: [i32; 4], gap: i32) -> [i32; 2] {
    let meet = one[0] < other[2] && other[0] < one[2] && one[1] < other[3] && other[1] < one[3];
    let (w, h) = (one[2] - one[0], one[3] - one[1]);
    if !meet {
        return [one[0], one[1]];
    }
    let ways = [[other[2] + gap, one[1]], [other[0] - gap - w, one[1]], [one[0], other[3] + gap], [one[0], other[1] - gap - h]];
    let onto = |a: [i32; 2]| [a[0].min(area[2] - w).max(area[0]), a[1].min(area[3] - h).max(area[1])];
    let covers = |a: &[i32; 2]| i64::from((other[2].min(a[0] + w) - other[0].max(a[0])).max(0)) * i64::from((other[3].min(a[1] + h) - other[1].max(a[1])).max(0));
    ways.into_iter().map(onto).chain([[one[0], one[1]]]).min_by_key(|a| (covers(a), (a[0] - one[0]).abs() + (a[1] - one[1]).abs())).unwrap_or([one[0], one[1]])
}

#[cfg(test)]
mod tests {
    use super::super::cfg::spot;
    use super::*;

    fn screen(x: i32, y: i32, w: i32, h: i32) -> Screen {
        Screen { name: "one".into(), area: [x, y, x + w, y + h], main: false }
    }

    /// Everything the prompt for this names, and a few that go wrong easily: screens to the left
    /// of the main one and above it, and one that stands upright.
    fn many() -> Vec<Screen> {
        let sizes = [(1280, 720), (1366, 768), (1600, 900), (1920, 1080), (1920, 1200), (2560, 1440), (2560, 1600), (3440, 1440), (3840, 1600), (3840, 2160), (1080, 1920), (1440, 2560)];
        sizes.iter().flat_map(|(w, h)| [screen(0, 0, *w, *h), screen(-*w, 0, *w, *h), screen(1920, -400, *w, *h), screen(-300, -*h, *w, *h)]).collect()
    }

    #[test]
    fn every_place_is_on_every_screen() {
        let c = Cfg::default();
        for s in many() {
            let u = unit(&c, &s);
            for at in Nine::ALL {
                for size in [[368.0 * u, 420.0 * u], [1218.0 * u, 764.0 * u]] {
                    let [x, y] = stand(&spot(*at), s.area, size, u, true);
                    assert!(x >= s.area[0] && y >= s.area[1] && x as f32 + size[0] <= s.area[2] as f32 + 1.0 && y as f32 + size[1] <= s.area[3] as f32 + 1.0, "{at:?} on {s:?}");
                }
            }
        }
    }

    #[test]
    fn the_report_stands_in_the_middle_of_the_right_side() {
        let c = Cfg::default();
        let s = screen(0, 0, 1920, 1080);
        assert_eq!((unit(&c, &s), stand(&spot(Nine::Right), s.area, [368.0, 400.0], 1.0, true)), (1.0, [1920 - 16 - 368, 340]));
        assert_eq!(stand(&spot(Nine::Centre), s.area, [1218.0, 764.0], 1.0, true), [351, 158]);
        // The same share of a larger screen, and of one beside the main one.
        let s = screen(-2560, 0, 2560, 1440);
        let u = unit(&c, &s);
        assert_eq!(stand(&spot(Nine::Right), s.area, [368.0 * u, 400.0 * u], u, true), [-(16.0 * u + 368.0 * u).round() as i32, ((1440.0 - 400.0 * u) / 2.0f32).round() as i32]);
        // At a fixed size it stays as large as it is.
        let mut fixed = Cfg::default();
        fixed.place.adapt = false;
        assert_eq!(unit(&fixed, &s), 1.0);
    }

    #[test]
    fn what_is_dragged_is_found_there_again() {
        for s in many() {
            let size = [300.0, 200.0];
            for at in [[s.area[0] + 40, s.area[1] + 90], [s.area[2] - 300, s.area[3] - 200], [s.area[0], s.area[1]]] {
                let to = dropped(&spot(Nine::Right), s.area, size, at);
                let back = stand(&to, s.area, size, 1.0, true);
                assert!((back[0] - at[0]).abs() <= 1 && (back[1] - at[1]).abs() <= 1, "{at:?} {back:?}");
            }
            // Off the screen it comes to its edge.
            let to = dropped(&spot(Nine::Right), s.area, size, [s.area[2] + 900, s.area[1] - 900]);
            assert_eq!(stand(&to, s.area, size, 1.0, true), [s.area[2] - 300, s.area[1]]);
        }
        // A screen that has shrunk or gone doesn't leave it out of reach.
        let to = dropped(&spot(Nine::Right), [0, 0, 3840, 2160], [300.0, 200.0], [3500, 1900]);
        let [x, y] = stand(&to, [0, 0, 1280, 720], [300.0, 200.0], 1.0, true);
        assert!(x <= 980 && y <= 520);
    }

    #[test]
    fn it_snaps_to_what_is_near() {
        let p = Place::default();
        let area = [0, 0, 1920, 1080];
        let go = |p: &Place, at, others: &[[i32; 4]]| snap(p, area, [400.0, 300.0], at, 1.0, 16.0, others);
        assert_eq!(go(&p, [20, 395], &[]), ([16, 390], vec![Guide { upright: true, at: 16 }, Guide { upright: false, at: 540 }]));
        assert_eq!(go(&p, [500, 200], &[]), ([500, 200], vec![]));
        assert_eq!(go(&p, [1510, 700], &[]).0, [1504, 700]);
        // In line with another panel, or beside it.
        assert_eq!(go(&p, [604, 605], &[[600, 100, 900, 600]]).0, [600, 608]);
        let mut off = p.clone();
        (off.edges, off.middles, off.others) = (false, false, false);
        assert_eq!(go(&off, [20, 395], &[[24, 0, 90, 90]]), ([20, 395], vec![]));
    }

    #[test]
    fn it_goes_out_of_the_way() {
        let area = [0, 0, 1920, 1080];
        // Beside each other they stay; over each other the report goes the shortest way it can.
        assert_eq!(aside(area, [1536, 300, 1904, 700], [300, 158, 1518, 922], 8), [1536, 300]);
        assert_eq!(aside(area, [1500, 300, 1868, 700], [300, 158, 1518, 922], 8), [1526, 300]);
        assert_eq!(aside(area, [1480, 300, 1900, 500], [300, 258, 1518, 822], 8), [1480, 50]);
        // The edge of the screen is near enough where that is clear of it as well.
        assert_eq!(aside(area, [1500, 300, 1900, 500], [300, 258, 1518, 822], 8), [1520, 300]);
        // Where there isn't room for both, as far as it goes: it covers less of it than before.
        assert_eq!(aside([0, 0, 1280, 720], [896, 200, 1264, 600], [100, 50, 1180, 670], 8), [896, 320]);
        // With no way to cover less it stays.
        assert_eq!(aside(area, [900, 300, 1300, 700], [0, 0, 1920, 1080], 8), [900, 300]);
    }

    #[test]
    fn a_screen_can_have_places_of_its_own() {
        let mut p = Place::default();
        let (a, b) = (screen(0, 0, 1920, 1080), screen(1920, 0, 2560, 1440));
        let mut to = p.spots;
        to.report.at = Nine::TopLeft;
        set_spots(&mut p, &a, to);
        assert_eq!((p.own.len(), spots(&p, &b).report.at), (0, Nine::TopLeft));
        p.per_size = true;
        to.report.at = Nine::Bottom;
        set_spots(&mut p, &b, to);
        assert_eq!((spots(&p, &a).report.at, spots(&p, &b).report.at), (Nine::TopLeft, Nine::Bottom));
    }
}
