//! The application overlay: the tracker over the game, in a window of its own that comes and
//! goes with its key. It has two bars of its own, and under them the same pages as Padloom's own
//! window, from the same answers, account and settings. What it doesn't share is where it is:
//! which page is open here and how one got there.

use super::App;
use super::chrome::{SERVER, beetle};
use super::theme::*;
use super::tracker_live::{on, place_of};
use super::tracker_look::*;
use super::tracker_nav::Place;
use super::tracker_page::{Part, Tab};
use super::tracker_people::portrait;
use super::veil;
use crate::lang::meant;
use crate::model::Config;
use crate::siege::cfg::{Cfg, Page, Which};
use crate::siege::kit::{Pal, mix};
use crate::siege::show::{self, Ask};
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Key, Pos2, Rect, Rounding, Sense, Stroke, ViewportCommand, pos2, vec2};
use std::time::{Duration, Instant};

/// How high the two bars are.
const FIRST: f32 = 44.0;
const SECOND: f32 = 50.0;
/// How wide the pages get. The match takes all of the window.
const PAGE: f32 = 1064.0;

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Account,
    Bell,
}

/// What the window remembers while Padloom runs.
#[derive(Default)]
pub(super) struct Ui {
    /// Where it is in the tracker; swapped in while it is drawn.
    tracker: super::tracker_page::Ui,
    open: bool,
    /// Which time of opening it that is.
    time: u64,
    menu: Option<Menu>,
    /// Something was being written when the last picture of it was drawn.
    wrote: bool,
    /// When the page changed, for it to fade in, and which it is.
    turned: Option<Instant>,
    page: Option<Place>,
    /// The match Live Match was turned to by itself.
    match_on: bool,
}

/// The colours of the panels over the game, for the app's own pages.
fn colours(p: &Pal) -> Palette {
    let c = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    let dark = |much: f32| c(mix(p.panel, [0; 3], much));
    let near = |much: f32| c(mix(p.panel, p.raised, much));
    let ink = if contrast(c(p.accent), Color32::from_rgb(0x15, 0x15, 0x17)) >= 4.5 { Color32::from_rgb(0x15, 0x15, 0x17) } else { Color32::WHITE };
    Palette {
        light: false,
        festive: false,
        bg: c(p.panel),
        sidebar: dark(0.24),
        card: near(0.46),
        card_hi: c(p.raised),
        border: c(p.hair),
        text: c(p.text),
        muted: c(p.soft),
        faint: c(p.faint),
        accent: c(p.accent),
        accent_dim: c(mix(p.accent, p.panel, 0.68)),
        on_accent: ink,
        glow: c(p.accent),
        hover: c(mix(p.raised, p.lit, 0.5)),
        hover_stroke: c(mix(p.lit, p.hair, 0.3)),
        inset: dark(0.16),
        row: near(0.24),
        extreme: dark(0.34),
        toggle_off: c(p.chosen),
        chip: near(0.6),
        raised: c(p.raised),
        ..Palette::DEFAULT
    }
}

fn solid(c: Color32, much: f32) -> Color32 {
    c.gamma_multiply(much.clamp(0.0, 1.0))
}

/// A small sign that can be pressed, on one of the bars.
fn sign(ui: &mut egui::Ui, r: Rect, name: &str, on: bool, says: &str, draw: impl FnOnce(&egui::Painter, Rect, Color32)) -> bool {
    let response = ui.interact(r, ui.id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hot = response.hovered();
    if hot || on {
        ui.painter().rect_filled(r, 7.0, if on { pal().card_hi } else { pal().card });
    }
    draw(ui.painter(), r, if hot || on { ink() } else { muted() });
    ring_focus(ui, &response, r, 7.0);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, ts(says)));
    response.on_hover_text(tx(says)).clicked()
}

fn gear(p: &egui::Painter, r: Rect, colour: Color32) {
    let c = r.center();
    for n in 0..8 {
        let a = std::f32::consts::TAU * n as f32 / 8.0;
        let (way, side) = (vec2(a.cos(), a.sin()), vec2(-a.sin(), a.cos()));
        p.add(egui::Shape::convex_polygon(vec![c + way * 4.6 - side * 1.7, c + way * 8.2 - side * 1.25, c + way * 8.2 + side * 1.25, c + way * 4.6 + side * 1.7], colour, Stroke::NONE));
    }
    p.circle_stroke(c, 4.2, Stroke::new(2.3_f32, colour));
}

