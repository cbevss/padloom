//! The score, read off the screen. For games that give out no score of their own, Padloom looks
//! at two small parts of the screen the game is on, the ones the user drew round each team's
//! number, and reads the digits with the text reader built into Windows. It only looks: the game
//! is not touched, and nothing it sees is saved or sent anywhere.

use crate::model::{Area, ScoreAreas};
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

/// How often the screen is looked at while the game is in front.
/// How soon a number just read is looked at again, to see it twice before it counts.
const EVERY: Duration = Duration::from_millis(1500);
/// How tall a number is made before it is read: small digits read badly.
const READ_HEIGHT: usize = 72;
/// How many times the number is laid side by side: one digit alone is often read as nothing.
const COPIES: usize = 5;

static WANT: Mutex<Option<ScoreAreas>> = Mutex::new(None);
static NOW: Mutex<Option<(String, [u32; 2])>> = Mutex::new(None);
static STILL: Mutex<Option<Arc<Still>>> = Mutex::new(None);
static TAKE_AT: Mutex<Option<Instant>> = Mutex::new(None);
static CHECK: Mutex<Option<[Area; 2]>> = Mutex::new(None);
static CHECKED: Mutex<Option<(u64, [Area; 2], [Option<u32>; 2])>> = Mutex::new(None);
static TROUBLE: Mutex<Option<String>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Says what to read: the areas of the game running, or nothing. Called often; costs nothing.
pub fn sync(areas: Option<ScoreAreas>) {
    let areas = areas.filter(|a| a.mine.is_set() && a.theirs.is_set());
    if areas.is_some() {
        start();
    }
    let mut now = lock(&NOW);
    if now.as_ref().map(|n| &n.0) != areas.as_ref().map(|a| &a.game) {
        *now = None;
    }
    *lock(&WANT) = areas;
}

/// The score last read from the game running, yours first.
pub fn current() -> Option<[u32; 2]> {
    lock(&NOW).as_ref().map(|n| n.1)
}

/// Takes a picture of the screen in front after `wait`, for the areas to be drawn on.
pub fn take_picture_in(wait: Duration) {
    start();
    *lock(&TAKE_AT) = Some(Instant::now() + wait);
}

/// Seconds left before the picture is taken, while one is on its way.
pub fn picture_in() -> Option<f32> {
    lock(&TAKE_AT).map(|t| t.saturating_duration_since(Instant::now()).as_secs_f32())
}

pub fn still() -> Option<Arc<Still>> {
    lock(&STILL).clone()
}

/// Asks what the reader makes of these two areas of the picture taken. Called often.
pub fn check(areas: [Area; 2]) {
    *lock(&CHECK) = Some(areas);
}

/// What was read in the picture taken, for those areas: yours, then theirs.
pub fn checked(areas: [Area; 2]) -> Option<[Option<u32>; 2]> {
    let id = still()?.id;
    lock(&CHECKED).as_ref().filter(|c| c.0 == id && c.1 == areas).map(|c| c.2)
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
    let mut next_id = 1u64;
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let due = lock(&TAKE_AT).is_some_and(|t| Instant::now() >= t);
        if due {
            *lock(&TAKE_AT) = None;
            if let Some(shot) = screen::monitor_in_front().and_then(screen::grab) {
                *lock(&STILL) = Some(Arc::new(Still { id: next_id, shot, game: crate::platform::running_game() }));
                next_id += 1;
            }
        }
        let ask = *lock(&CHECK);
        if let (Some(areas), Some(still)) = (ask, still()) {
            let done = lock(&CHECKED).as_ref().is_some_and(|c| c.0 == still.id && c.1 == areas);
            if !done {
                let read = areas.map(|a| a.is_set().then(|| crop(&still.shot, a)).and_then(|s| reader.number(&s)));
                *lock(&CHECKED) = Some((still.id, areas, read));
            }
        }
        let want = lock(&WANT).clone();
        let Some(want) = want else {
            last = None;
            settled = true;
            continue;
        };
        // The game's own wait between looks; a number not yet seen twice is checked again sooner.
        let wait = if settled { Duration::from_secs_f32(want.every_secs.clamp(*ScoreAreas::EVERY.start(), *ScoreAreas::EVERY.end())) } else { EVERY };
        if looked.elapsed() < wait || !crate::platform::foreground_is_game() {
            continue;
        }
        looked = Instant::now();
        let Some(mon) = screen::monitor_in_front() else { continue };
        let read = [want.mine, want.theirs].map(|a| screen::grab(within(mon, a)).and_then(|s| reader.number(&s)));
        let [Some(mine), Some(theirs)] = read else {
            settled = true;
            continue;
        };
        let pair = [mine, theirs];
        settled = last == Some(pair);
        if settled {
            let mut now = lock(&NOW);
            // Only if this game is still the one wanted.
            if lock(&WANT).as_ref().is_some_and(|w| w.game == want.game) {
                *now = Some((want.game.clone(), pair));
            }
        }
        last = Some(pair);
    }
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

