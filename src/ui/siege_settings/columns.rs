//! The columns of the scoreboard: which there are, in what order and how wide, on each of its
//! two pages. They can be dragged by their handle or moved with the arrows; whatever is done,
//! every column stays in its list exactly once and the player stays first.

use super::super::theme::*;
use super::super::tracker_look::*;
use super::Ui;
use super::controls::{cut, group, hair, heading, link, ring, sheet};
use crate::siege::cfg::{BoardTab, CAREER, CAREER_LAST, Cfg, Col, Column, Columns, PLAY};
use eframe::egui::{self, Align, Align2, FontId, Layout, Rect, Rounding, Sense, Stroke, pos2, vec2};

const HIGH: f32 = 38.0;
/// As thin and as wide as a column may get, and how much the names need at least.
const THIN: f32 = 36.0;
const WIDE: f32 = 420.0;
const NAME: f32 = 150.0;

/// The column that is being dragged.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Lifted(Col);

fn list(c: &mut Columns, tab: BoardTab) -> &mut Vec<Column> {
    match tab {
        BoardTab::Career => &mut c.career,
        BoardTab::Play => &mut c.play,
    }
}

fn began(tab: BoardTab) -> Vec<Column> {
    match tab {
        BoardTab::Career => CAREER.into_iter().chain(CAREER_LAST).collect(),
        BoardTab::Play => PLAY.to_vec(),
    }
}

/// Whether another column says it already: kills, deaths and assists have one of their own or
/// one together, and so have opening kills and deaths.
fn spoken_for(c: &Columns, what: Col) -> bool {
    match what {
        Col::Kda => !c.kda_one,
        Col::Kills | Col::Deaths | Col::Assists => c.kda_one,
        Col::Entries => !c.entries_one,
        Col::Opened | Col::Fell => c.entries_one,
        _ => false,
    }
}

/// Takes a column to where another one is. Nothing goes before the player.
fn take_to(list: &mut Vec<Column>, what: Col, other: Col) {
    let at = |list: &[Column], w: Col| list.iter().position(|c| c.what == w);
    if what == Col::Name || other == Col::Name || what == other {
        return;
    }
    let (Some(from), Some(to)) = (at(list, what), at(list, other)) else { return };
    let c = list.remove(from);
    list.insert(to, c);
}

/// The order there was to begin with, each as wide and as visible as it is.
fn order_again(list: &mut [Column], first: &[Column]) {
    list.sort_by_key(|c| first.iter().position(|f| f.what == c.what).unwrap_or(usize::MAX));
}

fn widths_again(list: &mut [Column], first: &[Column]) {
    for c in list {
        if let Some(f) = first.iter().find(|f| f.what == c.what) {
            c.wide = f.wide;
        }
    }
}

/// Turns the columns that say the same together on and those apart off, or the other way round.
/// If none of them was there, none comes.
fn together(list: &mut [Column], one: bool, whole: Col, parts: &[Col]) {
    let any = list.iter().any(|c| c.on && (c.what == whole || parts.contains(&c.what)));
    for c in list {
        if c.what == whole {
            c.on = any && one;
        } else if parts.contains(&c.what) {
            c.on = any && !one;
        }
    }
}

/// The two switches for that are settings like others, so they can be turned anywhere on the
/// page: the columns follow whenever one was, and nothing else of them.
pub(super) fn follow(was: &Columns, now: &mut Columns) {
    if was.career != now.career || was.play != now.play {
        return;
    }
    if was.kda_one != now.kda_one {
        together(&mut now.play, now.kda_one, Col::Kda, &[Col::Kills, Col::Deaths, Col::Assists]);
    }
    if was.entries_one != now.entries_one {
        together(&mut now.play, now.entries_one, Col::Entries, &[Col::Opened, Col::Fell]);
    }
}

