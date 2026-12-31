// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Ui/WidgetWindow.xaml.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! The battery dock: a small strip of battery rings at the side of the screen (its own process,
//! `--battery-dock`). Pointing at it opens it out to show names, clicking it opens Padloom on
//! the Battery page, and dragging moves it up, down or to the other side. It never takes the
//! keyboard from what you are doing, and it gets out of the way of full-screen apps.

use super::battery_page::{RingFx, age, ease_out, kind_icon, level_ink, look, mix, ring_with_icon, sub_text, value_text};
use super::theme::*;
use crate::battery::{self, DockData, Shown};
use crate::model::Config;
use crate::storage;
use eframe::egui::{self, Color32, Rounding, Stroke, ViewportCommand, vec2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TITLE: &str = "Padloom Battery";
/// Window width in points: the opened-out dock. Closed, only a strip of it is drawn.
const OPEN_W: f32 = 268.0;
const CLOSED_W: f32 = 48.0;
/// At rest: a 32-point ring, its level under it, and the gap to the next.
const ITEM_H: f32 = 55.0;
/// Opened out: the title bar, a row per device, and the button under them.
const HEAD_H: f32 = 40.0;
const ROW_H: f32 = 44.0;
const FOOT_H: f32 = 44.0;
/// How long the pointer rests on the dock before it opens out, as in Joule: passing over it
/// on the way somewhere else opens nothing.
/// The panel a click opens: every device as a card, then the ones with no battery to show.
const PANEL_W: f32 = 360.0;
const P_HEAD: f32 = 46.0;
const P_CARD: f32 = 76.0;
const P_TOGGLE: f32 = 38.0;
const P_OTHER: f32 = 46.0;
const P_FOOT: f32 = 34.0;
/// Tucked away: the bar that shows, and how much of the edge around it reaches for the pointer.
const HANDLE: egui::Vec2 = vec2(5.0, 56.0);
const HANDLE_REACH: egui::Vec2 = vec2(20.0, 160.0);
const OPEN_AFTER: Duration = Duration::from_millis(700);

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

fn take(hwnd: isize, prop: &str) -> bool {
    if hwnd == 0 {
        return false;
    }
    let name = crate::platform::wide(prop);
    unsafe { !RemovePropW(hwnd as _, name.as_ptr()).is_null() }
}

/// Called by the main app every frame: true once after the dock asked for Padloom.
pub fn take_goto(hwnd: isize) -> bool {
    take(hwnd, GOTO_PROP)
}

fn tell_padloom(prop: &str, show: bool) {
    let hwnd = crate::platform::find_main_window();
    if hwnd != 0 {
        let name = crate::platform::wide(prop);
        unsafe { SetPropW(hwnd as _, name.as_ptr(), 1 as _) };
        if show {
            crate::platform::show_window(hwnd);
        }
    }
}

// ---- Drawing ----

/// What the pointer can press on the opened-out dock.
pub struct Parts {
    pub card: egui::Rect,
    pub refresh: egui::Rect,
    pub button: egui::Rect,
}

/// How one frame of the dock or the panel is drawn.
pub struct View<'a> {
    pub right: bool,
    /// How far open, eased: 0 the smaller shape, 1 the larger.
    pub open: f32,
    /// The same without easing, and which way it is going: the rows come in one after another.
    pub raw: f32,
    pub opening: bool,
    /// Where the pointer is, to light up what it is on.
    pub pointer: Option<egui::Pos2>,
    /// A reading is running: the rings and Refresh turn.
    pub reading: bool,
    pub fx: &'a dyn Fn(&Shown) -> RingFx,
}

impl View<'_> {
    /// A still picture, for the Battery page's preview.
    pub fn still(right: bool, open: f32) -> View<'static> {
        View { right, open, raw: open, opening: true, pointer: None, reading: false, fx: &|_| RingFx::default() }
    }

    /// How far the `k`th part has arrived: 40 ms after the one before it, as in Joule.
    fn arrived(&self, k: usize) -> f32 {
        if self.opening { ease_out((self.raw * 420.0 - k as f32 * 40.0) / 300.0) } else { 0.2 + 0.8 * self.raw }
    }
}

/// At rest: one ring per device with its level under it.
pub fn closed_size(count: usize) -> egui::Vec2 {
    vec2(CLOSED_W, 20.0 + count.max(1) as f32 * ITEM_H - 8.0)
}

/// Opened out: a title with Refresh, a row per device, and the way into Padloom.
pub fn open_size(count: usize) -> egui::Vec2 {
    vec2(OPEN_W, HEAD_H + count.max(1) as f32 * ROW_H + FOOT_H)
}

/// How brightly the thing under the pointer is lit: 150 ms to light, as Joule's hover.
fn lit(p: &egui::Painter, id: impl std::hash::Hash, rect: egui::Rect, pointer: Option<egui::Pos2>) -> f32 {
    p.ctx().animate_bool_with_time(egui::Id::new(("battery-dock-lit", id)), pointer.is_some_and(|at| rect.contains(at)), 0.15)
}

/// Seconds, for things that turn.
fn clock(p: &egui::Painter) -> f32 {
    p.ctx().input(|i| i.time) as f32
}

