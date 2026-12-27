//! The diagnostics: the facts `siege::health` gathers, in groups, with a way to copy them, and
//! the few things that can be done when something looks wrong.

use super::super::theme::*;
use super::super::tracker_look::*;
use super::controls::{hair, headed, heading, plain_row, ring, sheet};
use super::{Sure, Ui};
use crate::siege::cfg::Cfg;
use crate::siege::health::{self, Group};
use eframe::egui::{self, Align, Layout, vec2};
use std::time::{Duration, Instant};

/// The facts are gathered anew this often while they are looked at.
const AGAIN: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct State {
    seen: Option<(Instant, Vec<Group>)>,
}

pub(super) fn show(ui: &mut egui::Ui, c: &mut Cfg, st: &mut Ui, private: Vec<String>, claimed: bool) {
    if st.facts.seen.as_ref().is_none_or(|s| s.0.elapsed() >= AGAIN) {
        let seen = health::Seen { claimed, ..health::look(c, private) };
        st.facts.seen = Some((Instant::now(), health::groups(c, &seen)));
    }
    ui.ctx().request_repaint_after(AGAIN);
    let Some((_, groups)) = st.facts.seen.clone() else { return };
    actions(ui, c, st);
    headed(ui, "What is going on", |ui| {
        let r = ui.add(ghost_button("Copy"));
        ring(ui, &r, 9.0);
        if r.on_hover_text(tx("All of this as text, to paste into a question. No names, no ids and no folders are in it.")).clicked() {
            ui.output_mut(|o| o.copied_text = health::words(&groups));
            st.say(tr("Copied"), false);
        }
    });
    if ui.available_width() >= 620.0 {
        // Side by side, each next one in the column that is shorter so far.
        let mut high = [0; 2];
        let mut sides: [Vec<&Group>; 2] = Default::default();
        for g in &groups {
            let n = usize::from(high[1] < high[0]);
            high[n] += g.facts.iter().map(|f| f.value.lines().count()).sum::<usize>() + 2;
            sides[n].push(g);
        }
        ui.columns(2, |cols| {
            for (ui, side) in cols.iter_mut().zip(sides) {
                side.into_iter().for_each(|g| group(ui, g));
            }
        });
    } else {
        groups.iter().for_each(|g| group(ui, g));
    }
}

fn group(ui: &mut egui::Ui, g: &Group) {
    ui.label(bold(plain(tr(g.head))).size(12.5).color(muted()));
    ui.add_space(4.0);
    sheet(ui, |ui| {
        for (n, f) in g.facts.iter().enumerate() {
            if n > 0 {
                hair(ui);
            }
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                let wide = ui.available_width();
                ui.allocate_ui_with_layout(vec2(wide * 0.46, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(wide * 0.46);
                    ui.add(egui::Label::new(plain(f.name.as_str()).size(12.5).color(muted())).wrap());
                });
                ui.vertical(|ui| ui.add(egui::Label::new(plain(f.value.as_str()).size(12.5).color(if f.bad { gold() } else { ink() })).wrap()));
            });
            ui.add_space(6.0);
        }
    });
}

/// What can be done about it. Only what does something as things are can be pressed.
fn actions(ui: &mut egui::Ui, c: &Cfg, st: &mut Ui) {
    let kept = crate::tracker::all_kept();
    let button = |ui: &mut egui::Ui, name: &str, can: bool, why: &str| {
        let r = ui.add_enabled(can, ghost_button(name));
        ring(ui, &r, 9.0);
        let clicked = r.clicked();
        r.on_disabled_hover_text(tx(why));
        clicked
    };
    let mut again = false;
    heading(ui, "When something looks wrong");
    sheet(ui, |ui| {
        plain_row(ui, "Refresh data", "Forgets every answer that was looked up. What you open next is looked up anew.", 150.0, |ui| {
            if button(ui, "Refresh data", kept.answers + kept.failed > 0, "Nothing has been looked up yet.") {
                crate::tracker::forget_all();
                again = true;
                st.say(tr("What you open next is looked up anew"), false);
            }
        });
        hair(ui);
        plain_row(ui, "Failed look-ups", "Tries them again at once instead of waiting.", 150.0, |ui| {
            if button(ui, "Try again", kept.failed > 0, "No look-up has failed.") {
                let n = crate::tracker::retry();
                again = true;
                st.say(tf!("{} are asked again as soon as they are shown", n), false);
            }
        });
        hair(ui);
        plain_row(ui, "Pictures", "Reads the operators, ranks and maps on the panels again.", 150.0, |ui| {
            if button(ui, "Reload pictures", crate::siege::kit::pictures() > 0, "No picture has been needed yet.") {
                crate::siege::kit::forget_pictures();
                st.film = Default::default();
                again = true;
                st.say(tr("The pictures are read again"), false);
            }
        });
        hair(ui);
        plain_row(ui, "Layout", "Puts all three panels back to where they stood to begin with.", 150.0, |ui| {
            let moved = c.place != Cfg::default().place || !c.general.monitor.is_empty();
            if button(ui, "Reset the layout", moved, "They are where they stood to begin with.") {
                st.sure = Some(Sure::Places);
            }
        });
    });
    if again {
        st.facts.seen = None;
    }
}
