//! Notes on screen while you play: "Clip saved", "Configuration 2" and the like. One small banner
//! at the top of the screen the game is on. It never takes the keyboard or the mouse, clicks go
//! straight through it, and it is gone in a moment. A game in exclusive full screen draws over it;
//! borderless and windowed games show it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// One line of a card: its words, how big, what colour (red, green, blue) and whether in bold.
#[derive(Clone)]
pub struct Line {
    pub text: String,
    pub size: f32,
    pub colour: [u8; 3],
    pub strong: bool,
}

/// A picture for a card: square, each dot red, green, blue and how solid, the colours already
/// scaled by how solid it is.
#[derive(Clone)]
pub struct Art {
    pub side: u32,
    pub dots: Vec<u8>,
}

impl Art {
    /// A square PNG, read.
    pub fn of(png: &[u8]) -> Option<Art> {
        let mut img = image::load_from_memory(png).ok()?.to_rgba8();
        if img.width() != img.height() {
            return None;
        }
        // Scaled by how solid first, so that shrinking it never drags in the colour of clear dots.
        for p in img.pixels_mut() {
            let a = p.0[3] as u32;
            for k in 0..3 {
                p.0[k] = (p.0[k] as u32 * a / 255) as u8;
            }
        }
        Some(Art { side: img.width(), dots: img.into_raw() })
    }

    /// The same picture at another size; never made larger than it is.
    pub fn sized(&self, side: u32) -> Art {
        if side >= self.side || side == 0 {
            return self.clone();
        }
        let Some(img) = image::RgbaImage::from_raw(self.side, self.side, self.dots.clone()) else { return self.clone() };
        Art { side, dots: image::imageops::resize(&img, side, side, image::imageops::FilterType::Lanczos3).into_raw() }
    }
}

/// The card after a match, in the Tracker tab's look: the result and score over a wash of the
/// result's colour, the rank and its badge at the right, two rows of figures, and tags.
/// Colours are red, green, blue.
#[derive(Clone, Default)]
pub struct Card {
    pub accent: [u8; 3],
    pub outcome: String,
    pub score: String,
    pub map: String,
    pub playlist: String,
    pub rank: String,
    pub rank_colour: [u8; 3],
    pub points: String,
    pub change: String,
    pub change_colour: [u8; 3],
    /// What each figure is, the figure, and its colour; drawn five to a row.
    pub figures: Vec<(String, String, [u8; 3])>,
    pub tags: Vec<(String, [u8; 3])>,
    pub credit: String,
    pub art: Option<Art>,
    /// Only a row of figures, for during a match: no result, no score.
    pub strip: bool,
}

impl Card {
    /// Everything the card says, to tell one card from the next.
    pub fn words(&self) -> String {
        let all: Vec<&str> = self.figures.iter().map(|f| f.1.as_str()).chain(self.tags.iter().map(|t| t.0.as_str())).collect();
        format!("{} {} {} {} {} {} {}", self.outcome, self.score, self.map, self.rank, self.points, self.change, all.join(" "))
    }
}

struct Note {
    text: String,
    /// The after-match card, when this is one; a plain note has none.
    card: Option<std::sync::Arc<Card>>,
    /// When it was first asked for (it fades in from here) and when it should be gone.
    since: Instant,
    until: Instant,
}

static NOTE: Mutex<Option<Note>> = Mutex::new(None);
static ON: AtomicBool = AtomicBool::new(true);
static RUNNING: AtomicBool = AtomicBool::new(false);

fn lock() -> std::sync::MutexGuard<'static, Option<Note>> {
    NOTE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The setting: off shows nothing.
pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

fn put(text: &str, stay: Duration) {
    if !ON.load(Ordering::Relaxed) || text.is_empty() {
        return;
    }
    let now = Instant::now();
    let mut note = lock();
    // The same words again keep the banner up instead of fading it in afresh.
    let since = note.as_ref().filter(|n| n.text == text && n.until > now).map_or(now, |n| n.since);
    *note = Some(Note { text: text.to_string(), card: None, since, until: now + stay });
    drop(note);
    start();
}

