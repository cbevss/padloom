//! Window chrome: Padloom's own top bar (the logo, name and version; reporting a bug and the
//! Discord server; drag, double-click to maximize and the window buttons) and edge resizing,
//! used because the native frame is turned off.

use super::App;
use super::theme::*;
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, ViewportCommand, vec2};

pub const TITLE_H: f32 = 44.0;
/// Where the logo sits on the bar and how large it is: the intro's rings fly to it.
pub const LOGO: Pos2 = Pos2::new(32.0, 22.0);
pub const LOGO_SIZE: f32 = 24.0;
const BTN_W: f32 = 46.0;
/// Padloom's Discord server.
pub(super) const SERVER: &str = "https://discord.gg/cbevs";
const EDGE: f32 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum WinBtn {
    Minimize,
    Maximize,
    Close,
}

/// A small beetle, for reporting a bug.
pub(super) fn beetle(p: &egui::Painter, c: Pos2, colour: Color32) {
    let leg = Stroke::new(1.4_f32, colour);
    for side in [-1.0_f32, 1.0] {
        p.line_segment([c + vec2(2.0 * side, -5.0), c + vec2(4.0 * side, -7.5)], leg);
        for (y, end) in [(-1.0, -3.5), (1.8, 1.8), (4.0, 7.0)] {
            p.line_segment([c + vec2(3.5 * side, y), c + vec2(7.0 * side, end)], leg);
        }
    }
    p.rect_filled(Rect::from_center_size(c + vec2(0.0, -4.0), vec2(6.4, 4.2)), egui::Rounding { nw: 3.2, ne: 3.2, sw: 0.0, se: 0.0 }, colour);
    p.rect_filled(Rect::from_min_max(c + vec2(-4.2, -1.0), c + vec2(-0.6, 7.0)), egui::Rounding { nw: 1.0, ne: 0.0, sw: 4.0, se: 0.0 }, colour);
    p.rect_filled(Rect::from_min_max(c + vec2(0.6, -1.0), c + vec2(4.2, 7.0)), egui::Rounding { nw: 0.0, ne: 1.0, sw: 0.0, se: 4.0 }, colour);
}

impl App {
    /// What is going on in Padloom, for a bug report: nothing personal, and the person sees it before it is sent.
    pub(super) fn around(&self) -> Vec<String> {
        let (status, cfg) = (self.shared.status.lock().unwrap_or_else(|e| e.into_inner()), self.shared.config.lock().unwrap_or_else(|e| e.into_inner()));
        let mut out = vec![format!("Page open: {:?}", self.page), format!("Language: {}", crate::lang::now().name())];
        out.extend(status.pads.iter().map(|p| format!("Controller: {} ({:?})", p.name.chars().filter(|c| !c.is_control()).take(60).collect::<String>(), p.kind)));
        if status.pads.is_empty() {
            out.push("Controller: none connected".into());
        }
        out.push(format!("Mapping: {}", if cfg.enabled { "on" } else { "off" }));
        out.push(format!("Virtual controller: {:?}", status.virt));
        out.extend(status.error.iter().map(|e| format!("Problem shown: {e}")));
        out
    }