/// Draws the dock at the top of `rect` (the size of the opened-out dock), against its side.
pub fn paint(p: &egui::Painter, rect: egui::Rect, items: &[Shown], v: &View) -> Parts {
    let l = look();
    let (a, b) = (closed_size(items.len()), open_size(items.len()));
    let size = vec2(egui::lerp(a.x..=b.x, v.open), egui::lerp(a.y..=b.y, v.open));
    let card = egui::Rect::from_min_size(egui::pos2(if v.right { rect.right() - size.x } else { rect.left() }, rect.top()), size);
    paint_card(p, card, v.right);
    let spin = v.reading.then(|| clock(p) / 0.9);
    let fx = |d: &Shown| RingFx { spin, ..(v.fx)(d) };

    if v.open < 0.95 {
        let mut p = p.with_clip_rect(card);
        p.set_opacity(1.0 - v.open);
        let x = if v.right { card.right() - CLOSED_W / 2.0 } else { card.left() + CLOSED_W / 2.0 };
        for (i, d) in items.iter().enumerate() {
            let y = card.top() + 10.0 + i as f32 * ITEM_H;
            ring_with_icon(&p, egui::pos2(x, y + 16.0), 16.0, d, l.window, fx(d));
            p.text(egui::pos2(x, y + 41.0), egui::Align2::CENTER_CENTER, ts(value_text(d)), egui::FontId::proportional(10.5), if d.low { l.alert } else if d.cached { l.text3 } else { l.text });
        }
    }

    // Laid out where the opened-out dock will be, so nothing jumps while it grows.
    let whole = egui::Rect::from_min_size(egui::pos2(if v.right { rect.right() - OPEN_W } else { rect.left() }, rect.top()), b);
    let refresh = egui::Rect::from_center_size(egui::pos2(whole.right() - 22.0, whole.top() + HEAD_H / 2.0 + 1.0), vec2(28.0, 28.0));
    let button = egui::Rect::from_min_max(egui::pos2(whole.left() + 8.0, whole.bottom() - 40.0), egui::pos2(whole.right() - 8.0, whole.bottom() - 8.0));
    if v.open > 0.05 {
        let clip = p.with_clip_rect(card);
        // Each part slides in from the screen's edge and fades up, one after another.
        let edge = if v.right { 1.0 } else { -1.0 };
        let part = |k: usize| {
            let arrived = v.arrived(k);
            let mut p = clip.clone();
            p.set_opacity(arrived);
            (p, vec2(if v.opening { (1.0 - arrived) * 14.0 * edge } else { 0.0 }, 0.0))
        };
        let (hp, slide) = part(0);
        hp.text(egui::pos2(whole.left() + 12.0, refresh.center().y) + slide, egui::Align2::LEFT_CENTER, "Padloom", egui::FontId::new(12.0, semibold()), l.text2);
        hp.rect_filled(refresh.translate(slide), Rounding::same(4.0), l.card_hover.gamma_multiply(lit(p, "refresh", refresh, v.pointer)));
        refresh_icon(&hp, refresh.center() + slide, l.text, if v.reading { clock(p) * 5.0 } else { 0.0 });
        for (i, d) in items.iter().enumerate() {
            let (rp, slide) = part(i + 1);
            let row = egui::Rect::from_min_size(egui::pos2(whole.left() + 8.0, whole.top() + HEAD_H + i as f32 * ROW_H), vec2(OPEN_W - 16.0, ROW_H)).translate(slide);
            rp.rect_filled(row.shrink2(vec2(0.0, 1.0)), Rounding::same(6.0), l.card_hover.gamma_multiply(lit(p, ("row", i), row, v.pointer)));
            ring_with_icon(&rp, egui::pos2(row.left() + 22.0, row.center().y), 16.0, d, l.window, fx(d));
            let value = rp.text(egui::pos2(row.right() - 8.0, row.center().y), egui::Align2::RIGHT_CENTER, ts(value_text(d)), egui::FontId::new(14.0, semibold()), if d.low { l.alert } else if d.cached { l.text3 } else { l.text });
            let text_x = row.left() + 48.0;
            let room = (value.left() - 8.0 - text_x).max(20.0);
            let name = fit(&rp, &d.name, egui::FontId::proportional(13.0), l.text, room);
            rp.galley(egui::pos2(text_x, row.center().y - 8.0 - name.size().y / 2.0), name, l.text);
            let sub = fit(&rp, &sub_text(d), egui::FontId::proportional(11.0), l.text3, room);
            rp.galley(egui::pos2(text_x, row.center().y + 8.0 - sub.size().y / 2.0), sub, l.text3);
        }
        let (bp, slide) = part(items.len() + 1);
        bp.rect_filled(button.translate(slide), Rounding::same(4.0), mix(l.card, l.card_hover, lit(p, "open", button, v.pointer)));
        bp.text(button.center() + slide, egui::Align2::CENTER_CENTER, ts("Open Padloom"), egui::FontId::proportional(12.0), l.text2);
    }
    Parts { card, refresh, button }
}

