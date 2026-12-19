//! Scripts page: paste or import Lua scripts written like Logitech G Hub ones, then Run/Stop.

use super::theme::*;
use super::App;
use crate::model::Config;
use crate::scripts::{self, ScriptDef};
use crate::storage;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, vec2};
use std::sync::atomic::Ordering;

const HELP: &str = "Works like G Hub scripts: define OnEvent(event, arg) and use MoveMouseRelative, PressKey, ReleaseKey, PressMouseButton, IsMouseButtonPressed, Sleep, OutputLogMessage and the rest. \
Controllers send CONTROLLER_BUTTON_PRESSED / RELEASED with the button name (A, B, X, Y, LB, RB, LT, RT, DPadUp...), and IsControllerButtonPressed(\"A\") and GetControllerAxis(\"LX\") read the pad. \
This works with Xbox, DualSense, DualSense Edge and DualShock 4 controllers; PlayStation names (Cross, Circle, Square, Triangle, L1, R1, L2, R2, Options, Touchpad, Mute) work as well, and GetControllerType() says which one is connected.";

fn unique(list: &[ScriptDef], base: &str) -> String {
    let mut name = base.to_string();
    let mut n = 2;
    while list.iter().any(|s| s.name == name) {
        name = format!("{base} {n}");
        n += 1;
    }
    name
}