    pub(super) fn title_bar(&mut self, ctx: &egui::Context) {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        egui::TopBottomPanel::top("title_bar").exact_height(TITLE_H).frame(egui::Frame::none().fill(pal().sidebar)).show_separator_line(false).show(ctx, |ui| {
            let rect = ui.max_rect();
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, pal().border));

            let drag = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
            if drag.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            } else if drag.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }

            // The logo, the two-tone name like the intro's, and the version in a small tag.
            let quiet = if focused { pal().muted } else { pal().faint };
            let mid = rect.center().y;
            let p = ui.painter();
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            p.image(self.logo.id(), Rect::from_center_size(rect.min + LOGO.to_vec2(), vec2(LOGO_SIZE, LOGO_SIZE)), whole, Color32::WHITE);
            let mut name = egui::text::LayoutJob::default();
            for (part, colour) in [("Pad", pal().text), ("loom", BRAND_VIOLET)] {
                name.append(part, 0.0, egui::TextFormat { font_id: egui::FontId::new(19.0, display()), color: colour, ..Default::default() });
            }
            let name = p.layout_job(name);
            let mut left = rect.left() + LOGO.x + LOGO_SIZE / 2.0 + 10.0;
            let wide = name.size().x;
            p.galley(Pos2::new(left, mid - name.size().y / 2.0), name, pal().text);
            left += wide + 10.0;
            let version = p.layout_no_wrap(concat!("v", env!("CARGO_PKG_VERSION")).to_string(), egui::FontId::new(12.5, figures()), quiet);
            let tag = Rect::from_min_size(Pos2::new(left, mid - 10.5), vec2(version.size().x + 14.0, 21.0));
            p.rect(tag, 6.0, pal().card, Stroke::new(1.0_f32, pal().border));
            p.galley(tag.center() - version.size() / 2.0, version, quiet);

            // Who makes Padloom, in the middle.
            p.text(Pos2::new(rect.center().x, mid), egui::Align2::CENTER_CENTER, "@cbevs", egui::FontId::proportional(12.5), if focused { pal().muted } else { pal().faint });

            // The Discord server and reporting a bug, beside the window buttons.
            let ends = rect.right() - 3.0 * BTN_W;
            p.vline(ends - 8.0, mid - 9.0..=mid + 9.0, Stroke::new(1.0_f32, pal().border));
            let spot = Rect::from_center_size(Pos2::new(ends - 34.0, mid), vec2(34.0, 30.0));
            let discord = ui.interact(spot, ui.id().with("discord"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tx("Join the Discord server"));
            if discord.hovered() {
                ui.painter().rect_filled(spot, 8.0, pal().card_hi);
            }
            super::marks::discord(ui.painter(), Rect::from_center_size(spot.center(), vec2(19.0, 19.0)), if discord.hovered() { pal().text } else { quiet });
            if discord.clicked() {
                crate::platform::open_url(SERVER);
            }
            // The words give way to the bug on its own where the name in the middle would touch them.
            let words = ui.painter().layout_no_wrap(ts("Report a bug"), egui::FontId::proportional(12.5), Color32::PLACEHOLDER);
            let words = (rect.width() > 820.0).then_some(words);
            let spot_w = words.as_ref().map_or(0.0, |w| w.size().x + 8.0) + 16.0 + 18.0;
            let spot = Rect::from_min_size(Pos2::new(spot.left() - 4.0 - spot_w, mid - 15.0), vec2(spot_w, 30.0));
            let bug = ui.interact(spot, ui.id().with("bug"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tx("Opens a private report on padloom.app, with the version and the page you are on filled in"));
            if bug.hovered() {
                ui.painter().rect_filled(spot, 8.0, pal().card_hi);
            }
            let ink = if bug.hovered() { pal().text } else { quiet };
            if let Some(words) = words {
                ui.painter().galley(Pos2::new(spot.left() + 9.0, mid - words.size().y / 2.0), words, ink);
            }
            beetle(ui.painter(), Pos2::new(spot.right() - 17.0, mid), ink);
            if bug.clicked() {
                crate::report::open_bug(self.around());
            }

            let mut x = rect.right();
            for b in [WinBtn::Close, WinBtn::Maximize, WinBtn::Minimize] {
                x -= BTN_W;
                let r = Rect::from_min_size(Pos2::new(x, rect.top()), vec2(BTN_W, TITLE_H));
                let resp = ui.interact(r, ui.id().with(b as u8), Sense::click());
                let hot = resp.hovered();
                let pressed = resp.is_pointer_button_down_on();
                let bg = match (b, hot, pressed) {
                    (WinBtn::Close, true, false) => Color32::from_rgb(0xE8, 0x3B, 0x4C),
                    (WinBtn::Close, true, true) => Color32::from_rgb(0xC4, 0x2B, 0x3B),
                    (_, true, false) => pal().card_hi,
                    (_, true, true) => pal().border,
                    _ => Color32::TRANSPARENT,
                };
                let p = ui.painter();
                p.rect_filled(r, 0.0, bg);
                let fg = if hot { pal().text } else if focused { pal().muted } else { pal().faint };
                let s = Stroke::new(1.0_f32, fg);
                let c = r.center();
                match b {
                    WinBtn::Minimize => {
                        p.line_segment([c + vec2(-5.0, 0.5), c + vec2(5.0, 0.5)], s);
                    }
                    WinBtn::Maximize if maximized => {
                        p.rect_stroke(Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(8.0, 8.0)), 1.5, s);
                        p.line_segment([c + vec2(-2.0, -4.0), c + vec2(4.0, -4.0)], s);
                        p.line_segment([c + vec2(4.0, -4.0), c + vec2(4.0, 2.0)], s);
                    }
                    WinBtn::Maximize => {
                        p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 1.5, s);
                    }
                    WinBtn::Close => {
                        p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
                        p.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], s);
                    }
                }
                let tip = match b {
                    WinBtn::Minimize => "Minimize",
                    WinBtn::Maximize if maximized => "Restore",
                    WinBtn::Maximize => "Maximize",
                    WinBtn::Close => "Close",
                };
                if resp.on_hover_text(tx(tip)).clicked() {
                    ctx.send_viewport_cmd(match b {
                        WinBtn::Minimize => ViewportCommand::Minimized(true),
                        WinBtn::Maximize => ViewportCommand::Maximized(!maximized),
                        WinBtn::Close => ViewportCommand::Close,
                    });
                }
            }
        });
    }

    /// Resize from the window edges; the native frame that normally does this is hidden.
    pub(super) fn edge_resize(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let rect = ctx.screen_rect();
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        use egui::viewport::ResizeDirection as D;
        let (l, r, t, b) = (p.x - rect.left() < EDGE, rect.right() - p.x < EDGE, p.y - rect.top() < EDGE, rect.bottom() - p.y < EDGE);
        let dir = match (l, r, t, b) {
            (true, _, true, _) => D::NorthWest,
            (_, true, true, _) => D::NorthEast,
            (true, _, _, true) => D::SouthWest,
            (_, true, _, true) => D::SouthEast,
            (true, ..) => D::West,
            (_, true, ..) => D::East,
            (_, _, true, _) => D::North,
            (_, _, _, true) => D::South,
            _ => return,
        };
        ctx.set_cursor_icon(match dir {
            D::North | D::South => CursorIcon::ResizeVertical,
            D::East | D::West => CursorIcon::ResizeHorizontal,
            D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
            D::NorthEast | D::SouthWest => CursorIcon::ResizeNeSw,
        });
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}
