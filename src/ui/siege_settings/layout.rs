//! Where the three panels stand: a small drawing of the screen they can be dragged about on, the
//! nine places and one of one's own, which screen it is, and the way to arrange them over the
//! game itself.

use super::super::theme::*;
use super::super::tracker_look::*;
use super::controls::{cut, group, hair, link, plain_row, ring, sheet};
use super::{Ui, by_heading, of_part};
use crate::siege::cfg::{Cfg, Nine, Spot, Which, spot as spot_at};
use crate::siege::health::screen_name;
use crate::siege::spot::{self, Guide, Screen};
use crate::siege::table::{self, Part};
use eframe::egui::{self, Align, Align2, FontId, Layout, Rect, Rounding, Sense, Stroke, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

pub(super) struct State {
    pub which: Which,
    /// Where on a panel it was taken hold of, in dots of the screen.
    held: Option<[f32; 2]>,
    guides: Vec<Guide>,
    /// The screens there are and the one in use, looked at now and then.
    screens: Option<(Instant, String, Vec<Screen>, Screen)>,
}

impl Default for State {
    fn default() -> Self {
        Self { which: Which::Report, held: None, guides: Vec::new(), screens: None }
    }
}

/// How large the scoreboard is in its own measure, with its bans beside it.
const BOARD: [f32; 2] = [1218.0, 764.0];
const ALL: [Which; 3] = [Which::Report, Which::Board, Which::App];
/// What it snaps to is this much stronger in the drawing, where a finger's breadth is a lot.
const SNAP: f32 = 3.0;

/// The name of a panel, which is also the heading its settings stand under.
fn name(which: Which) -> &'static str {
    match which {
        Which::Report => "Damage report",
        Which::Board => "Scoreboard",
        Which::App => "Application overlay",
    }
}

fn on(c: &Cfg, which: Which) -> bool {
    c.general.on
        && match which {
            Which::Report => c.report.on,
            Which::Board => c.board.on,
            Which::App => c.app.on,
        }
}

/// How large a panel is on a screen, in dots. The report and the scoreboard are as high as what
/// is in them: here as high as they usually are.
fn size(c: &Cfg, which: Which, s: &Screen) -> [f32; 2] {
    let [w, h] = match which {
        Which::Report => [c.looks.report_wide, 420.0 * c.look(which).rows],
        Which::Board => BOARD,
        Which::App => [c.app.wide, c.app.high],
    };
    let zoom = spot::unit(c, s) * c.look(which).scale;
    [(w * zoom).min(s.wide()), (h * zoom).min(s.high())]
}

fn area_of(c: &Cfg, which: Which, s: &Screen) -> [i32; 4] {
    let [w, h] = size(c, which, s);
    let [x, y] = spot::stand(&spot::of(&c.place.spots, which), s.area, [w, h], spot::unit(c, s), c.place.inside);
    [x, y, x + w as i32, y + h as i32]
}

/// The same place, as one of one's own.
fn own(c: &Cfg, which: Which, s: &Screen) -> Spot {
    let now = area_of(c, which, s);
    spot::dropped(&spot::of(&c.place.spots, which), s.area, size(c, which, s), [now[0], now[1]])
}