fn bell(p: &egui::Painter, r: Rect, colour: Color32) {
    let c = r.center();
    p.add(egui::Shape::convex_polygon(vec![c + vec2(-3.6, -3.4), c + vec2(-2.0, -5.8), c + vec2(0.0, -6.5), c + vec2(2.0, -5.8), c + vec2(3.6, -3.4), c + vec2(4.2, 1.2), c + vec2(6.2, 3.8), c + vec2(-6.2, 3.8), c + vec2(-4.2, 1.2)], colour, Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![c + vec2(-2.0, 5.0), c + vec2(2.0, 5.0), c + vec2(1.1, 6.6), c + vec2(-1.1, 6.6)], colour, Stroke::NONE));
}

/// Where the settings have it open: the match while one is on, the page that was open last, or
/// the one that was chosen.
fn first_page(c: &Cfg, match_on: bool, been: bool) -> Option<Page> {
    if match_on && c.app.live_first && c.live.on {
        return Some(Page::Live);
    }
    if c.app.last_page && been {
        return None;
    }
    let wanted = if c.app.last_page { Page::NAMES.iter().position(|n| *n == c.app.last).map_or(c.app.page, Page::at) } else { c.app.page };
    Some(match wanted {
        Page::Live if !c.live.on || c.app.home_idle && !match_on => Page::Home,
        p => p,
    })
}

fn page_of(tab: Tab) -> Page {
    match tab {
        Tab::Board => Page::Boards,
        Tab::Mine => Page::Mine,
        Tab::Live => Page::Live,
        Tab::Settings => Page::Settings,
        _ => Page::Home,
    }
}

impl App {
    /// One picture of the window. Only asked for while it is on screen, or has just gone.
    pub(super) fn over(&mut self, ctx: &egui::Context) {
        if !show::app_open() {
            self.over_shut();
            return;
        }
        // Closed and opened again without a picture in between, it still has to clear up first.
        let time = show::app_opened();
        if std::mem::replace(&mut self.over.time, time) != time {
            self.over_shut();
        }
        let mut cfg = self.shared.config();
        let before = cfg.clone();
        sync_lang(ctx, cfg.language);
        std::mem::swap(&mut self.tracker, &mut self.over.tracker);
        if self.posing() {
            self.over_filmed(ctx);
        }
        if !std::mem::replace(&mut self.over.open, true) {
            self.over_opens(&mut cfg);
        }
        self.over_picture(ctx, &mut cfg);
        std::mem::swap(&mut self.tracker, &mut self.over.tracker);
        if cfg != before {
            self.shared.set_config(cfg);
            self.unsaved = true;
        }
        let writes = ctx.input(|i| i.focused) && ctx.wants_keyboard_input();
        self.over.wrote = writes;
        self.siege.rest(true, writes);
        if self.siege.let_go() && !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    /// Dev aid: a picture of the window itself, taken after a while, beside the main one's.
    fn over_filmed(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::{AtomicU32, Ordering};
        static DRAWN: AtomicU32 = AtomicU32::new(0);
        let drawn = DRAWN.fetch_add(1, Ordering::Relaxed);
        if drawn == 40 {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot);
        }
        // It moves all the time, which mustn't keep Padloom's own window from its turn.
        ctx.request_repaint();
        let shot = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let (Some(shot), Ok(to)) = (shot, std::env::var("PADLOOM_SNAPSHOT_WINDOW")) {
            let [w, h] = shot.size;
            let out = ico::IconImage::from_rgba_data(w as u32, h as u32, shot.pixels.iter().flat_map(|c| c.to_array()).collect());
            if let Ok(f) = std::fs::File::create(to) {
                let _ = out.write_png(f);
            }
        }
    }

