//! One Padloom behind two windows: its own, and the one of the application overlay over Siege.
//! Both are drawn from the same state, one after the other and never at once. The one over the
//! game wakes and paints by itself, for Padloom's own may be hidden in the tray meanwhile.

use super::App;
use crate::siege;
use eframe::egui::{self, vec2, ViewportBuilder, ViewportId};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub struct Host(Rc<RefCell<App>>);

thread_local! {
    /// The way from the overlay's own painting back to the state. Both are on this thread.
    static APP: RefCell<Weak<RefCell<App>>> = const { RefCell::new(Weak::new()) };
}

impl Host {
    pub fn new(app: App) -> Self {
        let app = Rc::new(RefCell::new(app));
        APP.with_borrow_mut(|a| *a = Rc::downgrade(&app));
        Host(app)
    }
}

/// The window of the application overlay, among egui's.
pub fn window() -> ViewportId {
    ViewportId::from_hash_of("siege-app")
}

/// Has both windows drawn anew: from another thread, when something came in that either may be
/// waiting for.
pub fn wake(ctx: &egui::Context) {
    ctx.request_repaint_of(ViewportId::ROOT);
    if siege::app::shown() {
        ctx.request_repaint_of(window());
    }
}

/// What the mouse did, in the measures of a window that takes `by` times as many dots for one.
fn measured(input: &mut egui::RawInput, by: f32) {
    let at = |p: &mut egui::Pos2| *p = (p.to_vec2() * by).to_pos2();
    for e in &mut input.events {
        match e {
            egui::Event::PointerMoved(p) | egui::Event::PointerButton { pos: p, .. } | egui::Event::Touch { pos: p, .. } => at(p),
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } | egui::Event::MouseMoved(delta) => *delta *= by,
            _ => {}
        }
    }
}

impl eframe::App for Host {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if input.viewport_id != window() {
            return self.0.borrow_mut().raw_input_hook(ctx, input);
        }
        // The game's window decides how large this one is drawn, not what Windows enlarges
        // letters by.
        let (zoom, to) = (ctx.zoom_factor(), siege::app::scale());
        let Some(v) = input.viewports.get_mut(&window()) else { return };
        let was = zoom * v.native_pixels_per_point.unwrap_or(1.0);
        v.native_pixels_per_point = Some(to / zoom);
        input.screen_rect = input.screen_rect.map(|r| egui::Rect::from_min_size(egui::Pos2::ZERO, r.size() * (was / to)));
        measured(input, was / to);
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.0.borrow_mut().update(ctx, frame);
        if !self.0.borrow().posing() {
            siege::presence::start();
        }
        // Dev aid: PADLOOM_SNAPSHOT_FOR=seconds has a picture of the app wait that long, with the
        // overlay's own window up meanwhile.
        if !siege::app::wanted() || self.0.borrow().posing() && std::env::var_os("PADLOOM_SNAPSHOT_FOR").is_none() {
            return;
        }
        siege::app::start();
        siege::editor::start();
        let new = ViewportBuilder::default().with_title(siege::app::TITLE).with_visible(false).with_decorations(false).with_taskbar(false).with_transparent(true).with_always_on_top().with_active(false).with_inner_size(vec2(480.0, 320.0));
        ctx.show_viewport_deferred(window(), new, |ctx, _| {
            let app = APP.with_borrow(Weak::upgrade);
            if let Some(app) = app
                && let Ok(mut app) = app.try_borrow_mut()
            {
                app.over(ctx);
            }
        });
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        // Behind the overlay's round corners is the game.
        [0.0; 4]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_is_where_the_window_draws() {
        // Windows enlarges by half, and the window is drawn at three quarters: a dot of the
        // screen is twice as many of its measures.
        let mut input = egui::RawInput::default();
        input.events = vec![egui::Event::PointerMoved(egui::pos2(100.0, 40.0)), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, 1.0), modifiers: Default::default() }];
        measured(&mut input, 1.5 / 0.75);
        assert_eq!(input.events[0], egui::Event::PointerMoved(egui::pos2(200.0, 80.0)));
        // Lines of the wheel are lines at any size.
        assert!(matches!(input.events[1], egui::Event::MouseWheel { delta, .. } if delta == vec2(0.0, 1.0)));
    }
}
