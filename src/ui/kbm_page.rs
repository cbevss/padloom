//! Keyboard & mouse page: a live keyboard and mouse at the top (keys light up as you press them,
//! click one to pick it), and under it the list of every input with what it does. Any key or mouse
//! button can be rebound with the same editor controller buttons use (actions, key combos, hold,
//! toggle, turbo) or made to press a controller input. Binds live in each set, so set switching works too.

use super::editor;
use super::kbm_overlay;
use super::theme::*;
use super::App;
use crate::keys;
use crate::model::*;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, vec2};

/// Every input the lists show: mouse buttons first, then the full-size keyboard in reading order.
fn all_inputs() -> Vec<u16> {
    let mut v: Vec<u16> = vec![0x01, 0x02, 0x04, 0x05, 0x06];
    for k in kbm_overlay::keys(KbmSize::Complete) {
        if !v.contains(&k.vk) {
            v.push(k.vk);
        }
    }
    v
}

/// What a key does in this set, in a few words; `None` when it is left alone.
fn summary(set: &Set, vk: u16, kind: ControllerKind) -> Option<String> {
    if let Some(t) = set.key_pad.get(&vk) {
        return Some(format!("Controller: {}", t.label(kind)));
    }
    let b = set.keys.get(&vk)?;
    if b.is_empty() && b.turbo {
        Some("Turbo".into())
    } else if b.is_empty() {
        None
    } else {
        Some(editor::binding_summary(b))
    }
}

impl App {
    pub(super) fn kbm_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let mut changed = false;
        let sel_id = egui::Id::new("kbm-selected");
        let add_id = egui::Id::new("kbm-add");
        let all_id = egui::Id::new("kbm-show-all");
        // Watch the keyboard and mouse so the picture lights up, and keep it moving.
        crate::kbm::observe();
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        let kind = cfg.last_kind;
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Keyboard & mouse", cfg);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // Sets, same as on the Controller page: click to switch.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for i in 0..SET_COUNT {
                        let sel = self.edit_set == i;
                        let s = &self.edit.sets[i];
                        let label = if s.name.is_empty() { format!("{}", i + 1) } else { format!("{}  {}", i + 1, s.name) };
                        let col = if sel { pal().text } else if s.keys.is_empty() && s.key_pad.is_empty() { pal().faint } else { pal().muted };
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
                let mut selected: Option<u16> = ui.data(|d| d.get_temp(sel_id));
                if let Some(vk) = self.cap.take(add_id).filter(|v| *v != 0) {
                    selected = Some(vk);
                }

