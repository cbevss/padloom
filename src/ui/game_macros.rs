//! Game macros tab: ready-made, non-competitive macros per game that can be added to the macro library.

use super::App;
use super::theme::*;
use crate::model::*;
use crate::presets;
use eframe::egui::{self, RichText, Rounding, Stroke};
use std::time::Instant;

impl App {
    pub(super) fn game_macros_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let library = presets::library();
        if self.game_sel >= library.len() {
            self.game_sel = 0;
        }
        let existing: Vec<String> = self.shared.macros.lock().map(|m| m.iter().map(|x| x.name.clone()).collect()).unwrap_or_default();
        let mut add: Vec<MacroDef> = Vec::new();

        egui::SidePanel::left("game_list").exact_width(250.0).resizable(false).frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin { left: 26.0, right: 8.0, top: 20.0, bottom: 20.0 })).show(ctx, |ui| {
            ui.heading("Game macros");
            ui.label(RichText::new("Chat, single-player cheats and shortcuts. Nothing that plays the game for you.").size(12.0).color(pal().muted));
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, g) in library.iter().enumerate() {
                    let sel = i == self.game_sel;
                    let resp = egui::Frame::none()
                        .fill(if sel { pal().card_hi } else { pal().card })
                        .stroke(Stroke::new(1.0_f32, if sel { pal().accent } else { pal().border }))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(g.game).family(semibold()));
                            ui.label(RichText::new(format!("{} macros", g.macros.len())).size(12.0).color(pal().muted));
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.game_sel = i;
                    }
                    ui.add_space(6.0);
                }
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin { left: 12.0, right: 26.0, top: 20.0, bottom: 20.0 })).show(ctx, |ui| {
            self.header(ui, "", cfg);
            let g = &library[self.game_sel];
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(g.game).size(18.0).family(semibold()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let missing: Vec<&presets::PresetMacro> = g.macros.iter().filter(|m| !existing.contains(&format!("{} · {}", g.game, m.name))).collect();
                            if ui.add_enabled(!missing.is_empty(), primary_button("Add all")).clicked() {
                                for m in missing {
                                    add.push(MacroDef { name: format!("{} · {}", g.game, m.name), steps: m.steps.clone(), repeat: 1, hotkey: None });
                                }
                            }
                        });
                    });
                    ui.label(RichText::new(g.note).size(12.0).color(pal().muted));
                });
                ui.add_space(12.0);
                for m in &g.macros {
                    let full = format!("{} · {}", g.game, m.name);
                    let added = existing.contains(&full);
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                // Leave room for the button so long descriptions wrap instead of running under it.
                                ui.set_max_width((ui.available_width() - 170.0).max(160.0));
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(m.name).family(semibold()));
                                ui.label(RichText::new(m.description).size(12.0).color(pal().muted));
                                ui.label(RichText::new(format!("{} steps", m.steps.len())).size(11.0).color(pal().faint));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if added {
                                    ui.label(RichText::new("Added").color(pal().teal));
                                } else if ui.add(ghost_button("Add to my macros")).clicked() {
                                    add.push(MacroDef { name: full.clone(), steps: m.steps.clone(), repeat: 1, hotkey: None });
                                }
                            });
                        });
                    });
                    ui.add_space(8.0);
                }
                ui.label(RichText::new("Added macros appear in the Macros tab. Bind one in the Controller tab with Add action → Saved macro.").size(12.0).color(pal().faint));
            });
        });

        if !add.is_empty() {
            let n = add.len();
            if let Ok(mut lib) = self.shared.macros.lock() {
                for m in add {
                    if !lib.iter().any(|x| x.name == m.name) {
                        lib.push(m);
                    }
                }
            }
            self.mac.dirty = Some(Instant::now());
            self.toast = Some((format!("Added {n} macro{} to your library", if n == 1 { "" } else { "s" }), Instant::now(), false));
        }
    }
}
