// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Ui/WidgetWindow.xaml.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! The battery dock: a small strip of battery rings at the side of the screen (its own process,
//! `--battery-dock`). Pointing at it opens it out to show names, clicking it opens Padloom on
//! the Battery page, and dragging moves it up, down or to the other side. It never takes the
//! keyboard from what you are doing, and it gets out of the way of full-screen apps.

use super::battery_page::{ring, sub_text, value_text};
use super::theme::*;
use crate::battery::{self, Shown};
use crate::model::Config;
use crate::storage;
use eframe::egui::{self, Color32, Rounding, Stroke, ViewportCommand, vec2};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TITLE: &str = "Padloom Battery";
/// Window width in points: the opened-out dock. Closed, only a strip of it is drawn.
const OPEN_W: f32 = 250.0;
const CLOSED_W: f32 = 50.0;
const ROW_H: f32 = 44.0;
const PAD: f32 = 6.0;

/// Where the dock sits: which screen (any point on it), which side, and how far down.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
struct Place {
    /// A point on the screen it is on, in pixels.
    anchor: [i32; 2],
    right: bool,
    /// The dock's middle, as a fraction of the screen's height.
    y: f32,
}

impl Default for Place {
    fn default() -> Self {
        Self { anchor: [0, 0], right: true, y: 0.5 }
    }
}

fn place_path() -> std::path::PathBuf {
    storage::root().join("battery-dock.json")
}

/// Dev aid: PADLOOM_DOCK_PLACE=x,y[,left] puts the dock on the screen at that point, and nothing
/// about where it sits is saved.
fn forced_place() -> Option<Place> {
    let v = std::env::var("PADLOOM_DOCK_PLACE").ok()?;
    let mut it = v.split(',');
    let x = it.next()?.trim().parse().ok()?;
    let y = it.next()?.trim().parse().ok()?;
    Some(Place { anchor: [x, y], right: it.next() != Some("left"), y: 0.5 })
}

fn load_place() -> Place {
    forced_place().or_else(|| std::fs::read(place_path()).ok().and_then(|b| serde_json::from_slice(&b).ok())).unwrap_or_default()
}

/// The usable area (without the taskbar) and the whole area of the screen a point is on.
fn screen(at: [i32; 2]) -> (RECT, RECT) {
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(POINT { x: at[0], y: at[1] }, MONITOR_DEFAULTTONEAREST), &mut info);
        (info.rcWork, info.rcMonitor)
    }
}

/// Where the window's top-left corner goes, in pixels, for a window of this size.
fn corner(place: &Place, work: &RECT, size: [i32; 2]) -> [i32; 2] {
    let x = if place.right { work.right - size[0] } else { work.left };
    let middle = work.top as f32 + place.y.clamp(0.0, 1.0) * (work.bottom - work.top) as f32;
    let y = (middle as i32 - size[1] / 2).clamp(work.top, (work.bottom - size[1]).max(work.top));
    [x, y]
}

/// The place a window dropped here belongs to: the nearer side of the screen it is on.
fn dropped(outer: &RECT) -> Place {
    let centre = [(outer.left + outer.right) / 2, (outer.top + outer.bottom) / 2];
    let (work, _) = screen(centre);
    let height = (work.bottom - work.top).max(1) as f32;
    Place { anchor: [(work.left + work.right) / 2, (work.top + work.bottom) / 2], right: centre[0] > (work.left + work.right) / 2, y: ((centre[1] - work.top) as f32 / height).clamp(0.0, 1.0) }
}

/// A full-screen app (a game, a film) is in front on the screen the dock is on.
fn fullscreen_in_front(dock_screen: &RECT) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid == std::process::id() {
            return false;
        }
        // The desktop itself covers the screen too.
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if class == "Progman" || class == "WorkerW" || class == "Shell_TrayWnd" {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(fg, &mut r);
        covers(&r, dock_screen)
    }
}

fn covers(window: &RECT, screen: &RECT) -> bool {
    window.left <= screen.left && window.top <= screen.top && window.right >= screen.right && window.bottom >= screen.bottom
}

// ---- Telling the main window to open the Battery page ----

const GOTO_PROP: &str = "PadloomGotoBattery";

/// Called by the main app every frame: true once after the dock was clicked.
pub fn take_goto(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let name = crate::platform::wide(GOTO_PROP);
    unsafe { !RemovePropW(hwnd as _, name.as_ptr()).is_null() }
}