impl App {
    pub(super) fn scripts_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let list_id = egui::Id::new("scripts-list");
        let sel_id = egui::Id::new("scripts-sel");
        let mut list: Vec<ScriptDef> = ctx.data_mut(|d| d.get_temp(list_id)).unwrap_or_else(storage::load_scripts);
        let mut sel: usize = ctx.data(|d| d.get_temp(sel_id)).unwrap_or(0);
        let before = list.clone();

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Scripts", cfg);
            ui.horizontal(|ui| {
                if ui.add(primary_button("+ New script")).clicked() {
                    let name = unique(&list, "New script");
                    list.push(ScriptDef { name, code: "function OnEvent(event, arg)\n    if event == \"MOUSE_BUTTON_PRESSED\" and arg == 5 then\n        OutputLogMessage(\"Forward button\\n\")\n    end\nend\n".into(), ..Default::default() });
                    sel = list.len() - 1;
                }
                if ui.add(ghost_button("Import file…")).on_hover_text(".lua or .txt").clicked() {
                    if let Some(path) = crate::platform::open_script_dialog(self.hwnd.load(Ordering::Relaxed)) {
                        match std::fs::read(&path) {
                            Ok(bytes) => {
                                let code = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').replace("\r\n", "\n");
                                let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into());
                                list.push(ScriptDef { name: unique(&list, &stem), code, ..Default::default() });
                                sel = list.len() - 1;
                            }
                            Err(e) => self.notify(format!("Could not read the file: {e}"), true),
                        }
                    }
                }
                ui.menu_button("Library", |ui| {
                    ui.set_min_width(300.0);
                    for p in super::script_library::PRESETS {
                        let r = ui.add(egui::Button::new(RichText::new(p.name).family(semibold())).fill(Color32::TRANSPARENT)).on_hover_text(p.about);
                        if r.clicked() {
                            list.push(ScriptDef { name: unique(&list, p.name), code: p.code.into(), ..Default::default() });
                            sel = list.len() - 1;
                            ui.close_menu();
                        }
                    }
                })
                .response
                .on_hover_text("Ready-made scripts to start from");
                if ui.add(ghost_button("Paste as new")).on_hover_text("Makes a script from what you've copied").clicked() {
                    if let Ok(mut cb) = arboard_text() {
                        cb = cb.replace("\r\n", "\n");
                        if !cb.trim().is_empty() {
                            list.push(ScriptDef { name: unique(&list, "Pasted script"), code: cb, ..Default::default() });
                            sel = list.len() - 1;
                        }
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(HELP).size(12.0).color(pal().muted));
            if cfg.only_in_game {
                ui.label(RichText::new("Only in games is on: scripts pause while something other than a game is in front.").size(12.0).color(pal().teal));
            }
            ui.add_space(10.0);
            if list.is_empty() {
                ui.label(RichText::new("No scripts yet. Make one, import a .lua or .txt file, or copy a script and press Paste as new.").color(pal().faint));
                return;
            }
            sel = sel.min(list.len() - 1);

            // Script tabs.
            ui.horizontal_wrapped(|ui| {
                for (i, s) in list.iter().enumerate() {
                    let on = i == sel;
                    let run = scripts::is_running(&s.name);
                    let text = RichText::new(if run { format!("● {}", s.name) } else { s.name.clone() }).color(if on { pal().text } else { pal().muted });
                    let b = egui::Button::new(text)
                        .min_size(vec2(0.0, 28.0))
                        .fill(if on { pal().accent_dim } else { Color32::TRANSPARENT })
                        .stroke(Stroke::new(1.0_f32, if on { pal().accent } else { pal().border }))
                        .rounding(Rounding::same(7.0));
                    if ui.add(b).clicked() {
                        sel = i;
                    }
                }
            });
            ui.add_space(8.0);

            let mut delete = false;
            let mut wrong_key = false;
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let running = scripts::is_running(&list[sel].name);
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let old = list[sel].name.clone();
                    let r = ui.add_enabled(!running, egui::TextEdit::singleline(&mut list[sel].name).desired_width(220.0));
                    if r.lost_focus() && (list[sel].name.trim().is_empty() || list.iter().filter(|s| s.name == list[sel].name).count() > 1) {
                        list[sel].name = old;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(ghost_button("Delete")).clicked() {
                            delete = true;
                        }
                        if running {
                            if ui.add(primary_button("Stop")).clicked() {
                                scripts::stop(&list[sel].name);
                            }
                            ui.label(RichText::new("Running").color(pal().teal));
                        } else if ui.add(primary_button("Run")).on_hover_text("Runs until you press Stop").clicked() {
                            scripts::start(&list[sel]);
                        }
                    });
                });
                ui.add_space(6.0);
                // A key, mouse button or controller button that starts the script and stops it again.
                ui.horizontal(|ui| {
                    ui.label("Start / stop with");
                    let id = ui.id().with(("script-toggle", sel));
                    let def = &mut list[sel];
                    let mut vk = def.toggle_key.unwrap_or(0);
                    if def.toggle_key.is_some() || self.cap.active() {
                        if super::editor::key_field(ui, &mut self.cap, &mut vk, id) {
                            if vk == 0x01 {
                                wrong_key = true;
                            } else {
                                def.toggle_key = Some(vk);
                            }
                        }
                    }
                    if def.toggle_key.is_none() && !self.cap.active() && ui.add(ghost_button("Set key")).on_hover_text("Any key or mouse button except left click").clicked() {
                        def.toggle_key = Some(0x77); // F8 until the key pressed next replaces it
                        self.cap.start(id);
                    }
                    if def.toggle_key.is_some() && ui.add(egui::Button::new(RichText::new("Remove").size(12.0).color(pal().danger)).frame(false)).clicked() {
                        def.toggle_key = None;
                    }
                    ui.add_space(12.0);
                    ui.label("or controller button");
                    egui::ComboBox::from_id_salt("script-toggle-pad").selected_text(def.toggle_pad.map_or("None", scripts::btn_name)).show_ui(ui, |ui| {
                        ui.selectable_value(&mut def.toggle_pad, None, "None");
                        for b in crate::model::Btn::ALL {
                            ui.selectable_value(&mut def.toggle_pad, Some(b), scripts::btn_name(b));
                        }
                    });
                });
                ui.label(RichText::new("Press it in any app to start the script, and again to stop it. It does nothing while Padloom itself is in front.").size(12.0).color(pal().muted));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().id_salt("script-code").max_height(380.0).show(ui, |ui| {
                    ui.add_enabled(
                        !running,
                        egui::TextEdit::multiline(&mut list[sel].code).code_editor().desired_rows(18).desired_width(f32::INFINITY).hint_text("Paste your script here (Ctrl+V)"),
                    );
                });
                if running {
                    ui.label(RichText::new("Stop the script to edit it.").size(12.0).color(pal().faint));
                }
                let log = scripts::log(&list[sel].name);
                if !log.is_empty() {
                    ui.add_space(6.0);
                    section_title(ui, "Output");
                    egui::ScrollArea::vertical().id_salt("script-log").max_height(120.0).stick_to_bottom(true).show(ui, |ui| {
                        for l in &log {
                            let col = if l.starts_with("Error") { Color32::from_rgb(240, 110, 110) } else { pal().muted };
                            ui.label(RichText::new(l).monospace().size(12.0).color(col));
                        }
                    });
                }
                if running {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                }
            });
            if wrong_key {
                self.notify("Left click would start and stop the script on every click. Pick another key or mouse button.", true);
            }
            if delete {
                scripts::stop(&list[sel].name);
                list.remove(sel);
                sel = sel.saturating_sub(1);
            }
        });

        if list != before {
            scripts::set_library(&list);
            if let Err(e) = storage::save_scripts(&list) {
                self.notify(format!("Could not save scripts: {e}"), true);
            }
        }
        ctx.data_mut(|d| {
            d.insert_temp(list_id, list);
            d.insert_temp(sel_id, sel);
        });
    }
}

/// Text on the clipboard.
fn arboard_text() -> Result<String, ()> {
    crate::platform::clipboard_text().ok_or(())
}