                // The live keyboard and mouse.
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        section_title(ui, "Keyboard and mouse");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            segmented(ui, &mut cfg.kbm_view, &[(KbmSize::Small, "Small"), (KbmSize::Gaming, "Gaming"), (KbmSize::Full, "Compact"), (KbmSize::Complete, "Full size")]);
                        });
                    });
                    ui.label(RichText::new("Keys light up as you press them, and the wheel lights at the top or bottom as you scroll. Click a key or mouse button to choose what it does. Outlined keys already do something in this set.").size(12.0).color(pal().muted));
                    ui.add_space(6.0);
                    let w = ui.available_width();
                    let h = (w / kbm_overlay::aspect(cfg.kbm_view)).clamp(150.0, 360.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
                    let bound = |vk: u16| summary(set, vk, kind).is_some();
                    let pick = kbm_overlay::Pick { selected, bound: &bound, accent: pal().accent };
                    if let Some(vk) = kbm_overlay::paint_pick(ui, rect, cfg.kbm_view, crate::kbm::pressed, pal().glow, &pick) {
                        selected = Some(vk);
                    }
                });
                ui.add_space(10.0);

                ui.columns(2, |cols| {
                    // Every input and what it does.
                    let ui = &mut cols[0];
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut show_all: bool = ui.data(|d| d.get_temp(all_id)).unwrap_or(true);
                        ui.horizontal(|ui| {
                            section_title(ui, "Inputs");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                segmented(ui, &mut show_all, &[(false, "Bound"), (true, "All")]);
                            });
                        });
                        ui.data_mut(|d| d.insert_temp(all_id, show_all));
                        if self.cap.is_capturing(add_id) {
                            let dots = ".".repeat(1 + (ui.input(|i| i.time) * 3.0) as usize % 3);
                            ui.add(egui::Button::new(RichText::new(format!("Press a key or click{dots}")).color(pal().teal)).min_size(vec2(180.0, 28.0)).fill(pal().capture).stroke(Stroke::new(1.5_f32, pal().teal)));
                        } else if ui.add(primary_button("Find a key by pressing it")).on_hover_text("Click, then press the key or mouse button, including ones not on the picture").clicked() {
                            self.cap.start(add_id);
                        }
                        ui.add_space(6.0);
                        // Bound inputs first, then (on All) everything else in keyboard order.
                        let mut rows: Vec<u16> = set.keys.keys().chain(set.key_pad.keys()).copied().filter(|vk| summary(set, *vk, kind).is_some()).collect();
                        rows.sort_unstable();
                        rows.dedup();
                        let bound_count = rows.len();
                        if show_all {
                            for vk in all_inputs().into_iter().chain(selected) {
                                if !rows.contains(&vk) {
                                    rows.push(vk);
                                }
                            }
                        }
                        if rows.is_empty() {
                            ui.label(RichText::new("Nothing bound in this set yet. Click a key on the picture, or switch to All.").size(12.0).color(pal().faint));
                        }
                        let mut remove = None;
                        egui::ScrollArea::vertical().id_salt("kbm-inputs").max_height(520.0).auto_shrink([false, true]).show(ui, |ui| {
                            for (i, vk) in rows.iter().enumerate() {
                                if i == bound_count && bound_count > 0 {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new("Not bound").size(12.0).color(pal().faint));
                                }
                                let on = selected == Some(*vk);
                                let what = summary(set, *vk, kind);
                                let held = crate::kbm::pressed(*vk);
                                ui.horizontal(|ui| {
                                    let text = match &what {
                                        Some(s) => format!("{}   →   {}", keys::name(*vk), s),
                                        None => keys::name(*vk),
                                    };
                                    let col = if on || held { pal().text } else if what.is_some() { pal().muted } else { pal().faint };
                                    let btn = egui::Button::new(RichText::new(text).color(col))
                                        .min_size(vec2(ui.available_width() - 34.0, 28.0))
                                        .fill(if on { pal().accent_dim } else { Color32::TRANSPARENT })
                                        .stroke(Stroke::new(1.0_f32, if held { pal().glow } else if on { pal().accent } else { pal().border }))
                                        .rounding(Rounding::same(7.0));
                                    if ui.add(btn).clicked() {
                                        selected = Some(*vk);
                                    }
                                    if what.is_some() && ui.add(egui::Button::new("✕").min_size(vec2(28.0, 28.0))).on_hover_text("Clear this bind").clicked() {
                                        remove = Some(*vk);
                                    }
                                });
                            }
                        });
                        if let Some(vk) = remove {
                            set.keys.remove(&vk);
                            set.key_pad.remove(&vk);
                            changed = true;
                        }
                    });

                    // What the chosen input does.
                    let ui = &mut cols[1];
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let Some(vk) = selected else {
                            ui.label(RichText::new("Click a key or mouse button on the picture, or pick one from the list, to choose what it does.").color(pal().muted));
                            return;
                        };
                        ui.label(RichText::new(keys::name(vk)).size(18.0).family(semibold()));
                        ui.add_space(4.0);
                        let mut to_pad = set.key_pad.contains_key(&vk);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Does").color(pal().muted));
                            if segmented(ui, &mut to_pad, &[(false, "Keys and actions"), (true, "Controller button")]) {
                                if to_pad {
                                    set.key_pad.insert(vk, PadTarget::Button(Btn::A));
                                } else {
                                    set.key_pad.remove(&vk);
                                }
                                changed = true;
                            }
                        });
                        ui.add_space(6.0);
                        if let Some(target) = set.key_pad.get_mut(&vk) {
                            let name = target.label(kind);
                            egui::ComboBox::from_id_salt(("kbm-pad", vk)).width(200.0).selected_text(name.clone()).show_ui(ui, |ui| {
                                for t in PadTarget::all() {
                                    if ui.selectable_label(*target == t, t.label(kind)).clicked() && *target != t {
                                        *target = t;
                                        changed = true;
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(RichText::new(format!("Pressing this key presses {name}. It does whatever {name} is set to do in this set on the Controller page (its actions, hold, toggle and turbo). If {name} has nothing set, it is pressed on the virtual controller, when that is turned on in Settings.")).size(12.0).color(pal().muted)).wrap());
                        } else {
                            ui.label(RichText::new("With no action and Turbo on, the key repeats itself while held.").size(12.0).color(pal().faint));
                            ui.add_space(6.0);
                            let mut bind = set.keys.get(&vk).cloned().unwrap_or_default();
                            if editor::binding_editor(ui, &mut self.cap, &mut bind, egui::Id::new(("kbm-bind", vk))) {
                                if bind == Binding::default() {
                                    set.keys.remove(&vk);
                                } else {
                                    set.keys.insert(vk, bind);
                                }
                                changed = true;
                            }
                        }
                    });
                });
                ui.data_mut(|d| match selected {
                    Some(k) => d.insert_temp(sel_id, k),
                    None => d.remove::<u16>(sel_id),
                });
            });
        });
        if changed {
            self.commit_profile();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_cover_every_input_once() {
        let all = all_inputs();
        let mut sorted = all.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len());
        // Five mouse buttons and the 103 different keys of a full-size keyboard.
        assert_eq!(all.len(), 108);
        assert!(all.iter().all(|vk| !keys::name(*vk).starts_with("VK ")), "every listed input has a name");
    }

    #[test]
    fn summary_says_what_a_key_does() {
        let mut set = Set::default();
        assert_eq!(summary(&set, 0x41, ControllerKind::Xbox), None);
        set.key_pad.insert(0x41, PadTarget::Button(Btn::A));
        assert_eq!(summary(&set, 0x41, ControllerKind::Xbox).as_deref(), Some("Controller: A"));
        set.key_pad.insert(0x42, PadTarget::RightTrigger);
        assert_eq!(summary(&set, 0x42, ControllerKind::PlayStation).as_deref(), Some("Controller: R2"));
        set.keys.insert(0x43, Binding { turbo: true, ..Binding::default() });
        assert_eq!(summary(&set, 0x43, ControllerKind::Xbox).as_deref(), Some("Turbo"));
    }
}
