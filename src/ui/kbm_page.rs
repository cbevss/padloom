//! Keyboard & mouse page: a live keyboard and mouse at the top (keys light up as you press them,
//! click one to pick it), and under it the mouse inputs and the editor for the chosen key. Any key or mouse
//! button can be rebound with the same editor controller buttons use (actions, key combos, hold,
//! toggle, turbo) or made to press a controller input. Binds live in each set, so set switching works too.

use super::editor;
use super::kbm_overlay;
use super::theme::*;
use super::App;
use crate::keys;
use crate::model::*;
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, vec2};

/// The mouse buttons Windows can rebind, in the order they are listed.
const MOUSE_INPUTS: [u16; 5] = [0x01, 0x02, 0x04, 0x05, 0x06];

/// The tabs of what the chosen key does.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Basic,
    Pad,
    Advanced,
}

/// What a key does in this set, in a few words; `None` when it is left alone.
fn summary(set: &Set, vk: u16, kind: ControllerKind) -> Option<String> {
    if let Some(t) = set.key_pad.get(&vk) {
        return Some(tf!("Controller: {}", t.label(kind)));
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
    /// The plus after the set tabs: adds a set and takes this row to it. Says whether it did.
    pub(super) fn add_set_button(&mut self, ui: &mut egui::Ui, kbm: bool) -> bool {
        let full = if kbm { self.edit.shown_kbm_sets() } else { self.edit.shown_sets() } >= SET_COUNT;
        if full {
            return false;
        }
        let plus = egui::Button::new(rt("+").size(16.0).color(pal().muted)).min_size(vec2(32.0, CTL_H)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(7.0));
        if !ui.add(plus).on_hover_text(tx("Add a set")).clicked() {
            return false;
        }
        if let Some(i) = if kbm { self.edit.add_kbm_set() } else { self.edit.add_set() } {
            if kbm {
                self.kbm_set = i;
                self.shared.switch_kbm_set.store(i as u8, std::sync::atomic::Ordering::Release);
            } else {
                self.edit_set = i;
                self.shared.switch_set.store(i as u8, std::sync::atomic::Ordering::Release);
            }
        }
        true
    }

    /// A hotkey shown as a chip: click it, then press the button. With a × to clear it.
    pub(super) fn hotkey_chip(ui: &mut egui::Ui, id: egui::Id, slot: &mut Option<crate::scripts::Hotkey>) {
        let mut pick: Option<(crate::scripts::Picker, std::time::Instant)> = ui.data(|d| d.get_temp(id));
        if pick.as_ref().is_some_and(|p| p.1.elapsed().as_secs() >= 10) {
            pick = None;
        }
        let text = match (&pick, &*slot) {
            (Some(_), _) => rt("Press any button…").color(pal().accent),
            (None, Some(hk)) => rt(hk.label()).color(pal().text),
            (None, None) => rt("Set key").color(pal().muted),
        };
        let chip = egui::Button::new(tx(text)).min_size(vec2(0.0, CTL_H)).fill(pal().inset).stroke(Stroke::new(1.0_f32, if pick.is_some() { pal().accent } else { pal().border })).rounding(Rounding::same(7.0));
        if ui.add(chip).on_hover_text(tx("Click, then press a key, mouse button, controller button or trigger. Hold Ctrl, Shift, Alt or Win first for a combination.")).clicked() {
            pick = if pick.is_some() { None } else { Some((crate::scripts::Picker::default(), std::time::Instant::now())) };
        }
        if pick.is_none() && slot.is_some() && ui.add(egui::Button::new(rt("×").size(15.0).color(pal().muted)).frame(false)).on_hover_text(tx("Remove this key")).clicked() {
            *slot = None;
        }
        if let Some((picker, _)) = &mut pick {
            let key = |vk: u16| crate::platform::key_is_down(vk);
            if let Some(hk) = picker.step(&crate::scripts::Inputs { key: &key, pad: crate::scripts::pad_snapshot() }) {
                *slot = Some(hk);
                pick = None;
            }
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| match &pick {
            Some(p) => d.insert_temp(id, p.clone()),
            None => d.remove::<(crate::scripts::Picker, std::time::Instant)>(id),
        });
    }

    /// The cog after a row of sets, with that row's options; and a "Paused" chip while its pause key is on.
    pub(super) fn row_gear(&mut self, ui: &mut egui::Ui, cfg: &mut Config, kbm: bool) {
        let which = usize::from(kbm);
        let what = if kbm { "keyboard and mouse" } else { "controller" };
        let shown = if kbm { self.edit.shown_kbm_sets() } else { self.edit.shown_sets() };
        let set_name = |i: usize, p: &Profile| match p.sets.get(i).map(|s| s.name.as_str()) {
            // Names belong to the controller's sets; the keyboard's go by number.
            Some(n) if !n.is_empty() && !kbm => format!("{}  {n}", i + 1),
            _ => tf!("Set {}", i + 1),
        };
        ui.add_space(2.0);
        let button = egui::Button::new("").min_size(vec2(32.0, CTL_H)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(7.0));
        let games = cfg.known_games.clone();
        let game_name = |exe: &str| games.iter().find(|g| g.0.eq_ignore_ascii_case(exe)).map_or_else(|| exe.to_string(), |g| g.1.clone());
        let row = if kbm { &mut cfg.kbm_row } else { &mut cfg.pad_row };
        // One block of the popup: a small heading over an inset panel.
        fn block(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
            ui.add_space(10.0);
            ui.label(rt(title.to_uppercase()).size(10.5).family(semibold()).color(pal().faint));
            ui.add_space(3.0);
            egui::Frame::none().fill(pal().inset).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::symmetric(12.0, 10.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                add(ui);
            });
        }
        // A setting: its name and a line about it on the left, the control on the right.
        fn setting(ui: &mut egui::Ui, name: &str, about: &str, control: impl FnOnce(&mut egui::Ui)) {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(rt(name).color(pal().text));
                    ui.label(rt(about).size(11.5).color(pal().faint));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
            });
        }
        let menu = egui::menu::menu_custom_button(ui, button, |ui| {
            ui.set_width(380.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space(4.0);
            ui.label(rt(if kbm { "Keyboard & mouse sets" } else { "Controller sets" }).size(15.0).family(semibold()).color(pal().text));
            ui.label(rt(tf!("These only affect the {what}'s row.")).size(11.5).color(pal().muted));

            block(ui, "Keys", |ui| {
                setting(ui, "Next set", "On to the next set, then back to the first", |ui| Self::hotkey_chip(ui, egui::Id::new(("row-cycle", kbm)), &mut row.cycle));
                ui.separator();
                setting(ui, "Pause rebinds", "Stops this row's rebinds; press again to resume", |ui| Self::hotkey_chip(ui, egui::Id::new(("row-pause", kbm)), &mut row.pause));
            });

            block(ui, "When I tab out", |ui| {
                setting(ui, "Let go of everything", "Held keys, toggles and turbo are released", |ui| {
                    toggle(ui, &mut row.release_on_tab_out);
                });
                ui.separator();
                setting(ui, "Back to the first set", "Unless the app in front has its own set", |ui| {
                    toggle(ui, &mut row.first_on_tab_out);
                });
            });

            block(ui, "Games with their own set", |ui| {
                if row.games.is_empty() {
                    ui.label(rt("A game's set comes on while it is in front. When you leave or close the game, the set you were on comes back.").size(11.5).color(pal().faint));
                }
                let mut drop = None;
                for (i, g) in row.games.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(rt(game_name(&g.exe)).color(pal().text)).on_hover_text(tx(&g.exe));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(rt("×").size(15.0).color(pal().muted)).frame(false)).on_hover_text(tx("Remove this game")).clicked() {
                                drop = Some(i);
                            }
                            g.set = g.set.min(shown as u8 - 1);
                            ui.menu_button(rt(format!("{}  ▼", set_name(g.set as usize, &self.edit))).color(pal().text), |ui| {
                                for s in 0..shown {
                                    if ui.button(tx(set_name(s, &self.edit))).clicked() {
                                        g.set = s as u8;
                                        ui.close_menu();
                                    }
                                }
                            });
                        });
                    });
                }
                if let Some(i) = drop {
                    row.games.remove(i);
                }
                let current = if kbm { self.kbm_set } else { self.edit_set } as u8;
                ui.menu_button(rt("+ Add a game").color(pal().accent), |ui| {
                    ui.set_min_width(240.0);
                    let new: Vec<&(String, String)> = games.iter().filter(|k| !row.games.iter().any(|g| g.exe.eq_ignore_ascii_case(&k.0))).collect();
                    if new.is_empty() {
                        ui.label(rt(if games.is_empty() { "No games seen yet. Open a game once (from Steam, Epic, Ubisoft, EA, Riot, Xbox…) and it will be listed here." } else { "Every game Padloom has seen is already listed." }).color(pal().faint));
                    }
                    for (exe, name) in new {
                        if ui.button(tx(name)).on_hover_text(tf!("{exe} · uses {}", set_name(current as usize, &self.edit))).clicked() {
                            row.games.push(GameSet { exe: exe.clone(), set: current });
                            ui.close_menu();
                        }
                    }
                });
            });
            ui.add_space(4.0);
        });
        // The cog itself, drawn over the empty button.
        let r = &menu.response;
        let c = r.rect.center();
        let col = if r.hovered() { pal().text } else { pal().muted };
        for k in 0..8 {
            let a = k as f32 * std::f32::consts::TAU / 8.0;
            let d = vec2(a.cos(), a.sin());
            ui.painter().line_segment([c + d * 5.0, c + d * 8.0], Stroke::new(2.6_f32, col));
        }
        ui.painter().circle_stroke(c, 5.0, Stroke::new(2.0_f32, col));
        menu.response.on_hover_text(tf!("Options for the {what}'s sets"));
        if self.shared.paused[which].load(std::sync::atomic::Ordering::Relaxed) {
            let chip = egui::Button::new(rt("Paused").color(pal().danger)).min_size(vec2(0.0, CTL_H)).fill(pal().inset).stroke(Stroke::new(1.0_f32, pal().danger)).rounding(Rounding::same(7.0));
            if ui.add(chip).on_hover_text(tx("This row's rebinds are paused by the pause key. Click, or press the key again, to carry on.")).clicked() {
                self.shared.paused[which].store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    pub(super) fn kbm_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let mut changed = false;
        let sel_id = egui::Id::new("kbm-selected");
        let add_id = egui::Id::new("kbm-add");
        // Watch the keyboard and mouse so the picture lights up, and keep it moving.
        crate::kbm::observe();
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        let kind = cfg.last_kind;
        egui::CentralPanel::default().frame(page_frame()).show(ctx, |ui| {
            self.header(ui, "Keyboard & mouse", cfg);
            page_scroll(ui, |ui| {
                // Sets, same as on the Controller page: click to switch.
                let shown = self.edit.shown_kbm_sets();
                let live_set = self.shared.status().kbm_set;
                self.kbm_set = self.kbm_set.min(shown - 1);
                let mut remove_last = false;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for i in 0..shown {
                        let sel = self.kbm_set == i;
                        let rename_id = egui::Id::new("kbm-set-rename");
                        if ui.data(|d| d.get_temp::<usize>(rename_id)) == Some(i) {
                            // Renaming in place: Enter or clicking away saves.
                            let r = ui.add(egui::TextEdit::singleline(&mut self.edit.sets[i].kbm_name).hint_text(tf!("Configuration {}", i + 1)).desired_width(130.0));
                            changed |= r.changed();
                            if !r.has_focus() && ui.data(|d| d.get_temp::<bool>(rename_id.with("focused")).unwrap_or(false)) {
                                ui.data_mut(|d| {
                                    d.remove::<usize>(rename_id);
                                    d.remove::<bool>(rename_id.with("focused"));
                                });
                            } else if !r.has_focus() {
                                r.request_focus();
                                ui.data_mut(|d| d.insert_temp(rename_id.with("focused"), true));
                            }
                            continue;
                        }
                        let s = &self.edit.sets[i];
                        let label = crate::model::set_title(&s.kbm_name, i);
                        let col = if sel { pal().text } else if s.keys.is_empty() && s.key_pad.is_empty() { pal().faint } else { pal().muted };
                        let btn = egui::Button::new(rt(label).family(semibold()).color(col))
                            .min_size(vec2(32.0, CTL_H))
                            .fill(if sel { pal().accent_dim } else { Color32::TRANSPARENT })
                            .stroke(Stroke::new(1.0_f32, if sel { pal().accent } else { pal().border }))
                            .rounding(Rounding::same(7.0));
                        let r = ui.add(btn);
                        if live_set == i {
                            ui.painter().circle_filled(r.rect.right_top() + vec2(-5.0, 5.0), 3.5, pal().teal);
                        }
                        let r = r.on_hover_text(tx("Switch the keyboard and mouse to this configuration. These are the keyboard and mouse's own: the controller has its own row. Double-click or right-click to rename it."));
                        if r.double_clicked() {
                            ui.data_mut(|d| d.insert_temp(rename_id, i));
                        }
                        r.context_menu(|ui| {
                            if ui.button(tx("Rename")).clicked() {
                                ui.data_mut(|d| d.insert_temp(rename_id, i));
                                ui.close_menu();
                            }
                            if i + 1 == shown && shown > 1 {
                                if ui.button(rt("Remove").color(pal().danger)).on_hover_text(tx("Deletes this set and the keys bound in it")).clicked() {
                                    remove_last = true;
                                    ui.close_menu();
                                }
                            } else {
                                ui.label(rt(if shown > 1 { "Only the last one can be removed" } else { "The first one always stays" }).color(pal().faint));
                            }
                        });
                        if r.clicked() {
                            self.kbm_set = i;
                            self.shared.switch_kbm_set.store(i as u8, std::sync::atomic::Ordering::Release);
                        }
                    }
                    if remove_last {
                        self.edit.remove_last_kbm_set();
                        self.kbm_set = self.kbm_set.min(shown.saturating_sub(2));
                        self.shared.switch_kbm_set.store(self.kbm_set as u8, std::sync::atomic::Ordering::Release);
                        changed = true;
                    }
                    changed |= self.add_set_button(ui, true);
                    self.row_gear(ui, cfg, true);
                });
                ui.add_space(6.0);
                ui.label(rt("Bound keys are hidden from games and do what you set instead. Nothing is rebound while Padloom is in front, so you can always type and click here.").size(12.0).color(pal().muted));
                if crate::kbm::GAME_ADMIN.load(std::sync::atomic::Ordering::Relaxed) {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(rt("Your game runs as administrator, so Windows blocks keyboard and mouse rebinds in it. Close Padloom and open it with Run as administrator.").size(12.0).color(pal().danger)).wrap());
                }
                ui.add_space(10.0);

                let set = &mut self.edit.sets[self.kbm_set];
                let mut selected: Option<u16> = ui.data(|d| d.get_temp(sel_id));
                // For pictures of the page: PADLOOM_SNAPSHOT_KEY=41 has that key chosen (hex code).
                if selected.is_none() && self.snapshot.is_some() {
                    selected = std::env::var("PADLOOM_SNAPSHOT_KEY").ok().and_then(|k| u16::from_str_radix(&k, 16).ok());
                }
                if let Some(vk) = self.cap.take(add_id).filter(|v| *v != 0) {
                    selected = Some(vk);
                }

                // The live keyboard and mouse.
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Keyboard and mouse");
                    ui.label(rt("Keys light up as you press them, and the wheel lights at the top or bottom as you scroll. Click a key or mouse button to choose what it does. Outlined keys already do something in this set.").size(12.0).color(pal().muted));
                    // Which keyboard this is, which picture stands for it, and how it is shown.
                    crate::keyboards::start();
                    crate::keyboards::set_choice(&cfg.keyboard_pic);
                    use crate::keyboards::KeyboardLook as Look;
                    // Sizes are for Padloom's own drawing; a real keyboard's picture has the size it has.
                    let sizes = cfg.keyboard_look == Look::Standard || crate::keyboards::shown().is_none();
                    let roomy = ui.available_width() >= 780.0;
                    let size_picker = |ui: &mut egui::Ui, view: &mut KbmSize| {
                        segmented(ui, view, &[(KbmSize::Small, "Small"), (KbmSize::Gaming, "Gaming"), (KbmSize::Full, "Compact"), (KbmSize::Complete, "Full size")]);
                    };
                    ui.horizontal(|ui| {
                        let chosen = crate::keyboards::pic(&cfg.keyboard_pic);
                        let text = match (chosen, crate::keyboards::detected()) {
                            (Some(pic), _) => tf!("Showing the {}.", pic.name),
                            (None, Some((name, _, true))) => tf!("Showing your {name}."),
                            (None, Some((name, _, false))) => tf!("{name} is connected. Padloom has no picture of it, so pick the closest one."),
                            (None, None) => "No keyboard found yet. Pick yours to see it here.".to_string(),
                        };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if sizes && roomy {
                                size_picker(ui, &mut cfg.kbm_view);
                            }
                            segmented(ui, &mut cfg.keyboard_look, &[(Look::Standard, "Standard"), (Look::Basic, "Basic"), (Look::Realistic, "Realistic")]);
                            let label = chosen.map_or("Automatic", |p| p.name);
                            egui::ComboBox::from_id_salt("keyboard-pic").width(230.0).height(320.0).selected_text(tx(label)).show_ui(ui, |ui| {
                                if ui.selectable_label(chosen.is_none(), tx("Automatic")).clicked() {
                                    cfg.keyboard_pic.clear();
                                }
                                for pic in crate::keyboards::PICS {
                                    if ui.selectable_label(cfg.keyboard_pic == pic.slug, tx(pic.name)).clicked() {
                                        cfg.keyboard_pic = pic.slug.to_string();
                                    }
                                }
                            });
                            // Only worth offering when Padloom didn't work the keyboard out itself.
                            if chosen.is_some() || !matches!(crate::keyboards::detected(), Some((_, _, true))) {
                                report_link(ui, crate::report::Kind::Keyboard);
                            }
                            ui.add(egui::Label::new(rt(text).size(12.0).color(pal().muted)).truncate());
                        });
                        crate::keyboards::set_look(cfg.keyboard_look);
                        crate::mice::set_look(cfg.keyboard_look);
                        crate::keyboards::set_choice(&cfg.keyboard_pic);
                    });
                    // In a narrow window the sizes get a row of their own.
                    if sizes && !roomy {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| size_picker(ui, &mut cfg.kbm_view));
                    }
                    ui.add_space(6.0);
                    let w = ui.available_width();
                    let h = (w / kbm_overlay::aspect_page(cfg.kbm_view)).clamp(150.0, 360.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
                    let bound = |vk: u16| summary(set, vk, kind).is_some();
                    let pick = kbm_overlay::Pick { selected, bound: &bound, accent: pal().accent };
                    if let Some(vk) = kbm_overlay::paint_pick(ui, rect, cfg.kbm_view, crate::kbm::pressed, pal().glow, &pick) {
                        selected = Some(vk);
                    }
                });
                ui.add_space(10.0);

                ui.columns(2, |cols| {
                    // The mouse inputs, with what each does.
                    let ui = &mut cols[0];
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        section_title(ui, "Mouse inputs");
                        let mouse = match crate::mice::detected() {
                            Some((name, true)) => tf!("Showing your {name}."),
                            Some((name, false)) => tf!("{name} is connected. Its shape isn't known yet, so the standard mouse is shown."),
                            None => "No Logitech or Razer mouse found, so the standard mouse is shown.".to_string(),
                        };
                        ui.add(egui::Label::new(rt(mouse).size(12.0).color(pal().muted)).wrap());
                        if !matches!(crate::mice::detected(), Some((_, true))) {
                            report_link(ui, crate::report::Kind::Mouse);
                        }
                        ui.add_space(6.0);
                        let mut remove = None;
                        for vk in MOUSE_INPUTS {
                            let on = selected == Some(vk);
                            let what = summary(set, vk, kind);
                            let held = crate::kbm::pressed(vk);
                            ui.horizontal(|ui| {
                                let text = match &what {
                                    Some(s) => format!("{}   →   {}", keys::name(vk), s),
                                    None => keys::name(vk),
                                };
                                let col = if on || held { pal().text } else if what.is_some() { pal().muted } else { pal().faint };
                                let btn = egui::Button::new(rt(text).color(col))
                                    .min_size(vec2(ui.available_width() - 46.0, 28.0))
                                    .fill(if on { pal().accent_dim } else { Color32::TRANSPARENT })
                                    .stroke(Stroke::new(1.0_f32, if held { pal().glow } else if on { pal().accent } else { pal().border }))
                                    .rounding(Rounding::same(7.0));
                                if ui.add(btn).clicked() {
                                    selected = Some(vk);
                                }
                                if what.is_some() && ui.add(egui::Button::new(rt("×").size(16.0)).min_size(vec2(28.0, CTL_H))).on_hover_text(tx("Clear this bind")).clicked() {
                                    remove = Some(vk);
                                }
                            });
                        }
                        if let Some(vk) = remove {
                            set.keys.remove(&vk);
                            set.key_pad.remove(&vk);
                            changed = true;
                        }
                        ui.add_space(8.0);
                        // For keys that aren't on the picture (media keys, F13 and up).
                        if self.cap.is_capturing(add_id) {
                            let dots = ".".repeat(1 + (ui.input(|i| i.time) * 3.0) as usize % 3);
                            ui.add(egui::Button::new(rt(tf!("Press a key or click{dots}")).color(pal().teal)).min_size(vec2(180.0, CTL_H)).fill(pal().capture).stroke(Stroke::new(1.5_f32, pal().teal)));
                        } else if ui.add(egui::Button::new(tx("Find a key by pressing it")).min_size(vec2(180.0, CTL_H))).on_hover_text(tx("Click, then press the key or mouse button, including ones not on the picture")).clicked() {
                            self.cap.start(add_id);
                        }
                    });

                    // What the chosen input does.
                    let ui = &mut cols[1];
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let Some(vk) = selected else {
                            ui.label(rt("Click a key or mouse button on the picture to choose what it does.").color(pal().muted));
                            return;
                        };
                        ui.label(rt(keys::name(vk)).size(20.0).family(super::theme::display()));
                        ui.add_space(4.0);
                        let mut tab = match set.keys.get(&vk) {
                            _ if set.key_pad.contains_key(&vk) => Tab::Pad,
                            Some(b) if b.adv.on => Tab::Advanced,
                            _ => Tab::Basic,
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(rt("Does").color(pal().muted));
                            if segmented(ui, &mut tab, &[(Tab::Basic, "Keys and actions"), (Tab::Pad, "Controller button"), (Tab::Advanced, "Advanced")]) {
                                if tab == Tab::Pad {
                                    set.key_pad.insert(vk, PadTarget::Button(Btn::A));
                                } else {
                                    set.key_pad.remove(&vk);
                                    let bind = set.keys.entry(vk).or_default();
                                    bind.set_advanced(tab == Tab::Advanced);
                                    if *bind == Binding::default() {
                                        set.keys.remove(&vk);
                                    }
                                }
                                changed = true;
                            }
                        });
                        ui.add_space(6.0);
                        if let Some(target) = set.key_pad.get_mut(&vk) {
                            let name = target.label(kind);
                            egui::ComboBox::from_id_salt(("kbm-pad", vk)).width(200.0).selected_text(tx(name.clone())).show_ui(ui, |ui| {
                                for t in PadTarget::all() {
                                    if ui.selectable_label(*target == t, tx(t.label(kind))).clicked() && *target != t {
                                        *target = t;
                                        changed = true;
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(rt(tf!("Pressing this key presses {name}. It does whatever {name} is set to do in this set on the Controller page (its actions, hold, toggle and turbo). If {name} has nothing set, it is pressed on the virtual controller, when that is turned on in Settings.")).size(12.0).color(pal().muted)).wrap());
                        } else {
                            let mut bind = set.keys.get(&vk).cloned().unwrap_or_default();
                            if !bind.adv.on || bind.adv.steps.is_empty() {
                                ui.label(rt("With no action and Turbo on, the key repeats itself while held.").size(12.0).color(pal().faint));
                                ui.add_space(6.0);
                            }
                            let id = egui::Id::new(("kbm-bind", vk));
                            if if bind.adv.on { super::steps_editor::steps_editor(ui, &mut self.cap, &mut bind, id.with("steps")) } else { editor::basic_editor(ui, &mut self.cap, &mut bind, id) } {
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

/// "Not recognised? Report it": opens a filled-in, private report on padloom.app.
pub fn report_link(ui: &mut egui::Ui, kind: crate::report::Kind) {
    let text = RichText::new("Not recognised? Report it").size(12.0).color(pal().accent);
    let tip = "Opens a private report on padloom.app in your browser, already filled in with what your devices say they are. You only type what the device is, then press Send.";
    if ui.add(egui::Label::new(text).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
        crate::report::open(kind);
    }
}
