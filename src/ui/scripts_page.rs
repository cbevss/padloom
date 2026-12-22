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
This works with Xbox, DualSense, DualSense Edge and DualShock 4 controllers; PlayStation names (Cross, Circle, Square, Triangle, L1, R1, L2, R2, Options, Touchpad, Mute) work as well, and GetControllerType() says which one is connected. \
For finer mouse movement set Mouse precision on a script: at 100, MoveMouseRelative(0, 150) moves 1.5 pixels, so you type whole numbers and get steps of a hundredth of a pixel.";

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
                    let text = RichText::new(format!("{} {}", if run { "●" } else { "○" }, s.name)).color(if on { pal().text } else { pal().muted });
                    let b = egui::Button::new(text)
                        .min_size(vec2(0.0, CTL_H))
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
                            ui.label(RichText::new("● Running").color(pal().teal));
                        } else if ui.add(primary_button("Run")).on_hover_text("Runs until you press Stop").clicked() {
                            scripts::start(&list[sel]);
                        }
                        if !running {
                            ui.label(RichText::new("○ Stopped").color(pal().muted));
                        }
                    });
                });
                ui.add_space(6.0);
                // Hotkeys: any key, mouse button, controller button or trigger, with modifiers.
                let pick_id = egui::Id::new("script-hotkey-pick");
                // (script, hotkey being replaced or None for a new one, what has been pressed so far, when it began)
                let mut pick: Option<(usize, Option<usize>, scripts::Picker, std::time::Instant)> = ui.data(|d| d.get_temp(pick_id));
                if pick.as_ref().is_some_and(|p| p.0 != sel || p.3.elapsed().as_secs() >= 10) {
                    pick = None;
                }
                let mut cancel = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label("Hotkeys");
                    let def = &mut list[sel];
                    let mut remove = None;
                    for (i, hk) in def.hotkeys.iter().enumerate() {
                        let picking = pick.as_ref().is_some_and(|p| p.1 == Some(i));
                        let text = if picking { RichText::new("Press any button…").color(pal().accent) } else { RichText::new(hk.label()).color(pal().text) };
                        let chip = egui::Button::new(text).min_size(vec2(0.0, CTL_H)).fill(pal().inset).stroke(Stroke::new(1.0_f32, if picking { pal().accent } else { pal().border })).rounding(Rounding::same(7.0));
                        if ui.add(chip).on_hover_text("Click, then press the new button").clicked() && pick.is_none() {
                            pick = Some((sel, Some(i), scripts::Picker::default(), std::time::Instant::now()));
                        }
                        if ui.add(egui::Button::new(RichText::new("×").size(15.0).color(pal().muted)).frame(false)).on_hover_text("Remove this hotkey").clicked() {
                            remove = Some(i);
                        }
                        ui.add_space(4.0);
                    }
                    if pick.as_ref().is_some_and(|p| p.1.is_none()) {
                        let chip = egui::Button::new(RichText::new("Press any button…").color(pal().accent)).min_size(vec2(0.0, CTL_H)).fill(pal().inset).stroke(Stroke::new(1.0_f32, pal().accent)).rounding(Rounding::same(7.0));
                        ui.add(chip);
                    }
                    if pick.is_some() {
                        cancel = ui.add(ghost_button("Cancel")).clicked();
                    } else if ui.add(ghost_button("+ Add hotkey")).on_hover_text("Then press a key, mouse button, controller button or trigger. Hold Ctrl, Shift, Alt or Win first for a combination.").clicked() {
                        pick = Some((sel, None, scripts::Picker::default(), std::time::Instant::now()));
                    }
                    if let Some(i) = remove {
                        def.hotkeys.remove(i);
                        pick = None;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Laid out from the right, so the options are listed last first.
                        segmented(ui, &mut def.mode, &[(scripts::HotMode::Hold, "Hold"), (scripts::HotMode::Toggle, "Toggle")]);
                    });
                });
                if cancel {
                    pick = None;
                }
                if let Some((_, slot, picker, _)) = &mut pick {
                    let key = |vk: u16| crate::platform::key_is_down(vk);
                    if let Some(hk) = picker.step(&scripts::Inputs { key: &key, pad: scripts::pad_snapshot() }) {
                        let def = &mut list[sel];
                        // The same hotkey twice on one script would be one hotkey.
                        let dup = def.hotkeys.iter().position(|h| *h == hk);
                        match (*slot, dup) {
                            (Some(i), Some(d)) if i != d => {
                                def.hotkeys.remove(i);
                            }
                            (Some(i), _) => def.hotkeys[i] = hk,
                            (None, None) => def.hotkeys.push(hk),
                            (None, Some(_)) => {}
                        }
                        pick = None;
                    }
                    ui.ctx().request_repaint();
                }
                ui.data_mut(|d| match &pick {
                    Some(p) => d.insert_temp(pick_id, p.clone()),
                    None => d.remove::<(usize, Option<usize>, scripts::Picker, std::time::Instant)>(pick_id),
                });
                let def = &list[sel];
                let hint = if pick.is_some() {
                    "Press a key, mouse button, controller button or trigger. Hold Ctrl, Shift, Alt or Win first for a combination; left click can't be used."
                } else if def.hotkeys.is_empty() {
                    "No hotkey yet. Add one to start and stop this script from any app, without editing it."
                } else if def.mode == scripts::HotMode::Hold {
                    "Hold: the script runs while a hotkey is held and stops when you let go. Works in any app, not while Padloom is in front."
                } else {
                    "Toggle: press a hotkey to start the script, press again to stop it. Works in any app, not while Padloom is in front."
                };
                ui.label(RichText::new(hint).size(12.0).color(pal().muted));
                if !def.hotkeys.is_empty() && !scripts::allowed() {
                    ui.label(RichText::new(if cfg.enabled { "Hotkeys are waiting: Only in games is on and no game is in front." } else { "Hotkeys are waiting: Mapping is off." }).size(12.0).color(pal().teal));
                }
                // Mouse precision: MoveMouseRelative in tenths, hundredths or thousandths of a pixel.
                ui.add_space(4.0);
                let mut precision = list[sel].mouse_precision();
                ui.horizontal(|ui| {
                    ui.label("Mouse precision");
                    ui.add_enabled_ui(!running, |ui| {
                        segmented(ui, &mut precision, &[(1, "1"), (10, "10"), (100, "100"), (1000, "1000")]);
                    });
                });
                if precision != list[sel].mouse_precision() {
                    list[sel].precision = precision;
                }
                let hint = match precision {
                    1 => "1: MoveMouseRelative counts whole pixels, as scripts always have.".to_string(),
                    p => format!("{p}: MoveMouseRelative counts 1/{p} of a pixel, so MoveMouseRelative(0, {}) moves 1.5 pixels down. Type whole numbers; what's left over is kept for the next move.", p as u32 * 3 / 2),
                };
                ui.label(RichText::new(hint).size(12.0).color(pal().muted));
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
                    console(ui, &log);
                }
                if running {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                }
            });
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