    /// The window is gone: what isn't to be remembered is forgotten, and the rest written down.
    fn over_shut(&mut self) {
        if !std::mem::take(&mut self.over.open) {
            return;
        }
        self.siege.leave(true);
        let mut cfg = self.shared.config();
        let (o, a) = (&mut self.over, &cfg.siege.app);
        (o.menu, o.wrote) = (None, false);
        o.tracker.find.open = false;
        let last = Page::NAMES[page_of(o.tracker.tab).place()].to_string();
        if !a.keep_profile {
            (o.tracker.viewing, o.tracker.other, o.tracker.versus) = (None, None, None);
        }
        if !a.keep_filters {
            (o.tracker.here.filters, o.tracker.board) = (super::tracker_page::Here::fresh().filters, Default::default());
        }
        crate::tracker::leave(if a.idle { Vec::new() } else { o.tracker.nav.asked.clone() });
        o.tracker.nav.leave(a.keep_history, a.keep_scroll);
        if cfg.siege.app.last != last {
            cfg.siege.app.last = last;
            self.shared.set_config(cfg);
            self.unsaved = true;
        }
        self.save_settings();
    }

    /// It has just come up. `self.tracker` is this window's.
    fn over_opens(&mut self, cfg: &mut Config) {
        crate::tracker::leave(Vec::new());
        let been = self.over.page.is_some();
        self.over.match_on = on();
        if let Some(page) = first_page(&cfg.siege, on(), been) {
            self.over_turn(cfg, page);
        }
    }

    fn over_turn(&mut self, cfg: &mut Config, page: Page) {
        let to = match (page, cfg.tracker.me()) {
            (Page::Home, _) => Place::Home(Part::Home),
            (Page::Boards, _) => Place::Board,
            (Page::Mine, Some(who)) => Place::page_of(who),
            // Until they have said who they are, the home asks for it.
            (Page::Mine, None) => Place::Home(Part::Home),
            (Page::Live, _) => Place::Live,
            (Page::Settings, _) => Place::Settings,
        };
        self.tracker.go(cfg, to);
        self.over.menu = None;
    }

    /// What the keys, the panels and the match ask of it.
    fn over_asked(&mut self, cfg: &mut Config) {
        for a in show::asks(|a| matches!(a, Ask::Page(_) | Ask::Search)) {
            match a {
                Ask::Page(n) => self.over_turn(cfg, Page::at(n)),
                _ => self.tracker.find.focus = true,
            }
        }
        if let Some(to) = show::went() {
            let to = place_of(to, cfg.tracker.me());
            self.tracker.go(cfg, to);
        }
        let is = on();
        if is && !std::mem::replace(&mut self.over.match_on, is) && cfg.siege.live.goto && cfg.siege.live.on {
            self.over_turn(cfg, Page::Live);
        }
        self.over.match_on = is;
    }