/// One line of text, cut short if there isn't the room.
fn fit(p: &egui::Painter, text: &str, font: egui::FontId, col: Color32, room: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, col);
    job.wrap = egui::text::TextWrapping { max_width: room.max(20.0), max_rows: 1, break_anywhere: true, ..Default::default() };
    p.ctx().fonts(|f| f.layout_job(job))
}

fn paint_card(p: &egui::Painter, card: egui::Rect, right: bool) {
    let l = look();
    let round = if right { Rounding { nw: 8.0, sw: 8.0, ne: 0.0, se: 0.0 } } else { Rounding { nw: 0.0, sw: 0.0, ne: 8.0, se: 8.0 } };
    // A solid back: text over a busy screen behind the dock would be hard to read.
    p.rect(card, round, l.window, Stroke::new(1.0_f32, l.divider));
}

/// A bar whose colour runs through `stops` (how far along, colour) from left to right.
fn gradient(p: &egui::Painter, rect: egui::Rect, stops: &[(f32, Color32)]) {
    let mut mesh = egui::Mesh::default();
    for (at, col) in stops {
        let x = rect.left() + rect.width() * at;
        mesh.colored_vertex(egui::pos2(x, rect.top()), *col);
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), *col);
    }
    for i in 0..stops.len().saturating_sub(1) as u32 {
        mesh.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
        mesh.add_triangle(i * 2 + 1, i * 2 + 2, i * 2 + 3);
    }
    p.add(mesh);
}

// ---- The panel a click opens ----

/// What the pointer can press on the panel. `reports` are indexes into the other devices.
pub struct PanelParts {
    pub refresh: egui::Rect,
    pub settings: egui::Rect,
    pub toggle: Option<egui::Rect>,
    pub reports: Vec<(usize, egui::Rect)>,
}

pub fn panel_size(data: &DockData, show_others: bool) -> egui::Vec2 {
    let others = if data.others.is_empty() { 0.0 } else { P_TOGGLE + if show_others { data.others.len() as f32 * P_OTHER } else { 0.0 } };
    vec2(PANEL_W, P_HEAD + data.devices.len() as f32 * P_CARD + others + P_FOOT)
}