fn open_padloom() {
    let hwnd = crate::platform::find_main_window();
    if hwnd != 0 {
        let name = crate::platform::wide(GOTO_PROP);
        unsafe { SetPropW(hwnd as _, name.as_ptr(), 1 as _) };
        crate::platform::show_window(hwnd);
    }
}

// ---- Drawing ----

/// Draws the dock inside `rect` (as wide as the opened-out dock). `open` runs from 0, a strip
/// of rings, to 1, rings with names. Returns the part that is actually covered.
pub fn paint(p: &egui::Painter, rect: egui::Rect, items: &[Shown], right: bool, open: f32, low_at: u8) -> egui::Rect {
    let pl = pal();
    let width = egui::lerp(CLOSED_W..=rect.width(), open);
    let height = items.len() as f32 * ROW_H + PAD * 2.0;
    let top = rect.center().y - height / 2.0;
    let card = if right { egui::Rect::from_min_size(egui::pos2(rect.right() - width, top), vec2(width, height)) } else { egui::Rect::from_min_size(egui::pos2(rect.left(), top), vec2(width, height)) };
    let round = if right { Rounding { nw: 10.0, sw: 10.0, ne: 0.0, se: 0.0 } } else { Rounding { nw: 0.0, sw: 0.0, ne: 10.0, se: 10.0 } };
    let fill = Color32::from_rgba_unmultiplied(pl.card.r(), pl.card.g(), pl.card.b(), 240);
    p.rect(card, round, fill, Stroke::new(1.0_f32, pl.border));
    let p = p.with_clip_rect(card);
    for (i, d) in items.iter().enumerate() {
        let row = egui::Rect::from_min_size(egui::pos2(card.left(), card.top() + PAD + i as f32 * ROW_H), vec2(card.width(), ROW_H));
        let ring_x = if right { row.right() - CLOSED_W / 2.0 } else { row.left() + CLOSED_W / 2.0 };
        ring(&p, egui::pos2(ring_x, row.center().y), 16.0, d, low_at, pl.text);
        if open > 0.05 {
            let ink = pl.text.gamma_multiply(open);
            let quiet = pl.muted.gamma_multiply(open);
            // Names sit on the inner side of the rings, so the rings never move.
            let (text_x, value_x, value_align) = if right { (card.right() - rect.width() + 14.0, ring_x - 26.0, egui::Align2::RIGHT_CENTER) } else { (ring_x + 26.0, card.left() + rect.width() - 14.0, egui::Align2::RIGHT_CENTER) };
            let value = p.text(egui::pos2(value_x, row.center().y), value_align, value_text(d), egui::FontId::new(13.5, semibold()), if d.low { pl.danger.gamma_multiply(open) } else { ink });
            let room = (value.left() - 8.0 - text_x).max(20.0);
            let fit = |text: &str, font: egui::FontId, col: Color32| {
                let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, col);
                job.wrap = egui::text::TextWrapping { max_width: room, max_rows: 1, break_anywhere: true, ..Default::default() };
                p.ctx().fonts(|f| f.layout_job(job))
            };
            let name = fit(&d.name, egui::FontId::new(13.0, semibold()), ink);
            p.galley(egui::pos2(text_x, row.center().y - 8.0 - name.size().y / 2.0), name, ink);
            let sub = fit(&sub_text(d), egui::FontId::proportional(11.0), quiet);
            p.galley(egui::pos2(text_x, row.center().y + 8.0 - sub.size().y / 2.0), sub, quiet);
        }
    }
    card
}

/// How tall the dock window is for this many devices, in points.
fn window_height(count: usize) -> f32 {
    count.max(1) as f32 * ROW_H + PAD * 2.0 + 2.0
}

struct DockApp {
    parent: Option<u32>,
    config: Config,
    config_mtime: Option<SystemTime>,
    items: Vec<Shown>,
    items_mtime: Option<SystemTime>,
    last_poll: Option<Instant>,
    place: Place,
    hwnd: isize,
    /// Whether clicks go through the window, as last told to it.
    passthrough: Option<bool>,
    /// When the pointer came onto, or left, the dock.
    over_since: Option<Instant>,
    away_since: Option<Instant>,
    open: bool,
    dragging: bool,
    fullscreen: bool,
    sized: Option<usize>,
}

