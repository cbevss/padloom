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

struct Note {
    text: String,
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
    *note = Some(Note { text: text.to_string(), since, until: now + stay });
    drop(note);
    if !RUNNING.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("padloom-notes".into()).spawn(run);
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
    let wide: Vec<u16> = text.encode_utf16().collect();
    let px = |v: f32| (v * scale).round() as i32;
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let face: Vec<u16> = "Segoe UI Semibold\0".encode_utf16().collect();
        let font = CreateFontW(-px(15.0), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let old_font = SelectObject(dc, font);
        let mut size = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut size, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        let (pad_x, pad_y, bar) = (px(16.0), px(10.0), px(4.0));
        let w = (size.right + pad_x * 2 + bar + px(6.0)).min(px(900.0));
        let h = size.bottom + pad_y * 2;
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        let mut out = vec![0u8; (w * h * 4) as usize];
        if !bmp.is_null() && !bits.is_null() {
            let old_bmp = SelectObject(dc, bmp);
            let dots = std::slice::from_raw_parts_mut(bits as *mut u8, out.len());
            // The dark card, with the accent's bar down its left edge.
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    let c = if x < bar { [0xFF, 0x6C, 0x7C] } else { [0x1C, 0x18, 0x17] };
                    dots[i..i + 3].copy_from_slice(&c);
                }
            }
            SetBkMode(dc, 1);
            SetTextColor(dc, 0x00F2F2F2);
            let mut at = RECT { left: bar + pad_x, top: pad_y, right: w - pad_x, bottom: h - pad_y };
            DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut at, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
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
        DeleteObject(font);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        (w, h, out)
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Where the banner goes: the work area of the screen the window in front is on, and that screen's scale.
fn screen() -> (RECT, f32) {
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
            let showing = lock().as_ref().filter(|n| n.until > now).map(|n| (n.text.clone(), n.since, n.until));
            match showing {
                Some((text, since, until)) => {
                    quiet_since = now;
                    // It fades in quickly and out a little slower.
                    let come = (now.duration_since(since).as_secs_f32() / 0.12).min(1.0);
                    let go = (until.duration_since(now).as_secs_f32() / 0.25).min(1.0);
                    let alpha = (235.0 * come.min(go)) as u8;
                    let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 1 };
                    if text != drawn {
                        let (area, scale) = screen();
                        let (w, h, dots) = render(&text, scale);
                        let screen_dc = GetDC(std::ptr::null_mut());
                        let dc = CreateCompatibleDC(screen_dc);
                        let mut info: BITMAPINFO = std::mem::zeroed();
                        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
                        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                        let bmp = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
                        if !bmp.is_null() && !bits.is_null() {
                            std::ptr::copy_nonoverlapping(dots.as_ptr(), bits as *mut u8, dots.len());
                            let old = SelectObject(dc, bmp);
                            let at = POINT { x: (area.left + area.right - w) / 2, y: area.top + (28.0 * scale) as i32 };
                            let (sz, zero) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
                            UpdateLayeredWindow(hwnd, screen_dc, &at, &sz, dc, &zero, 0, &blend, ULW_ALPHA);
                            SelectObject(dc, old);
                            DeleteObject(bmp);
                            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                            size = (w, h);
                            drawn = text;
                        }
                        DeleteDC(dc);
                        ReleaseDC(std::ptr::null_mut(), screen_dc);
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
