//! Keyboard & mouse page: rebind any key or mouse button with the same editor controller buttons use
//! (actions, key combos, hold, toggle, turbo). Binds live in each set, so set switching works too.

use super::editor;
use super::theme::*;
use super::App;
use crate::keys;
use crate::model::*;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, vec2};

impl App {
    pub(super) fn kbm_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let mut changed = false;
        let sel_id = egui::Id::new("kbm-selected");
        let add_id = egui::Id::new("kbm-add");
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Keyboard & mouse", cfg);
            // Sets, same as on the Controller page: click to switch.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for i in 0..SET_COUNT {
                    let sel = self.edit_set == i;
                    let s = &self.edit.sets[i];
                    let label = if s.name.is_empty() { format!("{}", i + 1) } else { format!("{}  {}", i + 1, s.name) };
                    let col = if sel { pal().text } else if s.keys.is_empty() { pal().faint } else { pal().muted };
                    let btn = egui::Button::new(RichText::new(label).family(semibold()).color(col))
                        .min_size(vec2(32.0, 28.0))
                        .fill(if sel { pal().accent_dim } else { Color32::TRANSPARENT })
                        .stroke(Stroke::new(1.0_f32, if sel { pal().accent } else { pal().border }))
                        .rounding(Rounding::same(7.0));
                    if ui.add(btn).on_hover_text("Switch to this set (rename sets on the Controller page)").clicked() {
                        self.edit_set = i;
                        self.shared.switch_set.store(i as u8, std::sync::atomic::Ordering::Release);
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Bound keys are hidden from games and do what you set instead. Nothing is rebound while Padloom is in front, so you can always type and click here.").size(12.0).color(pal().muted));
            if crate::kbm::GAME_ADMIN.load(std::sync::atomic::Ordering::Relaxed) {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new("Your game runs as administrator, so Windows blocks keyboard and mouse rebinds in it. Close Padloom and open it with Run as administrator.").size(12.0).color(pal().danger)).wrap());
            }
            ui.add_space(10.0);

            let set = &mut self.edit.sets[self.edit_set];
            let mut selected: Option<u16> = ui.data(|d| d.get_temp(sel_id)).filter(|k| set.keys.contains_key(k));
            if selected.is_none() {
                selected = set.keys.keys().next().copied();
            }

            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Keys");
                    if let Some(vk) = self.cap.take(add_id).filter(|v| *v != 0) {
                        set.keys.entry(vk).or_default();
                        selected = Some(vk);
                        changed = true;
                    }
                    if self.cap.is_capturing(add_id) {
                        let dots = ".".repeat(1 + (ui.input(|i| i.time) * 3.0) as usize % 3);
                        ui.add(egui::Button::new(RichText::new(format!("Press a key or click{dots}")).color(pal().teal)).min_size(vec2(180.0, 28.0)).fill(pal().capture).stroke(Stroke::new(1.5_f32, pal().teal)));
                        ui.ctx().request_repaint();
                    } else if ui.add(primary_button("+ Add key")).on_hover_text("Click, then press the key or mouse button to rebind").clicked() {
                        self.cap.start(add_id);
                    }
                    ui.add_space(6.0);
                    if set.keys.is_empty() {
                        ui.label(RichText::new("Nothing bound in this set yet. Click + Add key, then press a key or mouse button.").size(12.0).color(pal().faint));
                    }
                    let mut remove = None;
                    for (vk, b) in set.keys.iter() {
                        let on = selected == Some(*vk);
                        ui.horizontal(|ui| {
                            let summary = if b.is_empty() && b.turbo { "Turbo".to_string() } else if b.is_empty() { "Not set".to_string() } else { editor::binding_summary(b) };
                            let text = RichText::new(format!("{}   →   {}", keys::name(*vk), summary)).color(if on { pal().text } else { pal().muted });
                            let btn = egui::Button::new(text)
                                .min_size(vec2(ui.available_width() - 34.0, 28.0))
                                .fill(if on { pal().accent_dim } else { Color32::TRANSPARENT })
                                .stroke(Stroke::new(1.0_f32, if on { pal().accent } else { pal().border }))
                                .rounding(Rounding::same(7.0));
                            if ui.add(btn).clicked() {
                                selected = Some(*vk);
                            }
                            if ui.add(egui::Button::new("✕").min_size(vec2(28.0, 28.0))).on_hover_text("Remove").clicked() {
                                remove = Some(*vk);
                            }
                        });
                    }
                    if let Some(vk) = remove {
                        set.keys.remove(&vk);
                        if selected == Some(vk) {
                            selected = None;
                        }
                        changed = true;
                    }
                });

                let ui = &mut cols[1];
                if let Some(vk) = selected {
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(keys::name(vk)).size(18.0).family(semibold()));
                        ui.label(RichText::new("With no action and Turbo on, the key repeats itself while held.").size(12.0).color(pal().faint));
                        ui.add_space(6.0);
                        let mut bind = set.keys.get(&vk).cloned().unwrap_or_default();
                        if editor::binding_editor(ui, &mut self.cap, &mut bind, egui::Id::new(("kbm-bind", vk))) {
                            set.keys.insert(vk, bind);
                            changed = true;
                        }
                    });
                }
            });
            ui.data_mut(|d| match selected {
                Some(k) => d.insert_temp(sel_id, k),
                None => d.remove::<u16>(sel_id),
            });
        });
        if changed {
            self.commit_profile();
        }
    }
}