    fn over_picture(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let c = crate::siege::now();
        let p = Pal::of(&c, Which::App);
        let grows = c.app.chart_motion && show::moves(&c) && !self.posing();
        let _over = veil::wear(c.clone(), cfg.tracker.me(), grows);
        let look = colours(&p);
        let _worn = wear(ctx, look, solid(look.card, p.tip), [p.bold, p.shadow]);
        self.over_asked(cfg);
        // The innermost thing that is open closes first; the window itself last.
        if !self.tracker.sheet.open && ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.over.menu.take().is_some() || self.over.wrote || std::mem::take(&mut self.tracker.find.open) || ctx.memory(|m| m.any_popup_open()) {
                self.tracker.find.open = false;
            } else if c.app.esc {
                show::set_app(false);
            }
        }
        let all = ctx.screen_rect();
        let round = p.round.min(16.0);
        let ground = ctx.layer_painter(egui::LayerId::background());
        ground.rect_filled(all, Rounding::same(round), solid(look.bg, p.back));
        let top = Rect::from_min_size(all.min, vec2(all.width(), FIRST + SECOND));
        ground.rect_filled(top, Rounding { nw: round, ne: round, sw: 0.0, se: 0.0 }, solid(look.sidebar, p.head));
        for y in [FIRST, FIRST + SECOND] {
            ground.hline(all.x_range(), all.top() + y - 0.5, Stroke::new(1.0_f32, line()));
        }
        let none = egui::Frame::none();
        egui::TopBottomPanel::top("over-first").exact_height(FIRST).frame(none).show_separator_line(false).show(ctx, |ui| self.over_first(ui, ctx, cfg));
        egui::TopBottomPanel::top("over-second").exact_height(SECOND).frame(none).show_separator_line(false).show(ctx, |ui| self.over_second(ui, cfg));
        egui::CentralPanel::default().frame(none).show(ctx, |ui| self.over_page(ui, ctx, cfg));
        self.over_menu(ctx, cfg);
        self.toast_ui(ctx);
        if p.border > 0.0 {
            let edge = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("over-edge")));
            let [r, g, b] = mix(p.hair, [255; 3], 0.18);
            edge.rect_stroke(all.shrink(p.line / 2.0), Rounding::same(round), Stroke::new(p.line, solid(Color32::from_rgb(r, g, b), p.border)));
        }
        if !c.app.lock_size {
            self.edge_resize(ctx);
        }
    }

    /// The first bar: Padloom, getting about, the search, and away with it.
    fn over_first(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config) {
        let (r, a) = (ui.max_rect(), cfg.siege.app.clone());
        let mid = r.center().y;
        let drag = ui.interact(r, ui.id().with("drag"), Sense::click_and_drag());
        if drag.drag_started_by(egui::PointerButton::Primary) && !a.lock_spot {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        // Padloom, whether it reaches its server, and which version it is.
        ui.painter().image(self.logo.id(), Rect::from_center_size(pos2(r.left() + 27.0, mid), vec2(22.0, 22.0)), WHOLE, Color32::WHITE);
        let mut name = egui::text::LayoutJob::default();
        for (part, colour) in [("Pad", ink()), ("loom", BRAND_VIOLET)] {
            name.append(part, 0.0, egui::TextFormat { font_id: FontId::new(18.0, display()), color: colour, ..Default::default() });
        }
        let name = ui.painter().layout_job(name);
        let mut x = r.left() + 45.0;
        let wide = name.size().x;
        ui.painter().galley(pos2(x, mid - name.size().y / 2.0), name, ink());
        x += wide + 11.0;
        if a.status {
            let reach = crate::tracker::reach();
            let (colour, says) = match reach {
                Some(true) => (win(), "Online: Padloom's server answers"),
                Some(false) => (loss(), "Offline: Padloom's server can't be reached"),
                None => (faint(), "Nothing was asked of Padloom's server yet"),
            };
            let dot = Rect::from_center_size(pos2(x + 4.0, mid), vec2(18.0, 24.0));
            ui.painter().circle_filled(dot.center(), 3.6, colour);
            ui.interact(dot, ui.id().with("reach"), Sense::hover()).on_hover_text(tx(says));
            x += 17.0;
        }
        if a.version {
            ui.painter().text(pos2(x, mid), Align2::LEFT_CENTER, env!("CARGO_PKG_VERSION"), FontId::proportional(13.0), muted());
        }
        // Getting about, and the search in the middle.
        let wide = (r.width() * 0.29).clamp(260.0, 420.0);
        let field = Rect::from_center_size(pos2(r.center().x + 38.0, mid), vec2(wide, 32.0));
        let turns = if a.nav { 2.0 } else { 0.0 } + if a.refresh { 1.0 } else { 0.0 };
        if turns > 0.0 {
            let row = Rect::from_min_max(pos2(field.left() - 14.0 - turns * 32.0, mid - 15.0), pos2(field.left() - 10.0, mid + 15.0));
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)).id_salt("turns"));
            row.spacing_mut().item_spacing.x = 2.0;
            self.tracker.nav_signs(&mut row, cfg, a.nav, a.refresh);
        }
        if a.search {
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(field).layout(egui::Layout::left_to_right(egui::Align::Center)).id_salt("search"));
            self.tracker.find.low = true;
            self.tracker_search(&mut row, cfg, wide);
        }
        // From the right: away with it, the Discord server, and reporting a bug.
        let mut right = r.right() - 8.0;
        let mut place = |wide: f32| {
            right -= wide;
            Rect::from_min_size(pos2(right, mid - 15.0), vec2(wide - 2.0, 30.0))
        };
        if sign(ui, place(36.0), "shut", false, "Close", |p, r, c| {
            let s = Stroke::new(1.3_f32, c);
            let m = r.center();
            p.line_segment([m + vec2(-4.5, -4.5), m + vec2(4.5, 4.5)], s);
            p.line_segment([m + vec2(4.5, -4.5), m + vec2(-4.5, 4.5)], s);
        }) {
            show::set_app(false);
        }
        if a.discord && sign(ui, place(38.0), "discord", false, "Join the Discord server", |p, r, c| super::marks::discord(p, Rect::from_center_size(r.center(), vec2(18.0, 18.0)), c)) {
            crate::platform::open_url(SERVER);
        }
        if a.support {
            let words = ui.painter().layout_no_wrap(ts("Report a bug"), FontId::proportional(13.0), Color32::PLACEHOLDER);
            let words = (r.width() > 1080.0).then_some(words);
            let spot = place(words.as_ref().map_or(0.0, |w| w.size().x + 9.0) + 36.0);
            if sign(ui, spot, "bug", false, "Opens a private report on padloom.app, with the version and the page you are on filled in", |p, r, c| {
                if let Some(w) = words {
                    p.galley(pos2(r.left() + 10.0, mid - w.size().y / 2.0), w, c);
                }
                beetle(p, pos2(r.right() - 17.0, mid), c);
            }) {
                crate::report::open_bug(self.around());
            }
        }
    }

    /// The second bar: the pages, and on the right whose profile it is, the settings and what
    /// there is news of.
    fn over_second(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        let (r, a) = (ui.max_rect(), cfg.siege.app.clone());
        let mid = r.center().y;
        let mut x = r.left() + 12.0;
        let me = cfg.tracker.me();
        let now = page_of(self.tracker.tab);
        let yours = !matches!(self.tracker.tab, Tab::Player | Tab::Versus);
        for (page, glyph) in [(Page::Home, Glyph::Home), (Page::Boards, Glyph::Bars), (Page::Mine, Glyph::Person), (Page::Live, Glyph::Live)] {
            if page == Page::Live && !cfg.siege.live.on {
                continue;
            }
            let name = Page::NAMES[page.place()];
            let words = ui.painter().layout_no_wrap(if page == Page::Home { ts(meant("Home", "Home page")) } else { ts(name) }, FontId::new(14.0, semibold()), Color32::PLACEHOLDER);
            let at = Rect::from_min_size(pos2(x, mid - 17.0), vec2(words.size().x + 50.0, 34.0));
            x = at.right() + 5.0;
            let response = ui.interact(at, ui.id().with(("page", page.place())), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let on = yours && page == now;
            if on {
                ui.painter().rect(at, 6.0, pal().card_hi, Stroke::new(1.0_f32, line()));
            } else if response.hovered() {
                ui.painter().rect_filled(at, 6.0, pal().card);
            }
            let colour = if on || response.hovered() { ink() } else { lerp_color(muted(), ink(), 0.35) };
            glyph.paint(ui.painter(), Rect::from_center_size(pos2(at.left() + 20.0, mid), vec2(16.0, 16.0)), colour);
            ui.painter().galley(pos2(at.left() + 36.0, mid - words.size().y / 2.0), words, colour);
            ring_focus(ui, &response, at, 6.0);
            if page == Page::Live && cfg.siege.live.mark && super::tracker_live::on() {
                ui.painter().circle_filled(at.right_top() + vec2(-3.0, 4.0), 4.5, pal().danger);
            }
            response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, ts(name)));
            if response.clicked() {
                self.over_turn(cfg, page);
            }
        }
        // Somebody else's page, or two side by side, is named after the four.
        let other = match self.tracker.tab {
            Tab::Player => self.tracker.viewing.as_ref().map(veil::called),
            Tab::Versus => Some(ts("Compare")),
            _ => None,
        };
        if let Some(name) = other.filter(|_| r.right() - x > 420.0) {
            let words = ui.painter().layout_no_wrap(name, FontId::new(14.0, semibold()), Color32::PLACEHOLDER);
            let at = Rect::from_min_size(pos2(x, mid - 17.0), vec2(words.size().x + 26.0, 34.0));
            ui.painter().rect(at, 6.0, pal().card_hi, Stroke::new(1.0_f32, line()));
            ui.painter().galley(at.center() - words.size() / 2.0, words, ink());
        }
        let mut right = r.right() - 10.0;
        let mut place = |wide: f32| {
            right -= wide;
            Rect::from_min_size(pos2(right, mid - 17.0), vec2(wide - 4.0, 34.0))
        };
        if a.bell {
            let at = place(38.0);
            let open = self.over.menu == Some(Menu::Bell);
            if sign(ui, at, "bell", open, "Notifications", bell) {
                self.over.menu = (!open).then_some(Menu::Bell);
            }
            if crate::siege::notes::unread() > 0 {
                ui.painter().circle_filled(at.center() + vec2(6.0, -6.0), 3.6, pal().danger);
            }
        }
        if sign(ui, place(38.0), "gear", self.tracker.tab == Tab::Settings, "Settings", gear) {
            self.over_turn(cfg, Page::Settings);
        }
        if a.account {
            let at = place(188.0);
            let response = ui.interact(at, ui.id().with("account"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let open = self.over.menu == Some(Menu::Account);
            ui.painter().rect(at, 6.0, if open || response.hovered() { pal().hover } else { pal().card_hi }, Stroke::new(1.0_f32, line()));
            let shown = me.as_ref().map(veil::called).unwrap_or_else(|| ts("Choose a profile"));
            let mut left = at.left() + 10.0;
            if let Some(me) = &me {
                portrait(ui, Rect::from_center_size(pos2(left + 12.0, mid), vec2(24.0, 24.0)), &crate::model::Player { level: 0, ..me.clone() }, None);
                left += 32.0;
            }
            let mut words = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(left, at.top()), pos2(at.right() - 28.0, at.bottom()))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            words.add(egui::Label::new(plain(shown).size(14.0).color(ink())).truncate().selectable(false));
            chevron(ui.painter(), pos2(at.right() - 16.0, mid), !open, muted());
            ring_focus(ui, &response, at, 6.0);
            if response.clicked() {
                self.over.menu = (!open).then_some(Menu::Account);
            }
        }
    }

    /// Whatever page is open, in the middle and no wider than it reads well.
    fn over_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cfg: &mut Config) {
        let all = ui.max_rect();
        let wide = (all.width() - 48.0).min(PAGE);
        let room = if self.tracker.tab == Tab::Live { all } else { Rect::from_min_max(pos2((all.center().x - wide / 2.0).round(), all.top()), pos2((all.center().x + wide / 2.0).round(), all.bottom() - 2.0)) };
        let mut page = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::top_down(egui::Align::Min)).id_salt("over-page"));
        dress(&mut page);
        // Another page fades in, unless nothing is to move.
        let place = self.tracker.place(cfg.tracker.me().as_ref());
        if !self.over.page.as_ref().is_some_and(|p| p.is(&place)) {
            self.over.turned = self.over.page.is_some().then(Instant::now);
            self.over.page = Some(place);
        }
        if cfg.siege.app.page_motion && show::moves(&cfg.siege)
            && let Some(t) = self.over.turned
        {
            let seen = t.elapsed().as_secs_f32() / 0.16;
            if seen < 1.0 {
                page.set_opacity(1.0 - (1.0 - seen).powi(3));
                ctx.request_repaint();
            } else {
                self.over.turned = None;
            }
        }
        self.tracker_body(&mut page, ctx, cfg);
    }

    /// What drops down from the right of the second bar.
    fn over_menu(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let Some(menu) = self.over.menu else { return };
        let all = ctx.screen_rect();
        let (wide, right) = match menu {
            Menu::Account => (264.0, all.right() - if cfg.siege.app.bell { 90.0 } else { 52.0 }),
            Menu::Bell => (340.0, all.right() - 14.0),
        };
        let shown = egui::Area::new(egui::Id::new("over-menu")).order(egui::Order::Foreground).fixed_pos(pos2(right - wide, all.top() + FIRST + SECOND - 3.0)).show(ctx, |ui| {
            egui::Frame::none().fill(pal().card).stroke(Stroke::new(1.0_f32, pal().hover_stroke)).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::same(6.0)).shadow(ctx.style().visuals.popup_shadow).show(ui, |ui| {
                ui.set_width(wide - 12.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                match menu {
                    Menu::Account => self.over_account(ui, cfg),
                    Menu::Bell => self.over_bell(ui, cfg),
                }
            });
        });
        // A press anywhere else closes it. The button it came from opens and closes it itself.
        let bar = Rect::from_min_max(pos2(all.left(), all.top() + FIRST), pos2(all.right(), all.top() + FIRST + SECOND));
        let away = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()).is_some_and(|p| !shown.response.rect.contains(p) && !bar.contains(p));
        if away {
            self.over.menu = None;
        }
    }

    fn over_account(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        let mut to = None;
        match cfg.tracker.me() {
            Some(me) => {
                if item(ui, "My Profile", None).clicked() {
                    to = Some(Place::page_of(me.clone()));
                }
                if item(ui, "Match history", None).clicked() {
                    to = Some(Place::Profile { who: me, part: Part::Matches });
                }
            }
            None => {
                if item(ui, "Choose your profile", None).clicked() {
                    to = Some(Place::Home(Part::Home));
                }
            }
        }
        // The players opened last, to go back to.
        let lately: Vec<_> = cfg.tracker.recent.iter().take(4).cloned().collect();
        if cfg.siege.app.recents && !lately.is_empty() {
            rule(ui, "Opened lately");
            for p in lately {
                if item(ui, &veil::called(&p), Some(&p)).clicked() {
                    to = Some(Place::page_of(p));
                }
            }
        }
        let look = crate::account::look();
        rule(ui, "Padloom account");
        match &look.account {
            Some(a) => {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(plain(if veil::hides(|h| h.discord) { ts("Signed in") } else { tf!("Signed in as {}", a.shown) }).size(13.0).color(muted()));
                });
                ui.add_space(3.0);
                if item(ui, "Account and claimed profiles", None).clicked() {
                    self.siege.open_account();
                    to = Some(Place::Settings);
                }
                if item(ui, "Sign out", None).clicked() {
                    crate::account::sign_out();
                }
            }
            None if look.waiting => {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.spinner();
                    ui.label(rt("Finish signing in in your browser").size(13.0).color(muted()));
                });
                if item(ui, "Cancel", None).clicked() {
                    crate::account::cancel();
                }
            }
            None => {
                if item(ui, "Sign in with Discord", None).clicked() {
                    crate::account::sign_in(ui.ctx());
                }
            }
        }
        if let Some(why) = &look.problem {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(10.0);
                ui.label(rt(why.as_str()).size(12.5).color(loss()));
            });
        }
        if let Some(to) = to {
            self.tracker.go(cfg, to);
            self.over.menu = None;
        }
    }

    fn over_bell(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        let list = crate::siege::notes::list();
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(bold(rt("Notifications")).size(14.0).color(ink()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if !list.is_empty() && link(ui, "Clear all", 13.0, muted()).clicked() {
                    crate::siege::notes::clear();
                }
            });
        });
        ui.add_space(4.0);
        if list.is_empty() {
            egui::Frame::none().inner_margin(egui::Margin::symmetric(10.0, 0.0)).show(ui, |ui| {
                ui.label(rt(if cfg.siege.notes.on { "Nothing new. Finished matches, new ranks and new versions of Padloom show up here." } else { "Notifications are turned off." }).size(13.0).color(muted()));
            });
            ui.add_space(6.0);
        }
        egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for n in list.iter().rev() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                if !n.read {
                    ui.painter().circle_filled(pos2(r.left() + 6.0, r.top() + 15.0), 3.0, accent());
                }
                let wide = r.width() - 24.0;
                let cut = |text: String, size: f32, family: egui::FontFamily, colour: Color32, wide: f32| {
                    let mut job = egui::text::LayoutJob::simple_singleline(text, FontId::new(size, family), colour);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
                    ui.painter().layout_job(job)
                };
                let when = ui.painter().text(pos2(r.right() - 8.0, r.top() + 15.0), Align2::RIGHT_CENTER, crate::siege::notes::ago(n.at), FontId::proportional(12.0), faint());
                let title = cut(n.title.clone(), 13.5, semibold(), ink(), wide - when.width() - 8.0);
                ui.painter().galley(pos2(r.left() + 16.0, r.top() + 15.0 - title.size().y / 2.0), title, ink());
                let says = cut(n.says.clone(), 12.5, egui::FontFamily::Proportional, muted(), wide);
                ui.painter().galley(pos2(r.left() + 16.0, r.top() + 33.0 - says.size().y / 2.0), says, muted());
            }
        });
        crate::siege::notes::seen();
    }

    /// Dev aid: the window as it stands, drawn into the snapshot's own.
    pub(super) fn over_posed(&mut self, ctx: &egui::Context, cfg: &mut Config, words: &str) {
        for w in words.split(',') {
            match w {
                "account" => self.over.menu = Some(Menu::Account),
                "bell" => self.over.menu = Some(Menu::Bell),
                // What streamer mode hides by itself, with ranks as well, and with whole pages.
                "streamer" | "noranks" | "nopages" if ctx.cumulative_pass_nr() < 2 => {
                    let (ranks, pages) = (w != "streamer", w == "nopages");
                    crate::siege::change(false, move |c| (c.hide.streamer, c.hide.ranks, c.hide.profile, c.hide.stats) = (true, ranks, pages, pages));
                }
                w if ctx.cumulative_pass_nr() < 2 => pose_match(w),
                _ => {}
            }
        }
        self.over.page = self.over.page.take().or(Some(Place::Board)).filter(|_| self.over.turned.is_none());
        self.over.turned = None;
        self.over_picture(ctx, cfg);
    }
}