/// A number's picture made ready to read: grown, turned to black digits on white whatever its
/// colours were, and laid side by side `COPIES` times. Gives grey dots, and the size.
pub fn prepare(shot: &Shot) -> (Vec<u8>, usize, usize) {
    let grey: Vec<u8> = shot.rgba.chunks_exact(4).map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8).collect();
    let by = (READ_HEIGHT as f32 / shot.h.max(1) as f32).clamp(1.0, 12.0);
    let (w, h) = (((shot.w as f32 * by) as usize).max(1), ((shot.h as f32 * by) as usize).max(1));
    let big = image::GrayImage::from_raw(shot.w as u32, shot.h as u32, grey).map(|g| image::imageops::resize(&g, w as u32, h as u32, image::imageops::FilterType::CatmullRom).into_raw()).unwrap_or_else(|| vec![255; w * h]);
    let cut = otsu(&big);
    // The digits are the smaller share of the picture; they are made the black part.
    let light = big.iter().filter(|&&v| v > cut).count();
    let digits_light = light * 2 < big.len();
    let ink: Vec<bool> = big.iter().map(|&v| (v > cut) == digits_light).collect();
    // Only the digits themselves are kept: the rows and columns with ink in them.
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| ink[y * w + x])).collect();
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| ink[y * w + x])).collect();
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) = (cols.first(), cols.last(), rows.first(), rows.last()) else { return (vec![255; 4], 2, 2) };
    let (gw, gh) = (x1 - x0 + 1, y1 - y0 + 1);
    // Between the copies stands an 8 Padloom draws itself. Windows reads a run of mixed digits
    // far better than one digit said over, a lone "1" above all.
    let mark = mark_glyph(gh);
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

/// The digit that stands between the copies.
const MARK: char = '8';

/// The mark drawn `h` dots tall in a font every Windows has: its ink, row after row, and its
/// width. None when no such font is there; the copies then stand alone.
fn mark_glyph(h: usize) -> Option<(Vec<bool>, usize)> {
    use ab_glyph::{Font, FontVec, PxScale};
    static FONT: std::sync::OnceLock<Option<FontVec>> = std::sync::OnceLock::new();
    let font = FONT
        .get_or_init(|| {
            let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
            ["arialbd.ttf", "segoeuib.ttf", "arial.ttf"].iter().find_map(|f| FontVec::try_from_vec(std::fs::read(dir.join(f)).ok()?).ok())
        })
        .as_ref()?;
    // Drawn once to see how tall it comes out, then again at the height wanted.
    let tall = font.outline_glyph(font.glyph_id(MARK).with_scale(PxScale::from(100.0)))?.px_bounds().height();
    let glyph = font.outline_glyph(font.glyph_id(MARK).with_scale(PxScale::from(100.0 * h as f32 / tall)))?;
    let b = glyph.px_bounds();
    let w = (b.width().ceil() as usize).max(1);
    let mut dots = vec![false; w * h];
    glyph.draw(|x, y, cover| {
        if cover > 0.5 && (x as usize) < w && (y as usize) < h {
            dots[y as usize * w + x as usize] = true;
        }
    });
    Some((dots, w))
}