impl DockApp {
    fn poll(&mut self, ctx: &egui::Context) {
        if self.last_poll.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        self.last_poll = Some(Instant::now());
        let mtime = |p: std::path::PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let m = mtime(storage::root().join("config.json"));
        if m != self.config_mtime {
            self.config_mtime = m;
            self.config = storage::load_config();
            sync(ctx, self.config.theme, self.config.accent, self.config.input_glow);
        }
        let demo = std::env::var_os("PADLOOM_SNAPSHOT_BATTERY").is_some();
        if demo {
            self.items = battery::shown(&battery::snapshot().devices, self.config.battery.low_at);
        } else {
            let m = mtime(battery::dock_path());
            if m != self.items_mtime {
                self.items_mtime = m;
                self.items = battery::read_dock();
            }
            let b = &self.config.battery;
            if !b.enabled || !b.dock || self.parent.is_some_and(|p| !crate::platform::process_alive(p)) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        if self.hwnd == 0 {
            // Found by its title: clicking the dock must never take the keyboard from a game.
            let title = crate::platform::wide(TITLE);
            let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            if !hwnd.is_null() {
                unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize) };
                self.hwnd = hwnd as isize;
            }
        }
        let (_, whole) = screen(self.place.anchor);
        self.fullscreen = fullscreen_in_front(&whole);
    }
}

impl eframe::App for DockApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        let scale = ctx.pixels_per_point();
        let hidden = self.items.is_empty() || self.fullscreen;
        let size = vec2(OPEN_W, window_height(self.items.len()));
        if self.sized != Some(self.items.len()) {
            self.sized = Some(self.items.len());
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }
        let px = [(size.x * scale).round() as i32, (size.y * scale).round() as i32];
        let lmb = crate::platform::key_is_down(0x01);
        let outer = ctx.input(|i| i.viewport().outer_rect);

        // Dropped after a drag: it belongs to the nearer side of the screen it is now on.
        if self.dragging && !lmb {
            self.dragging = false;
            if let Some(o) = outer {
                let r = RECT { left: (o.min.x * scale) as i32, top: (o.min.y * scale) as i32, right: (o.min.x * scale) as i32 + px[0], bottom: (o.min.y * scale) as i32 + px[1] };
                self.place = dropped(&r);
                if forced_place().is_none() {
                    if let Ok(data) = serde_json::to_vec_pretty(&self.place) {
                        let _ = std::fs::write(place_path(), data);
                    }
                }
            }
        }
        let (work, _) = screen(self.place.anchor);
        let want = corner(&self.place, &work, px);
        let at = outer.map(|o| [(o.min.x * scale).round() as i32, (o.min.y * scale).round() as i32]);
        if !self.dragging && at.is_none_or(|at| (at[0] - want[0]).abs() > 1 || (at[1] - want[1]).abs() > 1) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(want[0] as f32 / scale, want[1] as f32 / scale)));
        }

        // The pointer is read straight from Windows: while clicks pass through, the window
        // itself is told nothing about it.
        let mut cursor = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut cursor) };
        let t = ctx.animate_bool_with_time(egui::Id::new("dock-open"), self.open, 0.16);
        let width = egui::lerp(CLOSED_W..=OPEN_W, t) * scale;
        let (left, right) = if self.place.right { (want[0] as f32 + px[0] as f32 - width, (want[0] + px[0]) as f32) } else { (want[0] as f32, want[0] as f32 + width) };
        let over = !hidden && (cursor.x as f32) >= left && (cursor.x as f32) < right && cursor.y >= want[1] && cursor.y < want[1] + px[1];
        if over || self.dragging {
            self.away_since = None;
            let since = *self.over_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(450) && !self.dragging {
                self.open = true;
            }
        } else {
            self.over_since = None;
            let since = *self.away_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(400) {
                self.open = false;
            }
        }
        let passthrough = !(over || self.dragging);
        if self.passthrough != Some(passthrough) {
            self.passthrough = Some(passthrough);
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(passthrough));
        }

        egui::CentralPanel::default().frame(egui::Frame::none().fill(Color32::TRANSPARENT)).show(ctx, |ui| {
            if hidden {
                return;
            }
            let rect = ui.max_rect();
            let card = paint(ui.painter(), rect, &self.items, self.place.right, t, self.config.battery.low_at);
            let resp = ui.interact(card, ui.id().with("dock"), egui::Sense::click_and_drag());
            if resp.drag_started() {
                self.dragging = true;
                self.open = false;
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            } else if resp.clicked() {
                open_padloom();
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        });
        // Smooth while it is being used, slow and cheap the rest of the time.
        let busy = over || self.dragging || (t > 0.0 && t < 1.0) || self.open;
        ctx.request_repaint_after(Duration::from_millis(if busy { 16 } else { 120 }));
    }
}