pub(super) fn show(ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
    let stale = st.layout.screens.as_ref().is_none_or(|(at, m, ..)| at.elapsed() > Duration::from_secs(2) || *m != c.general.monitor);
    if stale {
        st.layout.screens = Some((Instant::now(), c.general.monitor.clone(), spot::screens(), spot::screen(c)));
    }
    let Some((_, _, screens, screen)) = st.layout.screens.clone() else { return };

    // A screen can have places of its own. The settings of the list are about the ones all
    // screens share, so for as long as the page is drawn, that is where this screen's are.
    let (shared, rules) = (c.place.spots, (c.place.per_size, c.place.per_monitor));
    let before = spot::spots(&c.place, &screen);
    c.place.spots = before;

    sheet(ui, |ui| {
        ui.add_space(12.0);
        if ui.available_width() >= 520.0 {
            let wide = (ui.available_width() - 6.0 - 190.0).min(520.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui(vec2(wide, 0.0), |ui| ui.vertical(|ui| drawing(ui, c, &screen, st)));
                ui.add_space(12.0);
                ui.vertical(|ui| places(ui, c, first, &screen, st));
            });
        } else {
            drawing(ui, c, &screen, st);
            ui.add_space(12.0);
            places(ui, c, first, &screen, st);
        }
        ui.add_space(12.0);
        hair(ui);
        plain_row(ui, "Monitor", "Which screen the panels are shown on.", 230.0, |ui| monitor(ui, c, &screens));
        hair(ui);
        plain_row(ui, "Arrange on screen", "Drag the panels themselves over the game to where you want them.", 160.0, |ui| {
            let r = ui.add(ghost_button("Arrange on screen"));
            ring(ui, &r, 9.0);
            if r.clicked() {
                crate::siege::editor::open();
            }
        });
    });
    let here = name(st.layout.which);
    let mut list: Vec<_> = table::all().iter().filter(|s| s.part == Part::Looks && s.under == here && s.name == "Scale").collect();
    // Its position is what the drawing and the nine places are for.
    list.extend(of_part(Part::Place).into_iter().filter(|s| s.under == here && s.name != "Position"));
    group(ui, &list, c, first, st);

    let now = c.place.spots;
    c.place.spots = shared;
    if now != before && rules == (c.place.per_size, c.place.per_monitor) {
        spot::set_spots(&mut c.place, &screen, now);
    }
    for list in by_heading(&of_part(Part::Place)) {
        if !ALL.iter().any(|w| name(*w) == list[0].under) {
            group(ui, &list, c, first, st);
        }
    }
    ui.add_space(8.0);
}

fn monitor(ui: &mut egui::Ui, c: &mut Cfg, screens: &[Screen]) {
    let shown = |s: &Screen| {
        let size = format!("{}, {} × {}", screen_name(&s.name), s.wide(), s.high());
        if s.main { crate::tf!("{} (main)", size) } else { size }
    };
    let now = match screens.iter().find(|s| s.name == c.general.monitor) {
        _ if c.general.monitor.is_empty() => tr("The game's own").to_string(),
        Some(s) => shown(s),
        None => crate::tf!("{} (not connected)", screen_name(&c.general.monitor)),
    };
    ui.spacing_mut().interact_size.y = CTL_H - 4.0;
    egui::ComboBox::from_id_salt("siege-monitor").width(210.0).truncate().selected_text(now).show_ui(ui, |ui| {
        ui.selectable_value(&mut c.general.monitor, String::new(), tr("The game's own"));
        for s in screens {
            ui.selectable_value(&mut c.general.monitor, s.name.clone(), shown(s));
        }
    });
}