/// Dev aid: puts a made-up match on, as far along as the word says.
pub(super) fn pose_match(word: &str) {
    use crate::board::sample::Stand;
    if let Some((_, stand)) = [("regular", Stand::Regular), ("point", Stand::Point), ("overtime", Stand::Overtime), ("final", Stand::Final), ("alone", Stand::Alone)].into_iter().find(|s| s.0 == word) {
        crate::board::pose(stand);
    }
}

/// A line of a menu. A player's has their picture.
fn item(ui: &mut egui::Ui, name: &str, who: Option<&crate::model::Player>) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.hovered() {
        ui.painter().rect_filled(r, 6.0, pal().card_hi);
    }
    let mut x = r.left() + 10.0;
    let words: String = match who {
        Some(p) => {
            portrait(ui, Rect::from_center_size(pos2(x + 10.0, r.center().y), vec2(20.0, 20.0)), &crate::model::Player { level: 0, ..p.clone() }, None);
            x += 28.0;
            name.to_string()
        }
        None => ts(name),
    };
    ui.painter().text(Pos2::new(x, r.center().y), Align2::LEFT_CENTER, words, FontId::proportional(13.5), if response.hovered() { ink() } else { lerp_color(muted(), ink(), 0.5) });
    ring_focus(ui, &response, r, 6.0);
    response
}

