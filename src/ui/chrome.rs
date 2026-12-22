//! Window chrome: Padloom's own title bar (drag, double-click to maximize, window buttons)
//! and edge resizing, used because the native frame is turned off.

use super::App;
use super::theme::*;
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, ViewportCommand, vec2};

pub const TITLE_H: f32 = 34.0;
const BTN_W: f32 = 46.0;
const EDGE: f32 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum WinBtn {
    Minimize,
    Maximize,
    Close,
}

impl App {
    pub(super) fn title_bar(&mut self, ctx: &egui::Context) {
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        egui::TopBottomPanel::top("title_bar").exact_height(TITLE_H).frame(egui::Frame::none().fill(pal().bg)).show_separator_line(false).show(ctx, |ui| {
            let rect = ui.max_rect();
            // The strip over the sidebar keeps the sidebar's colour so the two read as one column.
            ui.painter().rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.left() + super::SIDEBAR_W, rect.bottom())), 0.0, pal().sidebar);

            let drag = ui.interact(rect, ui.id().with("drag"), Sense::click_and_drag());
            if drag.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            } else if drag.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }

            // Who makes Padloom, along the top.
            ui.painter().text(Pos2::new(rect.right() - 3.0 * BTN_W - 12.0, rect.center().y), egui::Align2::RIGHT_CENTER, "@cbevs", egui::FontId::proportional(12.0), if focused { pal().muted } else { pal().faint });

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