/// Draws the panel's contents over `whole`, the panel at its full size.
pub fn paint_panel(p: &egui::Painter, whole: egui::Rect, data: &DockData, show_others: bool, v: &View) -> PanelParts {
    let l = look();
    let (left, right) = (whole.left() + 10.0, whole.right() - 10.0);
    let head_y = whole.top() + P_HEAD / 2.0;
    // The name as Padloom writes it, its second half in the accent.
    let pad = p.text(egui::pos2(left + 6.0, head_y), egui::Align2::LEFT_CENTER, "Pad", egui::FontId::new(14.0, semibold()), l.text);
    p.text(egui::pos2(pad.right(), head_y), egui::Align2::LEFT_CENTER, "loom", egui::FontId::new(14.0, semibold()), l.accent);
    let settings = egui::Rect::from_center_size(egui::pos2(right - 14.0, head_y), vec2(28.0, 28.0));
    let refresh = settings.translate(vec2(-34.0, 0.0));
    p.rect_filled(refresh, Rounding::same(4.0), l.card_hover.gamma_multiply(lit(p, "panel-refresh", refresh, v.pointer)));
    p.rect_filled(settings, Rounding::same(4.0), l.card_hover.gamma_multiply(lit(p, "panel-settings", settings, v.pointer)));
    refresh_icon(p, refresh.center(), l.text, if v.reading { clock(p) * 5.0 } else { 0.0 });
    // Two sliders: this is the way into Padloom's Battery page.
    for (dy, knob) in [(-3.5_f32, -3.0_f32), (3.5, 3.0)] {
        let c = settings.center() + vec2(0.0, dy);
        p.line_segment([c + vec2(-6.5, 0.0), c + vec2(6.5, 0.0)], Stroke::new(1.5_f32, l.text));
        p.circle_filled(c + vec2(knob, 0.0), 2.6, l.text);
    }

    let mut y = whole.top() + P_HEAD;
    for (i, d) in data.devices.iter().enumerate() {
        let card = egui::Rect::from_min_max(egui::pos2(left, y), egui::pos2(right, y + P_CARD - 8.0));
        p.rect_filled(card, Rounding::same(6.0), mix(l.card, l.card_hover, lit(p, ("card", i), card, v.pointer)));
        let tile = egui::Rect::from_min_size(card.left_top() + vec2(12.0, 12.0), vec2(32.0, 32.0));
        p.rect_filled(tile, Rounding::same(6.0), l.tile);
        kind_icon(p, tile.center(), 18.0, &d.kind, l.text2, mix(l.window, l.text, 0.14));
        let ink = if d.low { l.alert } else if d.cached { l.text3 } else { l.text };
        // The number large, its sign small beside it.
        let value_right = egui::pos2(card.right() - 12.0, tile.center().y);
        let value = match d.percent {
            Some(n) => {
                let sign = p.text(value_right + vec2(0.0, 2.5), egui::Align2::RIGHT_CENTER, "%", egui::FontId::proportional(12.0), if d.low { l.alert } else { l.text3 });
                p.text(egui::pos2(sign.left() - 1.0, value_right.y), egui::Align2::RIGHT_CENTER, ts(n.to_string()), egui::FontId::new(20.0, semibold()), ink)
            }
            None => p.text(value_right, egui::Align2::RIGHT_CENTER, ts(value_text(d)), egui::FontId::new(16.0, semibold()), ink),
        };
        let text_x = tile.right() + 12.0;
        let room = value.left() - 10.0 - text_x;
        let name = fit(p, &d.name, egui::FontId::proportional(14.0), l.text, room);
        p.galley(egui::pos2(text_x, tile.center().y - 9.0 - name.size().y / 2.0), name, l.text);
        let mut sub = sub_text(d);
        if d.cached {
            sub += " · last known";
        }
        let sub = fit(p, &sub, egui::FontId::proportional(11.5), l.text3, room);
        p.galley(egui::pos2(text_x, tile.center().y + 9.0 - sub.size().y / 2.0), sub, l.text3);
        // The level again as a bar: Joule's ember, lit at its start and dying away at its tip,
        // over a track that fades out before the end.
        let track = egui::Rect::from_min_max(egui::pos2(text_x, card.bottom() - 12.0), egui::pos2(card.right() - 12.0, card.bottom() - 8.0));
        gradient(p, track, &[(0.0, l.track), (0.35, l.track), (1.0, l.track.gamma_multiply(0.0))]);
        let fraction = (v.fx)(d).fraction.unwrap_or_else(|| d.percent.or_else(|| d.level.as_deref().map(battery::known::approx_percent)).map_or(0.0, |n| n as f32 / 100.0));
        // A device with no battery has no level to draw.
        if fraction > 0.001 && !d.wired {
            let col = level_ink(d, &l);
            let (start, end) = if d.cached { (col, 0.6) } else { (if l.dark { mix(col, Color32::WHITE, 0.5) } else { mix(col, Color32::BLACK, 0.2) }, if d.low { 0.25 } else { 0.15 }) };
            let fill = egui::Rect::from_min_max(track.min, egui::pos2(track.left() + track.width() * fraction.min(1.0), track.bottom()));
            if !d.cached {
                // The glow under the bar.
                gradient(p, fill.expand2(vec2(0.0, 3.0)), &[(0.0, col.gamma_multiply(0.16)), (0.3, col.gamma_multiply(0.10)), (1.0, col.gamma_multiply(0.0))]);
            }
            gradient(p, fill, &[(0.0, start), (0.3, col), (1.0, col.gamma_multiply(end))]);
        }
        y += P_CARD;
    }

    let mut toggle = None;
    let mut reports = Vec::new();
    if !data.others.is_empty() {
        let row = egui::Rect::from_min_max(egui::pos2(left, y), egui::pos2(right, y + P_TOGGLE));
        p.rect_filled(row.shrink2(vec2(0.0, 3.0)), Rounding::same(4.0), l.card_hover.gamma_multiply(lit(p, "others", row, v.pointer)));
        let label = tf!("{} others ({})", if show_others { "Hide" } else { "Show" }, data.others.len());
        p.text(egui::pos2(row.left() + 8.0, row.center().y), egui::Align2::LEFT_CENTER, ts(label), egui::FontId::proportional(12.5), l.text2);
        // The arrow turns over as the list opens.
        let turn = p.ctx().animate_bool_with_time(egui::Id::new("battery-dock-others-arrow"), show_others, 0.2) * 2.0 - 1.0;
        let c = egui::pos2(row.right() - 16.0, row.center().y);
        p.add(egui::Shape::line(vec![c + vec2(-4.0, 2.0 * turn), c + vec2(0.0, -2.0 * turn), c + vec2(4.0, 2.0 * turn)], Stroke::new(1.5_f32, l.text2)));
        toggle = Some(row);
        y += P_TOGGLE;
        if show_others {
            for (i, o) in data.others.iter().enumerate() {
                let row = egui::Rect::from_min_max(egui::pos2(left, y), egui::pos2(right, y + P_OTHER));
                p.rect_filled(row.shrink2(vec2(0.0, 1.0)), Rounding::same(6.0), l.card_hover.gamma_multiply(lit(p, ("other", i), row, v.pointer)));
                let tile = egui::Rect::from_center_size(egui::pos2(row.left() + 24.0, row.center().y), vec2(30.0, 30.0));
                // A dashed outline: a device with nothing inside it to show.
                let corners = [tile.left_top(), tile.right_top(), tile.right_bottom(), tile.left_bottom(), tile.left_top()];
                p.extend(egui::Shape::dashed_line(&corners, Stroke::new(1.0_f32, l.track), 3.0, 2.0));
                kind_icon(p, tile.center(), 16.0, &o.kind, l.text3, l.window);
                let text_x = tile.right() + 12.0;
                let mut room = row.right() - 8.0 - text_x;
                if o.can_report {
                    let link = p.text(egui::pos2(row.right() - 8.0, row.center().y), egui::Align2::RIGHT_CENTER, ts("Report"), egui::FontId::proportional(12.0), l.accent);
                    let hit = link.expand2(vec2(8.0, 8.0));
                    let under = lit(p, ("report", i), hit, v.pointer);
                    p.line_segment([link.left_bottom(), link.left_bottom() + vec2(link.width() * under, 0.0)], Stroke::new(1.0_f32, l.accent));
                    reports.push((i, hit));
                    room = link.left() - 10.0 - text_x;
                }
                let name = fit(p, &o.name, egui::FontId::proportional(13.0), l.text, room);
                p.galley(egui::pos2(text_x, row.center().y - 8.0 - name.size().y / 2.0), name, l.text);
                let why = fit(p, &o.why, egui::FontId::proportional(11.0), l.text3, room);
                p.galley(egui::pos2(text_x, row.center().y + 8.0 - why.size().y / 2.0), why, l.text3);
                y += P_OTHER;
            }
        }
    }

    let read = if v.reading {
        "Reading…".to_string()
    } else {
        match data.when {
            Some(secs) => {
                let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(secs, |d| d.as_secs());
                tf!("Last read {}", age(Duration::from_secs(now.saturating_sub(secs))))
            }
            None => "Not read yet".to_string(),
        }
    };
    p.line_segment([egui::pos2(whole.left(), whole.bottom() - P_FOOT), egui::pos2(whole.right(), whole.bottom() - P_FOOT)], Stroke::new(1.0_f32, l.divider));
    p.text(egui::pos2(left + 6.0, whole.bottom() - P_FOOT / 2.0), egui::Align2::LEFT_CENTER, ts(read), egui::FontId::proportional(11.5), l.text3);
    PanelParts { refresh, settings, toggle, reports }
}