/// Entry point for `Padloom.exe --battery-dock`.
pub fn run(parent: Option<u32>) -> eframe::Result<()> {
    let config = storage::load_config();
    let place = load_place();
    // The dev aid shows made-up devices; otherwise the main app's readings are shown.
    if std::env::var_os("PADLOOM_SNAPSHOT_BATTERY").is_some() {
        battery::start();
    }
    let viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_taskbar(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_active(false)
        .with_always_on_top()
        .with_inner_size([OPEN_W, window_height(1)])
        // Off every screen until it is put in its place, so it never flashes somewhere else.
        .with_position([-32000.0, -32000.0])
        .with_icon(egui::IconData { rgba: crate::icon::render(64), width: 64, height: 64 });
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            apply(&cc.egui_ctx);
            sync(&cc.egui_ctx, config.theme, config.accent, config.input_glow);
            Ok(Box::new(DockApp { parent, config, config_mtime: None, items: Vec::new(), items_mtime: None, last_poll: None, place, hwnd: 0, passthrough: None, over_since: None, away_since: None, open: false, dragging: false, fullscreen: false, sized: None }))
        }),
    )
}

/// The dock process, owned by the main app.
#[derive(Default)]
pub struct DockProc {
    child: Option<std::process::Child>,
}

impl DockProc {
    /// Starts or stops the dock to match the setting. Returns false if the dock was closed by
    /// hand, so the setting can be switched off.
    pub fn supervise(&mut self, want: bool) -> bool {
        if let Some(c) = self.child.as_mut() {
            if let Ok(Some(_)) = c.try_wait() {
                self.child = None;
                if want {
                    return false;
                }
            }
        }
        if want && self.child.is_none() {
            if let Ok(exe) = std::env::current_exe() {
                self.child = std::process::Command::new(exe).arg("--battery-dock").arg(std::process::id().to_string()).spawn().ok();
            }
        }
        true
    }
}

impl Drop for DockProc {
    fn drop(&mut self) {
        // It closes itself when Padloom goes; this only makes it prompt.
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };

    #[test]
    fn the_dock_hugs_its_side_of_the_screen() {
        let right = Place { anchor: [960, 520], right: true, y: 0.5 };
        assert_eq!(corner(&right, &WORK, [250, 100]), [1670, 470]);
        assert_eq!(corner(&Place { right: false, ..right }, &WORK, [250, 100]), [0, 470]);
        // Never off the top or bottom, however far it was dragged.
        assert_eq!(corner(&Place { y: 0.0, ..right }, &WORK, [250, 100])[1], 0);
        assert_eq!(corner(&Place { y: 1.0, ..right }, &WORK, [250, 100])[1], 940);
        // A screen to the left of the main one has negative positions.
        let left_screen = RECT { left: -1080, top: -197, right: 0, bottom: 1723 };
        assert_eq!(corner(&right, &left_screen, [250, 100]), [-250, 713]);
        // Taller than the screen: it starts at the top.
        assert_eq!(corner(&right, &WORK, [250, 2000])[1], 0);
    }

    #[test]
    fn only_a_window_over_the_whole_screen_hides_the_dock() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(covers(&screen, &screen));
        // A borderless game can be a little bigger than the screen.
        assert!(covers(&RECT { left: -8, top: -8, right: 1928, bottom: 1088 }, &screen));
        // A maximised window stops at the taskbar, and a full-screen app on another screen doesn't count.
        assert!(!covers(&RECT { left: 0, top: 0, right: 1920, bottom: 1040 }, &screen));
        assert!(!covers(&RECT { left: -1080, top: -197, right: 0, bottom: 1723 }, &screen));
        assert_eq!(window_height(0), window_height(1));
        assert!(window_height(4) > window_height(3));
    }
}