const ACCENT: [u8; 3] = [0x7C, 0x6C, 0xFF];

fn start() {
    if !RUNNING.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("padloom-notes".into()).spawn(run);
    }
}

/// Shows the after-match card in the top right corner. It has its own setting, so the notes'
/// setting doesn't hide it.
pub fn card(card: Card, stay: Duration) {
    let now = Instant::now();
    *lock() = Some(Note { text: card.words(), card: Some(std::sync::Arc::new(card)), since: now, until: now + stay });
    start();
}

/// The card that is up, with its figures brought up to date in place. It stays no longer for
/// it, and one that has gone stays gone.
pub fn renew(card: Card) {
    if let Some(n) = lock().as_mut().filter(|n| n.until > Instant::now() && n.card.as_ref().is_some_and(|c| !c.strip)) {
        (n.text, n.card) = (card.words(), Some(std::sync::Arc::new(card)));
    }
}

/// Takes the card away before its time.
pub fn drop_card() {
    let mut note = lock();
    if note.as_ref().is_some_and(|n| n.card.as_ref().is_some_and(|c| !c.strip)) {
        *note = None;
    }
}

/// Shows a match's figures so far as a strip, its numbers renewed in place. A note or a card
/// being shown goes first.
pub fn strip(strip: Card, stay: Duration) {
    let now = Instant::now();
    let mut note = lock();
    let up = note.as_ref().filter(|n| n.until > now);
    let is_strip = |n: &Note| n.card.as_ref().is_some_and(|c| c.strip);
    if up.is_some_and(|n| !is_strip(n)) {
        return;
    }
    let since = up.map_or(now, |n| n.since);
    *note = Some(Note { text: strip.words(), card: Some(std::sync::Arc::new(strip)), since, until: now + stay });
    drop(note);
    start();
}

/// Takes a strip away: the match it told of is over or was left.
pub fn drop_strip() {
    let mut note = lock();
    if note.as_ref().is_some_and(|n| n.card.as_ref().is_some_and(|c| c.strip)) {
        *note = None;
    }
}

/// Shows a note for a couple of seconds.
pub fn show(text: &str) {
    put(text, Duration::from_millis(2400));
}

/// Shows a note for as long as this keeps being called (a radial menu's choice, say).
pub fn hold(text: &str) {
    put(text, Duration::from_millis(220));
}

/// The banner as a picture: width, height, and its dots as blue, green, red and how solid, each
/// colour already scaled by how solid it is (what Windows wants for a see-through window).
pub fn render(text: &str, scale: f32) -> (i32, i32, Vec<u8>) {
    render_lines(&[Line { text: text.to_string(), size: 15.0, colour: [0xF2, 0xF2, 0xF2], strong: true }], ACCENT, scale)
}