/// How tall the dock window is for this many devices, in points.
fn window_height(data: &DockData) -> f32 {
    let count = data.devices.len();
    open_size(count).y.max(closed_size(count).y).max(panel_size(data, true).y) + 2.0
}

// ---- Motion ----

/// One thing that opens and closes, with Joule's motion (Ui/Motion.cs): it arrives on a long
/// soft curve and leaves on a quick one, and always leaves faster than it arrived.
#[derive(Default)]
struct Motion {
    at: f32,
    opening: bool,
}

impl Motion {
    fn step(&mut self, on: bool, dt: f32, arrive: f32, leave: f32) -> f32 {
        self.opening = on;
        self.at = if on { (self.at + dt / arrive).min(1.0) } else { (self.at - dt / leave).max(0.0) };
        self.eased()
    }

    fn eased(&self) -> f32 {
        if self.opening { ease_out(self.at) } else { 1.0 - (1.0 - self.at).powi(3) }
    }

    fn moving(&self) -> bool {
        self.at > 0.0 && self.at < 1.0
    }
}

/// What a device's ring was last told, to move it when that changes.
struct Ring {
    from: f32,
    to: f32,
    since: Instant,
    low: bool,
    /// When the low-battery beats began.
    warned: Option<Instant>,
}

fn level_of(d: &Shown) -> f32 {
    d.percent.or_else(|| d.level.as_deref().map(battery::known::approx_percent)).map_or(1.0, |n| n as f32 / 100.0)
}

/// The ring's size through Joule's warning: after 0.65 s, two beats (to 1.12, then 1.10).
fn beat(elapsed: f32) -> f32 {
    let t = elapsed - 0.65;
    let keys = [(0.0, 1.0), (0.18, 1.12), (0.40, 1.0), (0.58, 1.10), (0.90, 1.0)];
    for pair in keys.windows(2) {
        let ((t0, v0), (t1, v1)) = (pair[0], pair[1]);
        if t >= t0 && t < t1 {
            return v0 + (v1 - v0) * (t - t0) / (t1 - t0);
        }
    }
    1.0
}

struct DockApp {
    parent: Option<u32>,
    config: Config,
    config_mtime: Option<SystemTime>,
    data: DockData,
    items_mtime: Option<SystemTime>,
    last_poll: Option<Instant>,
    place: Place,
    /// Whether clicks go through the window, as last told to it.
    passthrough: Option<bool>,
    /// When the pointer came onto, or left, the dock.
    over_since: Option<Instant>,
    away_since: Option<Instant>,
    open: bool,
    dragging: bool,
    fullscreen: bool,
    sized: Option<(usize, usize)>,
    /// The panel a click opens, and whether its list of other devices is open.
    panel: bool,
    show_others: bool,
    opening: Motion,
    paneling: Motion,
    /// Tucked away, the dock is a thin bar until the pointer reaches it.
    revealed: bool,
    revealing: Motion,
    rings: HashMap<String, Ring>,
}

