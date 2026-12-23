//! The Controller page's Chords tab: two buttons pressed together do something of their own.

use super::theme::*;
use super::{App, editor};
use crate::model::*;
use eframe::egui::{self, Stroke};

impl App {
    pub(super) fn controller_chords(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let kind = self.kind;
        let title = set_title(&self.edit.sets[self.edit_set].name, self.edit_set);
        let open_id = egui::Id::new(("chord-open", self.edit_set));
        let mut open: Option<usize> = ui.data(|d| d.get_temp(open_id));
        let set = &mut self.edit.sets[self.edit_set];
        let cap = &mut self.cap;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Chords");
            ui.label(rt(tf!("Press two buttons together and they do something of their own, in {title}: left bumper with A can be a key that neither sends alone. It doubles what a controller can do without giving up a button.")).size(12.0).color(pal().muted));
            ui.label(rt("Hold one and press the other, or press both at once. A button that is in a chord answers a twentieth of a second later on its own, while Padloom waits to see whether its partner follows.").size(12.0).color(pal().muted));
            ui.add_space(6.0);
            let buttons: Vec<Btn> = Btn::ALL.into_iter().filter(|b| *b != Btn::Touchpad || kind.has_touchpad()).collect();
            let mut remove = None;
            let count = set.chords.len();
            for (i, c) in set.chords.iter_mut().enumerate() {
                let is_open = open == Some(i);
                egui::Frame::none().fill(pal().inset).stroke(Stroke::new(1.0_f32, if is_open { pal().accent } else { pal().border })).rounding(egui::Rounding::same(9.0)).inner_margin(egui::Margin::symmetric(12.0, 8.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        for (n, slot) in [&mut c.a, &mut c.b].into_iter().enumerate() {
                            if n == 1 {
                                ui.label(rt("+").color(pal().muted));
                            }
                            egui::ComboBox::from_id_salt(("chord-button", i, n)).width(150.0).selected_text(tx(kind.label(*slot))).show_ui(ui, |ui| {
                                for b in &buttons {
                                    changed |= ui.selectable_value(slot, *b, tx(kind.label(*b))).changed();
                                }
                            });
                        }
                        ui.label(rt("→").color(pal().muted));
                        let summary = if c.binding.is_empty() { ts("Nothing yet") } else { editor::binding_summary(&c.binding) };
                        ui.add(egui::Label::new(egui::RichText::new(summary).color(if c.binding.is_empty() { pal().faint } else { pal().text })).truncate());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(ghost_button("Remove")).clicked() {
                                remove = Some(i);
                            }
                            if ui.add(ghost_button(if is_open { "Done" } else { "Change what it does" })).clicked() {
                                open = if is_open { None } else { Some(i) };
                            }
                        });
                    });
                    if c.a == c.b {
                        ui.label(rt("Pick two different buttons.").size(12.0).color(pal().danger));
                    }
                    if is_open {
                        ui.add_space(6.0);
                        changed |= editor::binding_editor(ui, cap, &mut c.binding, egui::Id::new(("chord-binding", i)));
                    }
                });
                ui.add_space(6.0);
            }
            if let Some(i) = remove {
                set.chords.remove(i);
                open = None;
                changed = true;
            }
            if count == 0 {
                ui.label(rt("No chords in this configuration yet.").color(pal().faint));
            }
            if ui.add_enabled(count < MAX_CHORDS, primary_button("+ Add a chord")).clicked() {
                // The first pair not used yet, starting with the bumpers and face buttons.
                let pairs = [(Btn::LB, Btn::A), (Btn::LB, Btn::B), (Btn::LB, Btn::X), (Btn::LB, Btn::Y), (Btn::RB, Btn::A), (Btn::RB, Btn::B), (Btn::RB, Btn::X), (Btn::RB, Btn::Y)];
                let (a, b) = pairs.into_iter().find(|(a, b)| !set.chords.iter().any(|c| (c.a, c.b) == (*a, *b) || (c.a, c.b) == (*b, *a))).unwrap_or((Btn::LB, Btn::RB));
                set.chords.push(Chord { a, b, binding: Binding::default() });
                open = Some(set.chords.len() - 1);
                changed = true;
            }
        });
        ui.data_mut(|d| match open {
            Some(i) => d.insert_temp(open_id, i),
            None => {
                d.remove::<usize>(open_id);
            }
        });
        changed
    }
}