/// A card of lines as a picture, in the same form as `render`.
pub fn render_lines(lines: &[Line], accent: [u8; 3], scale: f32) -> (i32, i32, Vec<u8>) {
    let px = |v: f32| (v * scale).round() as i32;
    let many = lines.len() > 1;
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let wides: Vec<Vec<u16>> = lines.iter().map(|l| l.text.encode_utf16().collect()).collect();
        let fonts: Vec<_> = lines
            .iter()
            .map(|l| {
                let face: Vec<u16> = if l.strong { "Segoe UI Semibold\0" } else { "Segoe UI\0" }.encode_utf16().collect();
                CreateFontW(-px(l.size), 0, 0, 0, if l.strong { 600 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr())
            })
            .collect();
        let old_font = SelectObject(dc, fonts[0]);
        let mut sizes = Vec::new();
        for (wide, font) in wides.iter().zip(&fonts) {
            SelectObject(dc, *font);
            let mut size = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut size, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            sizes.push((size.right, size.bottom));
        }
        let (pad_x, pad_y, bar, gap) = (px(16.0), px(if many { 14.0 } else { 10.0 }), px(if many { 5.0 } else { 4.0 }), px(5.0));
        let text_h = sizes.iter().map(|s| s.1).sum::<i32>() + gap * (lines.len() as i32 - 1);
        let w = (sizes.iter().map(|s| s.0).max().unwrap_or(0) + pad_x * 2 + bar + px(6.0)).min(px(900.0));
        let h = text_h + pad_y * 2;
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        let mut out = vec![0u8; (w * h * 4) as usize];
        if !bmp.is_null() && !bits.is_null() {
            let old_bmp = SelectObject(dc, bmp);
            let dots = std::slice::from_raw_parts_mut(bits as *mut u8, out.len());
            // The dark card, with the accent's bar down its left edge. A card of several lines
            // also carries a wash of its colour, strongest at the top.
            let edge = [accent[2], accent[1], accent[0]];
            for y in 0..h {
                let wash = if many { 0.22 * (1.0 - y as f32 / h as f32).powi(2) } else { 0.0 };
                let base = [0x1C_u8, 0x18, 0x17].map(|c| c as f32);
                let back = [0, 1, 2].map(|k| (base[k] + (edge[k] as f32 - base[k]) * wash) as u8);
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    dots[i..i + 3].copy_from_slice(if x < bar { &edge } else { &back });
                }
            }
            SetBkMode(dc, 1);
            let mut top = pad_y;
            for (n, line) in lines.iter().enumerate() {
                SelectObject(dc, fonts[n]);
                SetTextColor(dc, line.colour[0] as u32 | (line.colour[1] as u32) << 8 | (line.colour[2] as u32) << 16);
                let mut at = RECT { left: bar + pad_x, top, right: w - pad_x, bottom: top + sizes[n].1 };
                DrawTextW(dc, wides[n].as_ptr(), wides[n].len() as i32, &mut at, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
                top += sizes[n].1 + gap;
            }
            GdiFlush();
            // Round the corners: each dot is as solid as it is inside the rounded shape.
            let r = px(9.0) as f32;
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let dx = (r - fx).max(fx - (w as f32 - r)).max(0.0);
                    let dy = (r - fy).max(fy - (h as f32 - r)).max(0.0);
                    let a = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                    let i = ((y * w + x) * 4) as usize;
                    for k in 0..3 {
                        out[i + k] = (dots[i + k] as f32 * a) as u8;
                    }
                    out[i + 3] = (255.0 * a) as u8;
                }
            }
            dots.copy_from_slice(&out);
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
        }
        SelectObject(dc, old_font);
        for font in fonts {
            DeleteObject(font);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        (w, h, out)
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Where the banner goes: the work area of the screen the window in front is on, and that screen's scale.
pub(crate) fn screen() -> (RECT, f32) {
    unsafe {
        // Dev aid: PADLOOM_NOTES_OTHER_SCREEN puts notes on a screen that isn't the main one.
        let mut monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        if std::env::var("PADLOOM_NOTES_OTHER_SCREEN").is_ok() {
            unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
                unsafe {
                    let mut info: MONITORINFO = std::mem::zeroed();
                    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(m, &mut info) != 0 && info.dwFlags & MONITORINFOF_PRIMARY == 0 {
                        *(out as *mut HMONITOR) = m;
                        return 0;
                    }
                    1
                }
            }
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut monitor as *mut HMONITOR as LPARAM);
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let dc = GetDC(std::ptr::null_mut());
        let scale = GetDeviceCaps(dc, LOGPIXELSY as _) as f32 / 96.0;
        ReleaseDC(std::ptr::null_mut(), dc);
        (info.rcWork, scale.clamp(1.0, 3.0))
    }
}