/// The name of what comes under it in a menu, below a hairline.
fn rule(ui: &mut egui::Ui, name: &str) {
    ui.add_space(5.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    ui.painter().hline(r.shrink2(vec2(4.0, 0.0)).x_range(), r.top(), Stroke::new(1.0_f32, line()));
    ui.painter().text(pos2(r.left() + 10.0, r.center().y + 2.0), Align2::LEFT_CENTER, ts(name), FontId::proportional(12.5), faint());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_where_the_settings_say() {
        let mut c = Cfg::default();
        assert_eq!(first_page(&c, false, false), Some(Page::Home));
        // While a match is on, on the match.
        assert_eq!(first_page(&c, true, true), Some(Page::Live));
        c.app.live_first = false;
        assert_eq!(first_page(&c, true, true), Some(Page::Home));
        // The page of last time: as it stands, or by its name after Padloom was started anew.
        c.app.last_page = true;
        c.app.last = "Leaderboards".into();
        assert_eq!((first_page(&c, false, true), first_page(&c, false, false)), (None, Some(Page::Boards)));
        c.app.last = "something else".into();
        assert_eq!(first_page(&c, false, false), Some(Page::Home));
        // Live Match with no match on, for those who would rather have the home then.
        (c.app.last_page, c.app.page) = (false, Page::Live);
        assert_eq!(first_page(&c, false, false), Some(Page::Live));
        c.app.home_idle = true;
        assert_eq!((first_page(&c, false, false), first_page(&c, true, false)), (Some(Page::Home), Some(Page::Live)));
        (c.app.home_idle, c.live.on) = (false, false);
        assert_eq!(first_page(&c, true, false), Some(Page::Home));
    }

    #[test]
    fn everything_on_its_ground_can_be_read() {
        for strong in [false, true] {
            let mut c = Cfg::default();
            c.looks.contrast = strong;
            let p = colours(&Pal::of(&c, Which::App));
            for ground in [p.bg, p.sidebar, p.card, p.card_hi, p.inset, p.row] {
                assert!(contrast(p.text, ground) >= 10.0 && contrast(p.muted, ground) >= 4.5 && contrast(p.faint, ground) >= 3.4, "{strong} {ground:?} {} {} {}", contrast(p.text, ground), contrast(p.muted, ground), contrast(p.faint, ground));
            }
            assert!(contrast(p.on_accent, p.accent) >= 4.5);
        }
    }
}