impl DockApp {
    /// Notes each device's level, so a ring runs to a new value and beats twice when it
    /// turns low.
    fn track_rings(&mut self) {
        let now = Instant::now();
        for d in &self.data.devices {
            let to = level_of(d);
            match self.rings.get_mut(&d.key) {
                Some(r) => {
                    if (r.to - to).abs() > 0.001 {
                        let run = ease_out(now.duration_since(r.since).as_secs_f32() / 0.5);
                        *r = Ring { from: r.from + (r.to - r.from) * run, to, since: now, low: r.low, warned: r.warned };
                    }
                    if d.low && !r.low {
                        r.warned = Some(now);
                    }
                    r.low = d.low;
                }
                // Seen for the first time: the ring fills from empty, and a low one says so.
                None => {
                    self.rings.insert(d.key.clone(), Ring { from: 0.0, to, since: now, low: d.low, warned: d.low.then_some(now) });
                }
            }
        }
        if self.rings.len() > self.data.devices.len() {
            let devices = &self.data.devices;
            self.rings.retain(|key, _| devices.iter().any(|d| &d.key == key));
        }
    }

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
            sync_lang(ctx, self.config.language);
            sync(ctx, self.config.theme, self.config.accent, self.config.input_glow);
        }
        let demo = std::env::var_os("PADLOOM_SNAPSHOT_BATTERY").is_some();
        if demo {
            let snap = battery::snapshot();
            self.data = battery::dock_data(&snap.devices, self.config.battery.low_at, snap.when, snap.reading || std::env::var_os("PADLOOM_DOCK_READING").is_some());
        } else {
            let m = mtime(battery::dock_path());
            if m != self.items_mtime {
                self.items_mtime = m;
                self.data = battery::read_dock();
            }
            let b = &self.config.battery;
            if !b.enabled || !b.dock || self.parent.is_some_and(|p| !crate::platform::process_alive(p)) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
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
        let hidden = self.data.devices.is_empty() || self.fullscreen;
        let size = vec2(PANEL_W, window_height(&self.data));
        let shape = (self.data.devices.len(), self.data.others.len());
        if self.sized != Some(shape) {
            self.sized = Some(shape);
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
        // Joule's timings: the dock opens out in 420 ms and closes in 220.
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let t = self.opening.step(self.open, dt, 0.42, 0.22);
        let (a, b) = (closed_size(self.data.devices.len()), open_size(self.data.devices.len()));
        let tp = self.paneling.step(self.panel, dt, 0.30, 0.16);
        self.track_rings();
        let dock = vec2(egui::lerp(a.x..=b.x, t), egui::lerp(a.y..=b.y, t));
        let pan = panel_size(&self.data, self.show_others);
        let (width, height) = (egui::lerp(dock.x..=pan.x, tp) * scale, egui::lerp(dock.y..=pan.y, tp) * scale);
        let (left, right) = if self.place.right { (want[0] as f32 + px[0] as f32 - width, (want[0] + px[0]) as f32) } else { (want[0] as f32, want[0] as f32 + width) };
        let mut over = !hidden && (cursor.x as f32) >= left && (cursor.x as f32) < right && cursor.y >= want[1] && (cursor.y as f32) < want[1] as f32 + height;
        // Tucked away (as Joule's "hide by itself"): only the bar is there to point at, and
        // reaching it brings the dock out.
        let autohide = self.config.battery.dock_autohide && std::env::var_os("PADLOOM_DOCK_PANEL").is_none();
        if autohide && !self.revealed && !self.dragging {
            let mid = want[1] as f32 + a.y * scale / 2.0;
            let reach = (HANDLE_REACH.y * scale / 2.0).min(px[1] as f32);
            let (x0, x1) = if self.place.right { ((want[0] + px[0]) as f32 - HANDLE_REACH.x * scale, (want[0] + px[0]) as f32) } else { (want[0] as f32, want[0] as f32 + HANDLE_REACH.x * scale) };
            over = !hidden && (cursor.x as f32) >= x0 && (cursor.x as f32) < x1 && (cursor.y as f32) >= (mid - reach).max(want[1] as f32) && (cursor.y as f32) < mid + reach;
            self.revealed = over;
        }
        // It slides out in 300 ms and back in 200, as Joule's does.
        let shown = self.revealing.step(!autohide || self.revealed || self.dragging, dt, 0.30, 0.20);
        if over || self.dragging {
            self.away_since = None;
            let since = *self.over_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= OPEN_AFTER && !self.dragging {
                self.open = true;
            }
        } else {
            self.over_since = None;
            let since = *self.away_since.get_or_insert_with(Instant::now);
            // The panel forgives a slip of the hand for longer.
            // (Dev aid: PADLOOM_DOCK_PANEL keeps the panel open, to look at it without a pointer.)
            if since.elapsed() >= Duration::from_millis(if self.panel { 900 } else { 400 }) && std::env::var_os("PADLOOM_DOCK_PANEL").is_none() {
                self.open = false;
                self.panel = false;
                self.revealed = false;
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
            let right = self.place.right;
            let l = look();
            let window = ui.max_rect();
            if shown < 1.0 {
                // The bar: Joule's handle, in the accent, with a dot on it when a battery is low.
                let mid = window.top() + a.y / 2.0;
                let x = if right { window.right() - HANDLE.x } else { window.left() };
                let bar = egui::Rect::from_min_size(egui::pos2(x, mid - HANDLE.y / 2.0), HANDLE);
                let round = if right { Rounding { nw: 3.0, sw: 3.0, ne: 0.0, se: 0.0 } } else { Rounding { nw: 0.0, sw: 0.0, ne: 3.0, se: 3.0 } };
                let fade = 1.0 - shown;
                ui.painter().rect_filled(bar, round, l.accent.gamma_multiply(0.85 * fade));
                if self.data.devices.iter().any(|d| d.low) {
                    let dot = egui::pos2(if right { window.right() - 6.5 } else { window.left() + 6.5 }, bar.top() - 9.0);
                    ui.painter().circle(dot, 4.5, l.alert.gamma_multiply(fade), Stroke::new(2.0_f32, Color32::from_black_alpha((115.0 * fade) as u8)));
                }
                if shown <= 0.0 {
                    return;
                }
            }
            // Sliding out from the edge: the whole dock moves and fades up together.
            let rect = window.translate(vec2((1.0 - shown) * a.x * if right { 1.0 } else { -1.0 }, 0.0));
            let mut slid = ui.painter().clone();
            slid.set_opacity(shown);
            let pointer = ui.input(|i| i.pointer.hover_pos());
            let now = Instant::now();
            let rings = &self.rings;
            let fx = |d: &Shown| match rings.get(&d.key) {
                Some(r) => {
                    let run = now.duration_since(r.since).as_secs_f32() / 0.5;
                    RingFx {
                        fraction: Some(r.from + (r.to - r.from) * ease_out(run)),
                        spark: run < 1.0 && r.to > r.from,
                        scale: r.warned.map_or(1.0, |w| beat(now.duration_since(w).as_secs_f32())),
                        spin: None,
                    }
                }
                None => RingFx::default(),
            };
            let hand = |r: egui::Response| r.on_hover_cursor(egui::CursorIcon::PointingHand);
            if tp > 0.0 {
                // The panel, growing out of the dock.
                let size = vec2(egui::lerp(dock.x..=pan.x, tp), egui::lerp(dock.y..=pan.y, tp));
                let card = egui::Rect::from_min_size(egui::pos2(if right { rect.right() - size.x } else { rect.left() }, rect.top()), size);
                let whole = egui::Rect::from_min_size(egui::pos2(if right { rect.right() - pan.x } else { rect.left() }, rect.top()), pan);
                paint_card(&slid, card, right);
                let mut p = slid.with_clip_rect(card);
                p.set_opacity(tp * shown);
                let view = View { right, open: tp, raw: self.paneling.at, opening: self.paneling.opening, pointer, reading: self.data.reading, fx: &fx };
                // The contents rise a little into place as they fade up.
                let parts = paint_panel(&p, whole.translate(vec2(0.0, (1.0 - tp) * 8.0)), &self.data, self.show_others, &view);
                ui.interact(card, ui.id().with("panel"), egui::Sense::click());
                if tp > 0.9 {
                    if hand(ui.interact(parts.refresh, ui.id().with("panel-refresh"), egui::Sense::click())).on_hover_text(tx("Read the devices again")).clicked() {
                        battery::ask_refresh();
                        self.data.reading = true;
                    }
                    if hand(ui.interact(parts.settings, ui.id().with("panel-settings"), egui::Sense::click())).on_hover_text(tx("Open Padloom's Battery page")).clicked() {
                        tell_padloom(GOTO_PROP, true);
                    }
                    if parts.toggle.is_some_and(|r| hand(ui.interact(r, ui.id().with("panel-others"), egui::Sense::click())).clicked()) {
                        self.show_others = !self.show_others;
                    }
                    for (i, r) in parts.reports {
                        let tip = "Opens a private report on padloom.app in your browser, already filled in with what this device says it is (never a serial number). You only type what the device is, then press Send.";
                        if hand(ui.interact(r, ui.id().with(("panel-report", i)), egui::Sense::click())).on_hover_text(tx(tip)).clicked() {
                            let o = &self.data.others[i];
                            crate::report::open_battery(o.name.clone(), o.hardware_id.clone(), o.kind.clone());
                        }
                    }
                }
                return;
            }
            let view = View { right, open: t, raw: self.opening.at, opening: self.opening.opening, pointer, reading: self.data.reading, fx: &fx };
            let parts = paint(&slid, rect, &self.data.devices, &view);
            let resp = ui.interact(parts.card, ui.id().with("dock"), egui::Sense::click_and_drag());
            if resp.drag_started() {
                self.dragging = true;
                self.open = false;
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            } else if resp.clicked() {
                // A click opens the panel: every device, and the ones Padloom can't read.
                self.panel = true;
            }
            hand(resp);
            // Refresh only exists opened out: pointing at the dock never reads anything by itself.
            if t > 0.9 {
                let refresh = hand(ui.interact(parts.refresh, ui.id().with("dock-refresh"), egui::Sense::click())).on_hover_text(tx("Read the devices again"));
                if refresh.clicked() {
                    battery::ask_refresh();
                        self.data.reading = true;
                }
                if hand(ui.interact(parts.button, ui.id().with("dock-open"), egui::Sense::click())).clicked() {
                    tell_padloom(GOTO_PROP, true);
                }
            }
        });
        // Smooth while it is being used, slow and cheap the rest of the time.
        let ringing = self.rings.values().any(|r| r.since.elapsed() < Duration::from_millis(600) || r.warned.is_some_and(|w| w.elapsed() < Duration::from_millis(1700)));
        let busy = over || self.dragging || self.revealing.moving() || self.opening.moving() || self.paneling.moving() || self.open || self.panel || self.data.reading || ringing;
        ctx.request_repaint_after(Duration::from_millis(if busy { 16 } else { 120 }));
    }
}