/// The after-match card as a picture, in the same form as `render`.
pub fn render_card(card: &Card, scale: f32) -> (i32, i32, Vec<u8>) {
    const PANEL: [u8; 3] = [0x11, 0x16, 0x21];
    const HAIR: [u8; 3] = [0x26, 0x2F, 0x42];
    const TEXT: [u8; 3] = [0xEE, 0xF2, 0xF8];
    const MUTED: [u8; 3] = [0x98, 0xA5, 0xBA];
    let px = |v: f32| (v * scale).round() as i32;
    let (w, pad, bar, head) = (px(452.0), px(18.0), px(4.0), if card.strip { 0 } else { px(86.0) });
    // A strip is one row, as wide as it needs to be.
    let across = if card.strip { card.figures.len().max(1) } else { 5 };
    let w = if card.strip { bar + pad * 2 + px(74.0) * across as i32 } else { w };
    let rows = card.figures.chunks(across).count() as i32;
    let tags_h = if card.tags.is_empty() { 0 } else { px(30.0) };
    let credit_h = if card.credit.is_empty() { px(6.0) } else { px(32.0) };
    let h = head + px(8.0) + rows * px(50.0) + tags_h + credit_h;
    let mix = |a: [u8; 3], b: [u8; 3], t: f32| [0, 1, 2].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t) as u8);
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        let mut out = vec![0u8; (w * h * 4) as usize];
        if !bmp.is_null() && !bits.is_null() {
            let old_bmp = SelectObject(dc, bmp);
            let dots = std::slice::from_raw_parts_mut(bits as *mut u8, out.len());
            // The slate, its top washed with the result's colour from the left, a hairline under
            // that, and the result's colour down the left edge. Dots are blue, green, red.
            for y in 0..h {
                for x in 0..w {
                    let c = if x < bar {
                        card.accent
                    } else if y < head {
                        mix(PANEL, card.accent, 0.36 * (1.0 - x as f32 / w as f32).powf(1.4) + 0.03)
                    } else if y == head && !card.strip {
                        HAIR
                    } else {
                        PANEL
                    };
                    let i = ((y * w + x) * 4) as usize;
                    dots[i..i + 3].copy_from_slice(&[c[2], c[1], c[0]]);
                }
            }
            SetBkMode(dc, 1);
            // Writes words at a place, or only measures them; says how wide they are.
            let words = |text: &str, size: f32, strong: bool, colour: [u8; 3], left: i32, top: i32, right: i32, flags: u32, draw: bool| -> i32 {
                // Windows breaks on being handed no words at all: a match without a rank has some.
                if text.is_empty() {
                    return 0;
                }
                let wide: Vec<u16> = text.encode_utf16().collect();
                let face: Vec<u16> = if strong { "Segoe UI Semibold\0" } else { "Segoe UI\0" }.encode_utf16().collect();
                let font = CreateFontW(-px(size), 0, 0, 0, if strong { 600 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
                let old = SelectObject(dc, font);
                let mut size = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut size, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                if draw && right > left {
                    SetTextColor(dc, colour[0] as u32 | (colour[1] as u32) << 8 | (colour[2] as u32) << 16);
                    let mut at = RECT { left, top, right, bottom: top + size.bottom };
                    DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut at, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | flags);
                }
                SelectObject(dc, old);
                DeleteObject(font);
                size.right
            };
            let left = bar + pad;
            // The tags' backs go down before any words are written on them.
            let mut tags = Vec::new();
            let mut x = left;
            let tags_top = head + px(8.0) + rows * px(50.0) + px(2.0);
            for (text, colour) in &card.tags {
                let wide = words(text, 11.5, true, *colour, 0, 0, 0, 0, false) + px(14.0);
                // The ones there is no room for are left out.
                if x + wide > w - pad {
                    break;
                }
                for y in tags_top..(tags_top + px(20.0)).min(h) {
                    for xx in x..(x + wide).min(w) {
                        // Its corners are cut, a dot or two, so it reads as a tag.
                        let (ex, ey) = ((xx - x).min(x + wide - 1 - xx), (y - tags_top).min(tags_top + px(20.0) - 1 - y));
                        if ex + ey < px(2.0) {
                            continue;
                        }
                        let i = ((y * w + xx) * 4) as usize;
                        let c = mix(PANEL, *colour, 0.2);
                        dots[i..i + 3].copy_from_slice(&[c[2], c[1], c[0]]);
                    }
                }
                tags.push((text, *colour, x));
                x += wide + px(6.0);
            }
            // The result and score at the left, the map beside them.
            let art = card.art.as_ref().map(|a| a.sized(px(62.0).max(1) as u32));
            let art_left = w - pad - art.as_ref().map_or(0, |a| a.side as i32 + px(10.0));
            words(&card.outcome, 12.5, true, card.accent, left, px(11.0), w / 2, 0, true);
            let score = words(&card.score, 31.0, true, TEXT, left, px(28.0), w / 2, 0, true);
            let rank_wide = [(&card.change, 18.0), (&card.rank, 13.0), (&card.points, 12.0)].iter().map(|(t, s)| words(t, *s, true, TEXT, 0, 0, 0, 0, false)).max().unwrap_or(0);
            let map_right = art_left - rank_wide - px(12.0);
            words(&card.map, 15.5, true, TEXT, left + score + px(14.0), px(34.0), map_right, 0, true);
            words(&card.playlist, 12.0, false, MUTED, left + score + px(14.0), px(56.0), map_right, 0, true);
            // The rank at the right, beside its badge: what the match gave, the rank, its points.
            words(&card.change, 18.0, true, card.change_colour, map_right, px(13.0), art_left, DT_RIGHT, true);
            words(&card.rank, 13.0, true, card.rank_colour, map_right, px(40.0), art_left, DT_RIGHT, true);
            words(&card.points, 12.0, false, MUTED, map_right, px(59.0), art_left, DT_RIGHT, true);
            // The figures, five to a row.
            let cell = (w - left - pad) / across as i32;
            for (n, (label, value, colour)) in card.figures.iter().enumerate() {
                let (cx, cy) = (left + cell * (n % across) as i32, head + px(12.0) + px(50.0) * (n / across) as i32);
                let small = [11.0, 10.0].into_iter().find(|s| words(label, *s, false, MUTED, 0, 0, 0, 0, false) <= cell - px(6.0)).unwrap_or(9.5);
                words(label, small, false, MUTED, cx, cy, cx + cell - px(6.0), 0, true);
                // A long figure is written smaller, so that all of it shows.
                let size = [19.0, 17.0, 15.0].into_iter().find(|s| words(value, *s, true, *colour, 0, 0, 0, 0, false) <= cell - px(6.0)).unwrap_or(13.5);
                words(value, size, true, *colour, cx, cy + px(15.0 + (19.0 - size) * 0.7), cx + cell - px(6.0), 0, true);
            }
            for (text, colour, x) in tags {
                words(text, 11.5, true, colour, x + px(7.0), tags_top + px(2.0), w, 0, true);
            }
            words(&card.credit, 12.0, false, MUTED, left, h - px(26.0), w - pad, 0, true);
            GdiFlush();
            if let Some(a) = &art {
                let (side, left, top) = (a.side as i32, w - pad - a.side as i32, (head - a.side as i32) / 2);
                for y in 0..side.min(h - top) {
                    for x in 0..side {
                        let (s, d) = (((y * side + x) * 4) as usize, (((top + y) * w + left + x) * 4) as usize);
                        let clear = 255 - a.dots[s + 3] as u32;
                        // The card's dots are blue, green, red; the picture's red, green, blue.
                        for k in 0..3 {
                            dots[d + k] = (a.dots[s + 2 - k] as u32 + dots[d + k] as u32 * clear / 255).min(255) as u8;
                        }
                    }
                }
            }
            // Rounded corners and a hairline round the rim: each dot is as solid as it is
            // inside the rounded shape, and takes the rim's colour at its very edge.
            let r = px(12.0) as f32;
            // A yellow one is left out: only the bar on the left has that colour.
            let rim = if card.accent == crate::tracker::GOLD { HAIR } else { mix(HAIR, card.accent, 0.4) };
            for y in 0..h {
                for x in 0..w {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let dx = (r - fx).max(fx - (w as f32 - r)).max(0.0);
                    let dy = (r - fy).max(fy - (h as f32 - r)).max(0.0);
                    let inside = r - (dx * dx + dy * dy).sqrt();
                    let a = (inside + 0.5).clamp(0.0, 1.0);
                    let edge = (1.6 * scale.max(1.0) - inside).clamp(0.0, 1.0) * if x < bar { 0.0 } else { 1.0 };
                    let i = ((y * w + x) * 4) as usize;
                    for k in 0..3 {
                        let c = dots[i + k] as f32 + (rim[2 - k] as f32 - dots[i + k] as f32) * edge;
                        out[i + k] = (c * a) as u8;
                    }
                    out[i + 3] = (255.0 * a) as u8;
                }
            }
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        (w, h, out)
    }
}