/// The grey level that best splits a picture into its dark and its light part.
fn otsu(grey: &[u8]) -> u8 {
    let mut hist = [0u64; 256];
    for &v in grey {
        hist[v as usize] += 1;
    }
    let total = grey.len() as f64;
    let sum: f64 = hist.iter().enumerate().map(|(i, &n)| i as f64 * n as f64).sum();
    let (mut below, mut sum_below, mut best, mut cut) = (0f64, 0f64, -1f64, 127u8);
    for (i, &n) in hist.iter().enumerate() {
        below += n as f64;
        sum_below += i as f64 * n as f64;
        let above = total - below;
        if below == 0.0 || above == 0.0 {
            continue;
        }
        let spread = below * above * (sum_below / below - (sum - sum_below) / above).powi(2);
        if spread > best {
            best = spread;
            cut = i as u8;
        }
    }
    cut
}

/// The number in what was read off the copies laid side by side.
/// Letters often mistaken for digits are taken as those digits; anything else is no number.
pub fn number_in(words: &[String]) -> Option<u32> {
    let digits = |w: &str| -> Option<String> {
        // Specks read as marks (a stray ' or .) are not part of the number.
        let s: String = w.chars().filter(|c| !matches!(c, '\'' | '.' | ',' | '`' | '"' | '-' | '_' | ':' | ';')).map(|c| match c { 'O' | 'o' | 'D' | 'Q' | 'ø' | 'Ø' => '0', 'I' | 'l' | '|' | 'i' | '!' => '1', 'S' | 's' => '5', 'B' => '8', 'Z' | 'z' => '2', c => c }).collect();
        s.chars().all(|c| c.is_ascii_digit()).then_some(s)
    };
    // Read as one run, an 8 between every copy: "8787878787 8" for a 7. It counts when it is
    // that pattern exactly, one number said `COPIES` times over, and not otherwise.
    let mut run = String::new();
    for w in words {
        run.push_str(&digits(w)?);
    }
    number_in_run(&run, true).or_else(|| number_in_run(&run, false))
}

fn number_in_run(run: &str, marked: bool) -> Option<u32> {
    let marks = if marked { COPIES + 1 } else { 0 };
    let n = run.len().checked_sub(marks)? / COPIES;
    if n * COPIES + marks != run.len() || !(1..=3).contains(&n) {
        return None;
    }
    let step = n + marked as usize;
    let unit = &run[marked as usize..step];
    let fits = (0..COPIES).all(|c| run[c * step + marked as usize..(c + 1) * step] == *unit) && (!marked || (0..=COPIES).all(|c| run.as_bytes()[c * step] == MARK as u8));
    fits.then(|| unit.parse().ok()).flatten()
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

    /// The words Windows reads in a grey picture.
    fn words(&self, grey: &[u8], w: usize, h: usize) -> windows::core::Result<Vec<String>> {
        use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
        let writer = windows::Storage::Streams::DataWriter::new()?;
        let bgra: Vec<u8> = grey.iter().flat_map(|&g| [g, g, g, 255]).collect();
        writer.WriteBytes(&bgra)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
        let read = self.0.RecognizeAsync(&bitmap)?.join()?;
        let mut words = Vec::new();
        for line in read.Lines()? {
            for word in line.Words()? {
                words.push(word.Text()?.to_string());
            }
        }
        Ok(words)
    }

    /// The number shown in a picture of nothing but that number.
    pub fn number(&self, shot: &Shot) -> Option<u32> {
        if shot.w < 2 || shot.h < 2 {
            return None;
        }
        let (grey, w, h) = prepare(shot);
        number_in(&self.words(&grey, w, h).ok()?)
    }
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
    format!("area {}x{} dots, words {:?}, number {:?}", part.w, part.h, words, reader.number(&part))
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

    /// Looks at the real screen, so it is run by hand: `cargo test -- --ignored the_screen`.
    #[test]
    #[ignore]
    fn the_screen_can_be_pictured() {
        let mon = screen::monitor_in_front().expect("a screen in front");
        let shot = screen::grab([mon[0], mon[1], 200, 100]).expect("a picture of it");
        assert_eq!((shot.w, shot.h, shot.rgba.len()), (200, 100, 200 * 100 * 4));
        assert!(shot.rgba.chunks_exact(4).all(|p| p[3] == 255));
    }
}