pub(super) fn show(ui: &mut egui::Ui, c: &mut Cfg, first: &mut Cfg, st: &mut Ui) {
    ui.horizontal(|ui| {
        segmented(ui, &mut st.columns, &[(BoardTab::Career, "Career"), (BoardTab::Play, "Scoreboard")]);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (name, tip, make) in [("Detailed", "More figures of the match, with narrower names.", Columns::detailed as fn() -> Columns), ("Compact", "Only what matters most, on both pages.", Columns::compact)] {
                let r = ui.add(ghost_button(name));
                ring(ui, &r, 9.0);
                if r.on_hover_text(tx(tip)).clicked() {
                    c.columns = make();
                }
            }
        });
    });
    ui.add_space(8.0);
    strip(ui, &c.columns, st.columns);
    ui.add_space(12.0);

    let tab = st.columns;
    let shown: Vec<Col> = list(&mut c.columns, tab).clone().iter().map(|k| k.what).filter(|w| !spoken_for(&c.columns, *w)).collect();
    sheet(ui, |ui| {
        let top = ui.cursor().top();
        for (n, &what) in shown.iter().enumerate() {
            if n > 0 {
                hair(ui);
            }
            let move_by = line_of(ui, list(&mut c.columns, tab), what, (n > 1, n > 0 && n + 1 < shown.len()), st);
            let to = match move_by {
                Some(by) => shown.get((n as i32 + by).max(1) as usize).copied(),
                None => None,
            };
            if let Some(to) = to {
                take_to(list(&mut c.columns, tab), what, to);
            }
        }
        // Dragged, a column is always on the line the pointer is on.
        if let Some(Lifted(what)) = st.lifted {
            match ui.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.primary_down())) {
                Some(at) => {
                    let n = ((at.y - top) / HIGH).floor().clamp(1.0, shown.len() as f32 - 1.0) as usize;
                    if shown[n] != what {
                        take_to(list(&mut c.columns, tab), what, shown[n]);
                    }
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    ui.ctx().request_repaint();
                }
                None => st.lifted = None,
            }
        }
    });
    let begin = began(tab);
    let now = list(&mut c.columns, tab);
    let mut sorted = now.clone();
    order_again(&mut sorted, &begin);
    let (moved, wider) = (sorted != *now, now.iter().any(|k| begin.iter().any(|b| b.what == k.what && b.wide != k.wide)));
    if moved || wider {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            if moved && link(ui, "Restore the order") {
                order_again(now, &begin);
            }
            if wider && link(ui, "Restore the widths") {
                widths_again(now, &begin);
            }
        });
        ui.add_space(GAP);
    }
    heading(ui, "On both pages");
    let settings = super::of_part(crate::siege::table::Part::Columns);
    group(ui, &settings, c, first, st);
}

/// One column on its line. Says how many lines it wants to go up or down.
fn line_of(ui: &mut egui::Ui, list: &mut [Column], what: Col, (up, down): (bool, bool), st: &mut Ui) -> Option<i32> {
    let c = list.iter_mut().find(|c| c.what == what)?;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
    let id = egui::Id::new(("siege-column", what.place()));
    let fixed = what == Col::Name;
    let lifted = st.lifted == Some(Lifted(what));
    if lifted {
        ui.painter().rect_filled(r.expand2(vec2(8.0, -1.0)).translate(vec2(-2.0, 0.0)), Rounding::same(6.0), pal().row);
    }
    // The handle: three short lines.
    let handle = Rect::from_min_size(r.min, vec2(24.0, HIGH));
    if !fixed {
        let h = ui.interact(handle, id.with("handle"), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab).on_hover_text(tx("Drag to move"));
        if h.drag_started() {
            st.lifted = Some(Lifted(what));
        }
        let colour = if h.hovered() || lifted { ink() } else { faint() };
        for n in -1..=1 {
            ui.painter().hline(handle.left() + 4.0..=handle.left() + 16.0, handle.center().y + n as f32 * 4.0, Stroke::new(1.5_f32, colour));
        }
    }
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(handle.right() + 4.0, r.top()), pos2(handle.right() + 44.0, r.bottom()))).layout(Layout::left_to_right(Align::Center)).id_salt(id.with("on")));
    if !fixed {
        let t = toggle(&mut left, &mut c.on);
        ring(&left, &t, 12.0);
    }
    let mut end = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.right() - 160.0, r.top()), r.max)).layout(Layout::right_to_left(Align::Center)).id_salt(id.with("end")));
    let mut go = None;
    if !fixed {
        end.spacing_mut().item_spacing.x = 4.0;
        for (by, can, tip) in [(1, down, "Move down"), (-1, up, "Move up")] {
            if arrow_button(&mut end, id.with(by), by < 0, can).on_hover_text(tx(tip)).clicked() && can {
                go = Some(by);
            }
        }
        end.add_space(8.0);
    } else {
        end.add_space(64.0);
    }
    end.spacing_mut().interact_size = vec2(66.0, CTL_H - 6.0);
    let least = if fixed { NAME } else { THIN };
    end.add_enabled(c.on, egui::DragValue::new(&mut c.wide).range(least..=WIDE).speed(1.0).max_decimals(0).suffix(" px")).on_hover_text(tx("How wide: drag it, or click and write"));
    let words = pos2(handle.right() + if fixed { 4.0 } else { 52.0 }, r.center().y);
    let mut name = tr(Col::NAMES[what.place()]).to_string();
    if fixed {
        name = crate::tf!("{}, always first", name);
    }
    cut(ui, words, Align2::LEFT_CENTER, name, FontId::proportional(13.5), if c.on { ink() } else { muted() }, r.right() - 170.0 - words.x);
    go
}