/// The styles of a window that has no button on the taskbar and no place in Alt+Tab.
fn unlisted(style: u32) -> u32 {
    style & !WS_EX_APPWINDOW | WS_EX_TOOLWINDOW
}

/// Keeps a window off the taskbar for good. What draws the dock writes the window's styles anew
/// each time clicks start or stop passing through it, the one that asks for a button on the taskbar
/// among them, so setting them once doesn't last: they are put right as they are written.
fn unlist(hwnd: HWND) {
    unsafe {
        SetWindowSubclass(hwnd, Some(keep_unlisted), 1, 0);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, unlisted(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32) as isize);
    }
}

unsafe extern "system" fn keep_unlisted(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, _: usize) -> LRESULT {
    unsafe {
        let done = DefSubclassProc(hwnd, msg, wparam, lparam);
        if msg == WM_STYLECHANGING && wparam as i32 == GWL_EXSTYLE {
            if let Some(styles) = (lparam as *mut STYLESTRUCT).as_mut() {
                styles.styleNew = unlisted(styles.styleNew);
            }
        } else if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(keep_unlisted), id);
        }
        done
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
        .with_inner_size([PANEL_W, window_height(&DockData::default())])
        // Off every screen until it is put in its place, so it never flashes somewhere else.
        .with_position([-32000.0, -32000.0])
        .with_icon(egui::IconData { rgba: crate::icon::render(64), width: 64, height: 64 });
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            // Before it is first shown, so that the taskbar never hears of it.
            if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
                unlist(h.hwnd.get() as HWND);
            }
            apply(&cc.egui_ctx);
            sync(&cc.egui_ctx, config.theme, config.accent, config.input_glow);
            Ok(Box::new(DockApp { parent, config, config_mtime: None, data: DockData::default(), items_mtime: None, last_poll: None, place, passthrough: None, over_since: None, away_since: None, open: false, dragging: false, fullscreen: false, sized: None, panel: std::env::var_os("PADLOOM_DOCK_PANEL").is_some(), show_others: true, opening: Motion::default(), paneling: Motion::default(), revealed: false, revealing: Motion::default(), rings: HashMap::new() }))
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
    fn the_dock_stays_off_the_taskbar_whatever_is_written_over_it() {
        unsafe {
            // A window nobody sees, with the styles the dock's is made with.
            let class = crate::platform::wide("STATIC");
            let hwnd = CreateWindowExW(WS_EX_APPWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            assert!(!hwnd.is_null());
            let listed = || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_APPWINDOW | WS_EX_TOOLWINDOW);
            assert_eq!(listed(), WS_EX_APPWINDOW);
            unlist(hwnd);
            assert_eq!(listed(), WS_EX_TOOLWINDOW);
            // Clicks pass through it and then don't, over and over, and the rest is as it was written.
            for through in [WS_EX_TRANSPARENT, 0, WS_EX_TRANSPARENT] {
                SetWindowLongW(hwnd, GWL_EXSTYLE, (WS_EX_APPWINDOW | WS_EX_LAYERED | through) as i32);
                assert_eq!(listed(), WS_EX_TOOLWINDOW);
                assert_eq!(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_TRANSPARENT | WS_EX_LAYERED), through | WS_EX_LAYERED);
            }
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn things_arrive_softly_and_leave_faster() {
        // Arriving: most of the way there early, then a long landing.
        let mut m = Motion::default();
        let early = m.step(true, 0.105, 0.42, 0.22);
        assert!(early > 0.7 && early < 1.0, "{early}");
        for _ in 0..10 {
            m.step(true, 0.1, 0.42, 0.22);
        }
        assert_eq!((m.eased(), m.moving()), (1.0, false));
        // Leaving takes about half the time, and starts gently.
        let first = m.step(false, 0.022, 0.42, 0.22);
        assert!(first > 0.99, "{first}");
        for _ in 0..10 {
            m.step(false, 0.022, 0.42, 0.22);
        }
        assert_eq!(m.eased(), 0.0);
    }

    #[test]
    fn a_low_battery_beats_twice_then_rests() {
        assert_eq!((beat(0.0), beat(0.65), beat(2.0)), (1.0, 1.0, 1.0));
        assert!((beat(0.65 + 0.18) - 1.12).abs() < 0.001);
        assert!((beat(0.65 + 0.40) - 1.0).abs() < 0.001);
        assert!((beat(0.65 + 0.58) - 1.10).abs() < 0.001);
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
        let with = |devices: usize, others: usize| DockData { devices: vec![Shown::default(); devices], others: vec![battery::Other::default(); others], when: None, reading: false };
        assert!(window_height(&with(4, 0)) > window_height(&with(3, 0)));
        // The window has room for the panel with its list of other devices open.
        assert!(window_height(&with(2, 6)) > window_height(&with(2, 0)));
        assert!(window_height(&with(2, 6)) >= panel_size(&with(2, 6), true).y);
        assert!(panel_size(&with(2, 6), false).y < panel_size(&with(2, 6), true).y);
    }
}