/// The screen, small, with the three on it.
fn drawing(ui: &mut egui::Ui, c: &mut Cfg, s: &Screen, st: &mut Ui) {
    let p = pal();
    let wide = ui.available_width();
    let zoom = (wide / s.wide()).min(300.0 / s.high());
    let (all, _) = ui.allocate_exact_size(vec2(wide, s.high() * zoom), Sense::hover());
    let screen = Rect::from_center_size(all.center(), vec2(s.wide(), s.high()) * zoom);
    ui.painter().rect_filled(screen, Rounding::same(5.0), p.inset);
    let paint = ui.painter().with_clip_rect(screen);
    let to = |x: f32, y: f32| screen.min + vec2(x - s.area[0] as f32, y - s.area[1] as f32) * zoom;
    // The chosen one is on top of the others, so that it can always be taken hold of.
    let mut order = vec![Which::App, Which::Board, Which::Report];
    order.sort_by_key(|w| *w == st.layout.which);
    let areas = ALL.map(|w| area_of(c, w, s));
    for which in order {
        let a = areas[which as usize];
        let r = Rect::from_min_max(to(a[0] as f32, a[1] as f32), to(a[2] as f32, a[3] as f32));
        let chosen = which == st.layout.which;
        let drag = ui.interact(r, ui.id().with(("siege-panel", which as usize)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
        if drag.clicked() || drag.drag_started() {
            st.layout.which = which;
        }
        let lit = chosen || drag.hovered();
        let (fill, edge) = if chosen { (lerp_color(p.card_hi, p.accent, 0.20), p.accent) } else { (p.card_hi, if lit { p.muted } else { p.hover_stroke }) };
        let there = if on(c, which) { 0.86 } else { 0.4 };
        paint.rect_filled(r, Rounding::same(3.0), fill.gamma_multiply(there));
        paint.rect_stroke(r.shrink(0.5), Rounding::same(3.0), Stroke::new(1.0_f32, edge.gamma_multiply(if on(c, which) { 1.0 } else { 0.6 })));
        if let Some(at) = drag.interact_pointer_pos() {
            let dots = |v: Vec2| [v.x / zoom + s.area[0] as f32, v.y / zoom + s.area[1] as f32];
            let at = dots(at - screen.min);
            if drag.drag_started() {
                st.layout.held = Some([at[0] - a[0] as f32, at[1] - a[1] as f32]);
            }
            if let (true, Some(held)) = (drag.dragged(), st.layout.held) {
                let corner = [(at[0] - held[0]) as i32, (at[1] - held[1]) as i32];
                drop_at(c, which, s, corner, &areas, &mut st.layout.guides);
            }
        }
        if drag.drag_stopped() {
            st.layout.held = None;
            st.layout.guides.clear();
        }
        let says = if on(c, which) { tr(name(which)).to_string() } else { crate::tf!("{}, off", tr(name(which))) };
        // Where the others leave it free: at its top left.
        let at = pos2(r.left() + 7.0, r.top() + 6.0);
        cut(&ui.new_child(egui::UiBuilder::new().max_rect(screen)), at, Align2::LEFT_TOP, says, FontId::proportional(11.5), if chosen { ink() } else { muted() }, r.width() - 12.0);
    }
    if c.place.guides {
        for g in &st.layout.guides {
            let line = Stroke::new(1.0_f32, gold());
            if g.upright {
                paint.vline(to(g.at as f32, 0.0).x, screen.y_range(), line);
            } else {
                paint.hline(screen.x_range(), to(0.0, g.at as f32).y, line);
            }
        }
    }
    ui.painter().rect_stroke(screen, Rounding::same(5.0), Stroke::new(1.0_f32, p.hover_stroke));
}

/// Puts a panel down with its corner there, or at whatever is near enough to snap to.
fn drop_at(c: &mut Cfg, which: Which, s: &Screen, corner: [i32; 2], areas: &[[i32; 4]; 3], guides: &mut Vec<Guide>) {
    let (unit, size) = (spot::unit(c, s), size(c, which, s));
    let was = spot::of(&c.place.spots, which);
    let rules = crate::siege::cfg::Place { snap: c.place.snap * SNAP, own: Default::default(), ..c.place.clone() };
    let others: Vec<[i32; 4]> = ALL.iter().filter(|w| **w != which && on(c, **w)).map(|w| areas[*w as usize]).collect();
    let (at, lines) = spot::snap(&rules, s.area, size, corner, unit, was.margin, &others);
    *guides = lines;
    let own = spot::dropped(&was, s.area, size, at);
    *spot::of_mut(&mut c.place.spots, which) = spot::settled(own, s.area, size, unit, c.place.inside);
}

/// Which panel it is about, and the nine places for it.
fn places(ui: &mut egui::Ui, c: &mut Cfg, first: &Cfg, s: &Screen, st: &mut Ui) {
    let p = pal();
    ui.spacing_mut().item_spacing.y = 2.0;
    for which in ALL {
        let (r, response) = ui.allocate_exact_size(vec2(184.0_f32.min(ui.available_width()), 27.0), Sense::click());
        let chosen = which == st.layout.which;
        if chosen || response.hovered() {
            ui.painter().rect_filled(r, Rounding::same(6.0), if chosen { p.accent_dim } else { p.card_hi });
        }
        ring(ui, &response, 6.0);
        cut(ui, pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, tr(name(which)).to_string(), FontId::proportional(13.0), if chosen { ink() } else { muted() }, r.width() - 16.0);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            st.layout.which = which;
        }
    }
    ui.add_space(10.0);
    let which = st.layout.which;
    let now = spot::of(&c.place.spots, which);
    let (grid, _) = ui.allocate_exact_size(vec2(126.0, 78.0), Sense::hover());
    ui.painter().rect_filled(grid, Rounding::same(6.0), p.inset);
    ui.painter().rect_stroke(grid, Rounding::same(6.0), Stroke::new(1.0_f32, p.border));
    let cell = vec2(grid.width() / 3.0, grid.height() / 3.0);
    for (n, at) in Nine::ALL.iter().enumerate().take(9) {
        let r = Rect::from_min_size(grid.min + vec2(cell.x * (n % 3) as f32, cell.y * (n / 3) as f32), cell).shrink(3.0);
        let response = ui.interact(r, ui.id().with(("siege-nine", n)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tx(Nine::NAMES[n]));
        let here = now.at == *at;
        let bar = Rect::from_center_size(r.center(), vec2(16.0, 9.0));
        ui.painter().rect_filled(bar, Rounding::same(2.0), if here { p.accent } else if response.hovered() || response.has_focus() { p.muted } else { p.hover_stroke });
        ring(ui, &response, 5.0);
        if response.clicked() {
            *spot::of_mut(&mut c.place.spots, which) = Spot { margin: now.margin, ..spot_at(*at) };
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        ui.label(plain(tr(Nine::NAMES[now.at.place()])).size(12.5).color(muted()));
        if now.at != Nine::Custom && link(ui, "A place of its own") {
            *spot::of_mut(&mut c.place.spots, which) = own(c, which, s);
        }
    });
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.add_space(4.0);
        if now != spot::of(&first.place.spots, which) && link(ui, "Reset its place") {
            *spot::of_mut(&mut c.place.spots, which) = spot::of(&first.place.spots, which);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, w: i32, h: i32) -> Screen {
        Screen { name: "\\\\.\\DISPLAY1".into(), area: [x, y, x + w, y + h], main: true }
    }

    #[test]
    fn a_panel_dropped_on_one_of_the_nine_places_is_there() {
        let mut c = Cfg::default();
        for s in [screen(0, 0, 1920, 1080), screen(-2560, -300, 2560, 1440), screen(0, 0, 1080, 1920)] {
            for which in ALL {
                for at in Nine::ALL.iter().filter(|n| **n != Nine::Custom) {
                    *spot::of_mut(&mut c.place.spots, which) = spot_at(*at);
                    let there = area_of(&c, which, &s);
                    // From the middle of nowhere to within a few dots of it.
                    *spot::of_mut(&mut c.place.spots, which) = Spot { at: Nine::Custom, free: [0.31, 0.62], ..spot_at(Nine::Custom) };
                    drop_at(&mut c, which, &s, [there[0] + 5, there[1] - 5], &[[-9000; 4]; 3], &mut Vec::new());
                    assert_eq!(area_of(&c, which, &s)[..2], there[..2], "{at:?} {}", s.size());
                }
            }
        }
    }

    #[test]
    fn a_place_of_its_own_is_where_the_panel_already_was() {
        let (mut c, s) = (Cfg::default(), screen(0, 0, 2560, 1440));
        for which in ALL {
            *spot::of_mut(&mut c.place.spots, which) = Spot { x: 33.0, y: -21.0, ..spot_at(Nine::Left) };
            let before = area_of(&c, which, &s);
            *spot::of_mut(&mut c.place.spots, which) = own(&c, which, &s);
            let after = area_of(&c, which, &s);
            assert_eq!(spot::of(&c.place.spots, which).at, Nine::Custom);
            assert!((0..2).all(|n| (before[n] - after[n]).abs() <= 1), "{before:?} {after:?}");
        }
    }

    #[test]
    fn every_panel_fits_the_drawing_of_any_screen() {
        let c = Cfg::default();
        for s in [screen(0, 0, 1280, 720), screen(0, 0, 3440, 1440), screen(100, 100, 1080, 1920)] {
            for which in ALL {
                let a = area_of(&c, which, &s);
                assert!(a[0] >= s.area[0] && a[1] >= s.area[1] && a[2] <= s.area[2] + 1 && a[3] <= s.area[3] + 1, "{which:?} {a:?}");
            }
        }
    }
}