/// A script's output: the full width of the card, with text that can be selected by dragging
/// (the list follows the pointer past its top or bottom edge) and copied.
fn console(ui: &mut egui::Ui, log: &[String]) {
    let text = log.join("\n");
    ui.horizontal(|ui| {
        section_title(ui, "Output");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(ghost_button("Copy all")).on_hover_text("Copies every line. To copy part of it, drag over the lines and press Ctrl+C.").clicked() {
                ui.ctx().copy_text(text.clone());
            }
            ui.label(RichText::new(format!("{} lines", log.len())).size(12.0).color(pal().faint));
        });
    });
    let (plain, error) = (pal().muted, Color32::from_rgb(240, 110, 110));
    let mut layouter = move |ui: &egui::Ui, text: &str, wrap: f32| {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = wrap;
        let font = egui::FontId::monospace(12.0);
        for line in text.split_inclusive('\n') {
            let colour = if line.starts_with("Error") { error } else { plain };
            job.append(line, 0.0, egui::TextFormat::simple(font.clone(), colour));
        }
        ui.fonts(|f| f.layout_job(job))
    };
    egui::Frame::none().fill(pal().inset).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::same(8.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt("script-log").max_height(220.0).auto_shrink([false, true]).stick_to_bottom(true).show(ui, |ui| {
            let view = ui.clip_rect();
            // Read-only: it can be selected and copied, not typed in.
            let mut shown: &str = &text;
            let out = egui::TextEdit::multiline(&mut shown).id_salt("script-log-text").frame(false).desired_width(f32::INFINITY).desired_rows(1).layouter(&mut layouter).show(ui);
            // Dragging a selection past the top or bottom edge scrolls on, faster the further out.
            if let Some(at) = out.response.interact_pointer_pos().filter(|_| out.response.dragged()) {
                let past = if at.y < view.top() { view.top() - at.y } else if at.y > view.bottom() { view.bottom() - at.y } else { 0.0 };
                if past != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, past.clamp(-60.0, 60.0) * 0.5));
                    ui.ctx().request_repaint();
                }
            }
        });
    });
}