fn arrow_button(ui: &mut egui::Ui, id: egui::Id, up: bool, can: bool) -> egui::Response {
    let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    let response = ui.interact(r, id, if can { Sense::click() } else { Sense::hover() });
    let colour = if !can { line() } else if response.hovered() || response.has_focus() { ink() } else { muted() };
    let (c, d) = (r.center(), if up { -2.5 } else { 2.5 });
    ui.painter().add(egui::Shape::line(vec![c + vec2(-4.5, -d), c + vec2(0.0, d), c + vec2(4.5, -d)], Stroke::new(1.6_f32, colour)));
    ring(ui, &response, 6.0);
    response
}

/// What a column is called where there is little room, in the letters players know it by.
fn short(what: Col) -> Option<&'static str> {
    Some(match what {
        Col::Flex => "Flex",
        Col::Solo => "Solo",
        Col::Wr => "WR",
        Col::Kpm => "KPM",
        Col::Hs => "HS",
        Col::Atk => "ATK",
        Col::Def => "DEF",
        Col::Max2 => "2.0",
        Col::Max3 => "3.0",
        Col::Kills => "K",
        Col::Deaths => "D",
        Col::Assists => "A",
        Col::Opened => "OK",
        Col::Fell => "OD",
        Col::EntryDiff => "+/−",
        Col::Kpr => "KPR",
        Col::Dpr => "DPR",
        Col::Srv => "SRV",
        Col::Clutch => "1vX",
        Col::PlayHs => "HS %",
        Col::PlayKd => "KD",
        Col::Apr => "APR",
        _ => return None,
    })
}