/// Shows a picture (dots as `render` makes them) in a see-through window, over everything else,
/// without taking the keyboard or the mouse. Says whether it could.
pub(crate) fn put_picture(hwnd: HWND, at: POINT, w: i32, h: i32, dots: &[u8], alpha: u8) -> bool {
    put_picture_in(hwnd, at, w, h, dots, alpha, true)
}

/// The same; with `up` false it stays under whatever is over it now.
pub(crate) fn put_picture_in(hwnd: HWND, at: POINT, w: i32, h: i32, dots: &[u8], alpha: u8, up: bool) -> bool {
    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen_dc);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        let made = !bmp.is_null() && !bits.is_null() && dots.len() == (w * h * 4) as usize;
        if made {
            std::ptr::copy_nonoverlapping(dots.as_ptr(), bits as *mut u8, dots.len());
            let old = SelectObject(dc, bmp);
            let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 1 };
            let (sz, zero) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
            UpdateLayeredWindow(hwnd, screen_dc, &at, &sz, dc, &zero, 0, &blend, ULW_ALPHA);
            SelectObject(dc, old);
            if up {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        made
    }
}

fn run() {
    unsafe {
        let class: Vec<u16> = "PadloomNote\0".encode_utf16().collect();
        let module = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null());
        let mut drawn = String::new();
        let mut size = (0, 0);
        let mut quiet_since = Instant::now();
        while !hwnd.is_null() {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            let now = Instant::now();
            let showing = lock().as_ref().filter(|n| n.until > now).map(|n| (n.text.clone(), n.card.clone(), n.since, n.until));
            match showing {
                Some((text, card, since, until)) => {
                    quiet_since = now;
                    // It fades in quickly and out a little slower.
                    let come = (now.duration_since(since).as_secs_f32() / 0.12).min(1.0);
                    let go = (until.duration_since(now).as_secs_f32() / 0.25).min(1.0);
                    let alpha = (235.0 * come.min(go)) as u8;
                    let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 1 };
                    if text != drawn {
                        let (area, scale) = screen();
                        let (w, h, dots) = match &card {
                            Some(card) => render_card(card, scale),
                            None => render(&text, scale),
                        };
                        // A note sits top centre; a card keeps out of the way in the top right corner.
                        let x = if card.is_none() { (area.left + area.right - w) / 2 } else { area.right - w - (24.0 * scale) as i32 };
                        if put_picture(hwnd, POINT { x, y: area.top + (28.0 * scale) as i32 }, w, h, &dots, alpha) {
                            size = (w, h);
                            drawn = text;
                        }
                    } else if size.0 > 0 {
                        UpdateLayeredWindow(hwnd, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null(), 0, &blend, ULW_ALPHA);
                    }
                    std::thread::sleep(Duration::from_millis(16));
                }
                None => {
                    if !drawn.is_empty() {
                        ShowWindow(hwnd, SW_HIDE);
                        drawn.clear();
                    }
                    // With nothing to say for a while, the window and its thread go away.
                    if now.duration_since(quiet_since) > Duration::from_secs(20) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
        }
        if !hwnd.is_null() {
            DestroyWindow(hwnd);
        }
        RUNNING.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_note_is_drawn_with_round_corners_and_its_words() {
        let (w, h, dots) = super::render("Clip saved", 1.0);
        assert!(w > 80 && h > 24 && dots.len() == (w * h * 4) as usize);
        // The very corner is clear, the middle is solid, and some dots are the words' light colour.
        assert_eq!(dots[3], 0);
        assert_eq!(dots[((h / 2 * w + w / 2) * 4 + 3) as usize], 255);
        assert!(dots.chunks(4).any(|d| d[0] > 200 && d[1] > 200 && d[2] > 200));
    }
}