/// The head of the scoreboard as it comes out, each column with its share of the width.
fn strip(ui: &mut egui::Ui, c: &Columns, tab: BoardTab) {
    let all: Vec<&Column> = match tab {
        BoardTab::Career => &c.career,
        BoardTab::Play => &c.play,
    }
    .iter()
    .filter(|k| k.on && !spoken_for(c, k.what))
    .collect();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = pal();
    ui.painter().rect_filled(r, Rounding::same(7.0), p.inset);
    ui.painter().rect_stroke(r, Rounding::same(7.0), Stroke::new(1.0_f32, p.border));
    let whole: f32 = all.iter().map(|k| k.wide).sum::<f32>().max(1.0);
    let mut x = r.left();
    for (n, k) in all.iter().enumerate() {
        let w = r.width() * k.wide / whole;
        if n > 0 {
            ui.painter().vline(x, r.y_range().shrink(7.0), Stroke::new(1.0_f32, p.border));
        }
        let cell = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
        let (name, first) = (tr(Col::NAMES[k.what.place()]), k.what == Col::Name);
        let head = short(k.what).unwrap_or(name).to_string();
        let at = if first { pos2(cell.left() + 10.0, cell.center().y) } else { cell.center() };
        cut(ui, at, if first { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER }, head, FontId::proportional(if w < 40.0 { 10.5 } else { 11.5 }), muted(), w - 4.0 - if first { 10.0 } else { 0.0 });
        ui.interact(cell, ui.id().with(("strip", k.what.place())), Sense::hover()).on_hover_text(format!("{name}: {:.0} px", k.wide));
        x += w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whats(list: &[Column]) -> Vec<Col> {
        list.iter().map(|c| c.what).collect()
    }

    /// Each column of the page once, and the player first.
    fn sound(list: &[Column], tab: BoardTab) {
        let (mut have, mut all) = (whats(list), whats(&began(tab)));
        assert_eq!((have[0], list[0].on), (Col::Name, true));
        have.sort_by_key(|w| w.place());
        all.sort_by_key(|w| w.place());
        assert_eq!(have, all);
    }

    #[test]
    fn moving_columns_about_never_loses_one() {
        for tab in [BoardTab::Career, BoardTab::Play] {
            let mut c = Columns::default();
            let all = whats(&began(tab));
            for (n, &what) in all.iter().enumerate() {
                // To the front, to the end, and across each other in every way.
                for other in [all[0], all[1], all[all.len() - 1], all[(n * 7 + 3) % all.len()]] {
                    take_to(list(&mut c, tab), what, other);
                    sound(list(&mut c, tab), tab);
                }
            }
            assert_ne!(whats(list(&mut c, tab)), all);
            order_again(list(&mut c, tab), &began(tab));
            assert_eq!(*list(&mut c, tab), began(tab));
        }
    }

    #[test]
    fn a_column_goes_where_it_is_taken() {
        let mut c = began(BoardTab::Career);
        take_to(&mut c, Col::Kd, Col::Flex);
        assert_eq!(whats(&c)[..3], [Col::Name, Col::Kd, Col::Flex]);
        take_to(&mut c, Col::Kd, Col::Level);
        assert_eq!(whats(&c)[..5], [Col::Name, Col::Flex, Col::Solo, Col::Level, Col::Kd]);
        // The player can't be moved, and nothing goes before them.
        let was = c.clone();
        take_to(&mut c, Col::Name, Col::Kd);
        take_to(&mut c, Col::Kd, Col::Name);
        assert_eq!(c, was);
        c[2].wide = 300.0;
        c[3].on = false;
        widths_again(&mut c, &began(BoardTab::Career));
        assert_eq!((c[2].wide, c[3].on), (93.0, false));
    }

    #[test]
    fn figures_stand_together_or_apart_but_never_both() {
        let mut c = Columns::default();
        let on = |c: &Columns| c.play.iter().filter(|k| k.on).map(|k| k.what).collect::<Vec<_>>();
        let was = c.clone();
        c.kda_one = false;
        follow(&was, &mut c);
        assert!(!on(&c).contains(&Col::Kda) && [Col::Kills, Col::Deaths, Col::Assists].iter().all(|w| on(&c).contains(w)));
        assert!(on(&c).iter().all(|w| !spoken_for(&c, *w)));
        let was = c.clone();
        (c.kda_one, c.entries_one) = (true, false);
        follow(&was, &mut c);
        assert!(on(&c).contains(&Col::Kda) && !on(&c).contains(&Col::Kills) && on(&c).contains(&Col::Opened) && !on(&c).contains(&Col::Entries));
        // Whoever has none of them gets none.
        c.play.iter_mut().for_each(|k| k.on = k.what == Col::Name);
        let was = c.clone();
        c.entries_one = true;
        follow(&was, &mut c);
        assert_eq!(on(&c), [Col::Name]);
        // Another set of settings brings its own columns: they stay as they are.
        let was = c.clone();
        c = Columns { kda_one: false, ..Columns::default() };
        let whole = c.clone();
        follow(&was, &mut c);
        assert_eq!(c, whole);
    }

    #[test]
    fn the_ready_choices_are_whole() {
        for c in [Columns::default(), Columns::compact(), Columns::detailed()] {
            sound(&c.career, BoardTab::Career);
            sound(&c.play, BoardTab::Play);
            assert!(c.play.iter().filter(|k| k.on).all(|k| !spoken_for(&c, k.what)));
        }
    }
}
