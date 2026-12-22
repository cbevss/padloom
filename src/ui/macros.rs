//! Macros tab: a library of named macros with a step builder, live recorder and test playback.

use super::editor::step_fields;
use super::theme::*;
use super::App;
use crate::model::*;
use crate::recorder::{self, Recorder};
use crate::{output, storage};
use eframe::egui::{self, Color32, RichText, Rounding, Stroke, vec2};
use std::time::{Duration, Instant};

const TEST_DELAY: Duration = Duration::from_secs(3);

fn kind_color(step: &MacroStep) -> Color32 {
    match step {
        MacroStep::Tap { .. } | MacroStep::Down { .. } | MacroStep::Up { .. } => pal().accent,
        MacroStep::Wheel { .. } | MacroStep::Move { .. } => pal().teal,
        MacroStep::Wait { .. } => pal().face_y,
        MacroStep::Text { .. } => pal().step_text,
        MacroStep::RepeatStart { .. } | MacroStep::RepeatEnd => pal().step_repeat,
        MacroStep::Note { .. } => pal().muted,
    }
}

fn fmt_duration(ms: u64) -> String {
    if ms < 1000 { format!("{ms} ms") } else { format!("{:.2} s", ms as f64 / 1000.0) }
}

fn unique_macro_name(lib: &[MacroDef], base: &str, skip: Option<usize>) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "Macro" } else { base };
    let taken = |n: &str| lib.iter().enumerate().any(|(i, m)| Some(i) != skip && m.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_default()
}

pub struct MacroUi {
    pub selected: usize,
    pub recorder: Option<Recorder>,
    pub test_at: Option<(Instant, MacroDef)>,
    pub name_edit: Option<(usize, String)>,
    pub dirty: Option<Instant>,
    pub trigger_mode: Option<TriggerKind>,
    /// Percent for "Scale waits".
    pub scale_pct: u32,
    /// Text box for pasting a macro copied as text.
    pub paste: Option<String>,
}

impl Default for MacroUi {
    fn default() -> Self {
        Self { selected: 0, recorder: None, test_at: None, name_edit: None, dirty: None, trigger_mode: None, scale_pct: 90, paste: None }
    }
}

impl App {
    fn macro_lib(&self) -> Vec<MacroDef> {
        self.shared.macros.lock().map(|m| m.clone()).unwrap_or_default()
    }

    fn store_macros(&mut self, lib: Vec<MacroDef>) {
        if let Ok(mut m) = self.shared.macros.lock() {
            *m = lib;
        }
        self.mac.dirty = Some(Instant::now());
    }

    pub(super) fn flush_macros(&mut self, force: bool) {
        if let Some(t) = self.mac.dirty {
            if force || t.elapsed() > Duration::from_millis(600) {
                self.mac.dirty = None;
                if let Err(e) = storage::save_macros(&self.macro_lib()) {
                    self.notify(format!("Could not save macros: {e}"), true);
                }
            }
        }
    }

    /// Points every binding that used `old` at `new`, in all profiles.
    fn rename_macro_refs(&mut self, old: &str, new: &str) {
        fn fix(actions: &mut [Action], old: &str, new: &str) -> bool {
            let mut hit = false;
            for a in actions {
                if let Action::MacroRef { name } = a {
                    if name == old {
                        *name = new.to_string();
                        hit = true;
                    }
                }
            }
            hit
        }
        fn fix_binding(b: &mut Binding, old: &str, new: &str) -> bool {
            fix(&mut b.actions, old, new) | fix(&mut b.hold_actions, old, new)
        }
        let all: Vec<Profile> = self.shared.profiles.lock().map(|m| m.values().map(|p| (**p).clone()).collect()).unwrap_or_default();
        for mut p in all {
            if p.name == self.edit.name {
                p = self.edit.clone();
            }
            let mut hit = false;
            for set in &mut p.sets {
                for b in set.buttons.values_mut() {
                    hit |= fix_binding(b, old, new);
                }
                for t in &mut set.triggers {
                    hit |= fix_binding(&mut t.binding, old, new);
                    hit |= fix_binding(&mut t.full_binding, old, new);
                }
                for s in &mut set.sticks {
                    for b in [&mut s.up, &mut s.down, &mut s.left, &mut s.right] {
                        hit |= fix_binding(b, old, new);
                    }
                }
            }
            if hit {
                let _ = storage::save_profile(&p);
                if p.name == self.edit.name {
                    self.edit = p.clone();
                }
                self.shared.put_profile(p);
            }
        }
    }

    fn macro_usage(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let uses = |b: &Binding| b.actions.iter().chain(&b.hold_actions).any(|a| matches!(a, Action::MacroRef { name: n } if n == name));
        for (si, set) in self.edit.sets.iter().enumerate() {
            for (b, bind) in &set.buttons {
                if uses(bind) {
                    out.push(format!("{} (set {})", self.kind.label(*b), si + 1));
                }
            }
            for (i, t) in set.triggers.iter().enumerate() {
                if uses(&t.binding) || uses(&t.full_binding) {
                    let side = if i == 0 { Side::Left } else { Side::Right };
                    out.push(format!("{} (set {})", self.kind.trigger_label(side), si + 1));
                }
            }
            for (i, s) in set.sticks.iter().enumerate() {
                if [&s.up, &s.down, &s.left, &s.right].into_iter().any(uses) {
                    out.push(format!("{} stick (set {})", if i == 0 { "Left" } else { "Right" }, si + 1));
                }
            }
        }
        out
    }

    pub(super) fn macros_tick(&mut self) {
        if let Some((at, m)) = &self.mac.test_at {
            if at.elapsed() >= TEST_DELAY {
                let m = m.clone();
                std::thread::spawn(move || output::play_def(&m));
                self.mac.test_at = None;
            }
        }
    }

    pub(super) fn macros_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let mut lib = self.macro_lib();
        let before = lib.clone();
        if self.mac.selected >= lib.len() {
            self.mac.selected = lib.len().saturating_sub(1);
        }

        egui::SidePanel::left("macro_list").exact_width(250.0).resizable(false).frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin { left: 26.0, right: 8.0, top: 20.0, bottom: 20.0 })).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Macros");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(primary_button("+ New")).clicked() {
                        let name = unique_macro_name(&lib, "New macro", None);
                        lib.push(MacroDef { name, ..Default::default() });
                        self.mac.selected = lib.len() - 1;
                    }
                    if ui.add(ghost_button("Paste")).on_hover_text("Add a macro someone shared with Copy as text").clicked() {
                        self.mac.paste = if self.mac.paste.is_some() { None } else { Some(String::new()) };
                    }
                });
            });
            egui::menu::menu_custom_button(ui, ghost_button("Limits"), |ui| macro_limits(ui, cfg)).response.on_hover_text("How long a repeating macro may run");
            if let Some(buf) = &mut self.mac.paste {
                ui.add_space(6.0);
                ui.add(egui::TextEdit::multiline(buf).hint_text("Press Ctrl+V to paste the macro text here").desired_rows(4).desired_width(f32::INFINITY));
                let parsed = serde_json::from_str::<MacroDef>(buf.trim());
                let mut added = false;
                ui.horizontal(|ui| {
                    if ui.add_enabled(parsed.is_ok(), primary_button("Add macro")).clicked() {
                        if let Ok(mut m) = parsed {
                            m.name = unique_macro_name(&lib, &m.name, None);
                            m.hotkey = None;
                            m.steps.truncate(1000);
                            lib.push(m);
                            added = true;
                        }
                    } else if !buf.trim().is_empty() {
                        ui.label(RichText::new("That isn't a Padloom macro").size(12.0).color(pal().danger));
                    }
                });
                if added {
                    self.mac.selected = lib.len() - 1;
                    self.mac.name_edit = None;
                    self.mac.paste = None;
                }
            }
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if lib.is_empty() {
                    ui.label(RichText::new("No macros yet.").color(pal().faint));
                }
                for (i, m) in lib.iter().enumerate() {
                    let sel = i == self.mac.selected;
                    let resp = egui::Frame::none()
                        .fill(if sel { pal().card_hi } else { pal().card })
                        .stroke(Stroke::new(1.0_f32, if sel { pal().accent } else { pal().border }))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(RichText::new(&m.name).family(semibold())).truncate());
                            let rep = if m.repeat > 1 { format!(" · ×{}", m.repeat) } else { String::new() };
                            ui.label(RichText::new(format!("{} steps · {}{rep}", m.steps.len(), fmt_duration(m.duration_ms()))).size(12.0).color(pal().muted));
                        })
                        .response
                        .interact(egui::Sense::click());
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.mac.selected = i;
                        self.mac.name_edit = None;
                    }
                    ui.add_space(6.0);
                }
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin { left: 12.0, right: 26.0, top: 20.0, bottom: 20.0 })).show(ctx, |ui| {
            self.header(ui, "", cfg);
            if lib.is_empty() {
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.add_space(30.0);
                        ui.label(RichText::new("Build your first macro").size(18.0).family(semibold()));
                        ui.label(RichText::new("Chain key presses, clicks, scrolls, waits and text, or record them live. Then bind the macro to any button.").color(pal().muted));
                        ui.add_space(10.0);
                        if ui.add(primary_button("Create a macro")).clicked() {
                            lib.push(MacroDef::default());
                            self.mac.selected = 0;
                        }
                        ui.add_space(30.0);
                    });
                });
                return;
            }
            let sel = self.mac.selected;
            let mut delete = false;
            let mut duplicate = false;
            let mut copied = false;
            let mut rename: Option<(String, String)> = None;

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // Header: name, repeat, record / test.
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // In a narrow window the name gets the row to itself and the buttons go under it.
                    let narrow = ui.available_width() < 560.0;
                    let head = |ui: &mut egui::Ui| {
                        let current = lib[sel].name.clone();
                        let buf = match &mut self.mac.name_edit {
                            Some((i, b)) if *i == sel => b,
                            slot => {
                                *slot = Some((sel, current.clone()));
                                &mut slot.as_mut().unwrap().1
                            }
                        };
                        let r = ui.add(egui::TextEdit::singleline(buf).font(egui::FontId::new(18.0, semibold())).desired_width(if narrow { ui.available_width() } else { (ui.available_width() - 330.0).clamp(110.0, 300.0) }).frame(false));
                        if r.lost_focus() && buf.trim() != current {
                            let new = unique_macro_name(&lib, buf, Some(sel));
                            *buf = new.clone();
                            rename = Some((current, new));
                        }
                        ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("Delete").color(pal().danger)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(8.0)).min_size(vec2(0.0, CTL_H))).clicked() {
                                delete = true;
                            }
                            if ui.add(ghost_button("Duplicate")).clicked() {
                                duplicate = true;
                            }
                            if ui.add(ghost_button("Copy as text")).on_hover_text("Copies this macro so you can share it; others add it with Paste").clicked() {
                                let mut shared = lib[sel].clone();
                                shared.hotkey = None;
                                if let Ok(text) = serde_json::to_string_pretty(&shared) {
                                    ui.ctx().copy_text(text);
                                    copied = true;
                                }
                            }
                        }));
                    };
                    if narrow {
                        ui.vertical(head);
                    } else {
                        ui.horizontal(head);
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let recording = self.mac.recorder.is_some();
                        if recording {
                            let (secs, n) = self.mac.recorder.as_ref().map(|r| (r.started.elapsed().as_secs_f32(), r.event_count())).unwrap_or_default();
                            let b = egui::Button::new(RichText::new(format!("Stop recording  {secs:.1}s · {n} events")).color(Color32::WHITE).family(semibold())).fill(pal().danger).rounding(Rounding::same(8.0));
                            if ui.add(b).clicked() {
                                if let Some(r) = self.mac.recorder.take() {
                                    let steps = r.finish();
                                    let added = steps.len();
                                    lib[sel].steps.extend(steps);
                                    self.notify(format!("Recorded {added} steps"), false);
                                }
                            }
                            ctx.request_repaint();
                        } else if ui.add(primary_button("Record")).on_hover_text("Records keys and mouse buttons with their timing, in any app, until you click Stop").clicked() {
                            self.mac.recorder = Some(Recorder::start());
                        }
                        let testing = self.mac.test_at.as_ref().map(|(t, _)| TEST_DELAY.saturating_sub(t.elapsed()));
                        match testing {
                            Some(left) => {
                                ui.add_enabled(false, egui::Button::new(format!("Playing in {}…", left.as_secs() + 1)));
                                ctx.request_repaint();
                            }
                            None => {
                                if ui.add_enabled(!recording && !lib[sel].steps.is_empty(), egui::Button::new("Test")).on_hover_text("Plays the macro after 3 seconds, so you can switch to the target window").clicked() {
                                    self.mac.test_at = Some((Instant::now(), lib[sel].clone()));
                                }
                            }
                        }
                        if output::running() > 0 {
                            if ui.add(egui::Button::new(RichText::new("Stop all").color(pal().danger))).on_hover_text("Stops every macro that is playing and releases what they hold").clicked() {
                                output::cancel_all();
                            }
                            ctx.request_repaint_after(Duration::from_millis(250));
                        }
                        if ui.add_enabled(!recording, egui::Button::new("Simplify")).on_hover_text("Turn quick press-release pairs into taps and drop tiny waits").clicked() {
                            lib[sel].steps = recorder::simplify(&lib[sel].steps, 20);
                        }
                        let has_waits = lib[sel].steps.iter().any(|s| matches!(s, MacroStep::Wait { .. }));
                        if ui.add_enabled(!recording && has_waits, egui::Button::new("Scale waits")).on_hover_text("Multiplies every Wait step by the percentage next to it").clicked() {
                            let pct = self.mac.scale_pct.max(1) as u64;
                            for s in &mut lib[sel].steps {
                                if let MacroStep::Wait { ms } = s {
                                    *ms = ((*ms as u64 * pct + 50) / 100).clamp(1, 60_000) as u32;
                                }
                            }
                        }
                        ui.add(egui::DragValue::new(&mut self.mac.scale_pct).range(10..=500).suffix("%").speed(1.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::DragValue::new(&mut lib[sel].repeat).range(1..=100).prefix("× "));
                            ui.label(RichText::new("Repeat").color(pal().muted));
                        });
                    });
                });
                ui.add_space(12.0);
                self.trigger_card(ui, &mut lib[sel]);
                ui.add_space(12.0);

                // Steps.
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        section_title(ui, "Steps");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("Total ≈ {}", fmt_duration(lib[sel].duration_ms()))).size(12.0).color(pal().faint));
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        let palette: [(&str, MacroStep); 13] = [
                            ("+ Tap key", MacroStep::Tap { vk: 0x20 }),
                            ("+ Hold key", MacroStep::Down { vk: 0x10 }),
                            ("+ Release key", MacroStep::Up { vk: 0x10 }),
                            ("+ Click", MacroStep::Tap { vk: 0x01 }),
                            ("+ Mouse hold", MacroStep::Down { vk: 0x01 }),
                            ("+ Mouse release", MacroStep::Up { vk: 0x01 }),
                            ("+ Scroll", MacroStep::Wheel { dir: WheelDir::Down, notches: 1 }),
                            ("+ Move mouse", MacroStep::Move { dx: 50, dy: 0 }),
                            ("+ Wait", MacroStep::Wait { ms: 100 }),
                            ("+ Type text", MacroStep::Text { text: String::new() }),
                            ("+ Repeat start", MacroStep::RepeatStart { times: 2 }),
                            ("+ Repeat end", MacroStep::RepeatEnd),
                            ("+ Note", MacroStep::Note { text: String::new() }),
                        ];
                        for (label, step) in palette {
                            let b = egui::Button::new(RichText::new(label).size(13.0).color(kind_color(&step))).fill(pal().card_hi).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(14.0));
                            if ui.add(b).clicked() {
                                lib[sel].steps.push(step);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    timeline_view(ui, &lib[sel].steps);
                    if lib[sel].steps.is_empty() {
                        ui.label(RichText::new("Add steps from the bar above, or press Record and do it yourself.").color(pal().faint));
                    }
                    let mut remove = None;
                    let mut copy = None;
                    let mut moved: Option<(usize, usize)> = None;
                    let n = lib[sel].steps.len();
                    for i in 0..n {
                        let sid = egui::Id::new(("mstep", sel, i));
                        let row = egui::Frame::none().fill(pal().row).rounding(Rounding::same(9.0)).inner_margin(egui::Margin::symmetric(8.0, 6.0)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.dnd_drag_source(sid.with("drag"), i, |ui| {
                                    ui.label(RichText::new("≡").size(16.0).color(pal().faint));
                                })
                                .response
                                .on_hover_text("Drag to reorder")
                                .on_hover_cursor(egui::CursorIcon::Grab);
                                ui.label(RichText::new(format!("{:>2}", i + 1)).monospace().size(12.0).color(pal().faint));
                                let step = &mut lib[sel].steps[i];
                                let (rect, _) = ui.allocate_exact_size(vec2(4.0, 22.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, Rounding::same(2.0), kind_color(step));
                                step_fields(ui, &mut self.cap, step, sid);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.add(egui::Button::new(RichText::new("×").color(pal().muted)).frame(false)).on_hover_text("Remove").clicked() {
                                        remove = Some(i);
                                    }
                                    if ui.add(egui::Button::new(RichText::new("Copy").size(12.0).color(pal().muted)).frame(false)).on_hover_text("Duplicate step").clicked() {
                                        copy = Some(i);
                                    }
                                });
                            });
                        });
                        let resp = row.response;
                        if let Some(from) = resp.dnd_hover_payload::<usize>() {
                            if *from != i {
                                let y = if *from < i { resp.rect.bottom() + 2.0 } else { resp.rect.top() - 2.0 };
                                ui.painter().hline(resp.rect.x_range(), y, Stroke::new(2.0_f32, pal().accent));
                            }
                        }
                        if let Some(from) = resp.dnd_release_payload::<usize>() {
                            moved = Some((*from, i));
                        }
                        ui.add_space(3.0);
                    }
                    let steps = &mut lib[sel].steps;
                    if let Some((from, to)) = moved {
                        if from < steps.len() && to < steps.len() && from != to {
                            let s = steps.remove(from);
                            steps.insert(to, s);
                        }
                    }
                    if let Some(i) = copy {
                        let s = steps[i].clone();
                        steps.insert(i + 1, s);
                    }
                    if let Some(i) = remove {
                        steps.remove(i);
                    }
                    if steps.iter().any(|s| matches!(s, MacroStep::Down { .. })) {
                        let held: Vec<u16> = {
                            let mut h = Vec::new();
                            for s in steps.iter() {
                                match s {
                                    MacroStep::Down { vk } => h.push(*vk),
                                    MacroStep::Up { vk } => h.retain(|x| x != vk),
                                    _ => {}
                                }
                            }
                            h
                        };
                        if !held.is_empty() {
                            let names: Vec<String> = held.iter().map(|v| crate::keys::name(*v)).collect();
                            ui.label(RichText::new(format!("{} stays held until the macro ends, then Padloom releases it.", names.join(", "))).size(12.0).color(pal().faint));
                        }
                    }
                });
                ui.add_space(12.0);

                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    section_title(ui, "Use it");
                    ui.label(RichText::new("In the Controller tab, pick a button, then Add action → Saved macro.").color(pal().muted));
                    let used = self.macro_usage(&lib[sel].name);
                    if used.is_empty() {
                        ui.label(RichText::new(format!("Not bound in {} yet.", self.edit.name)).size(12.0).color(pal().faint));
                    } else {
                        ui.label(RichText::new(format!("Bound in {}: {}", self.edit.name, used.join(", "))).size(12.0).color(pal().teal));
                    }
                });
            });

            if let Some((old, new)) = rename {
                lib[sel].name = new.clone();
                self.rename_macro_refs(&old, &new);
            }
            if copied {
                self.notify(format!("Copied {} as text", lib[sel].name), false);
            }
            if duplicate {
                let mut m = lib[sel].clone();
                m.name = unique_macro_name(&lib, &format!("{} copy", m.name), None);
                lib.insert(sel + 1, m);
                self.mac.selected = sel + 1;
                self.mac.name_edit = None;
            }
            if delete {
                lib.remove(sel);
                self.mac.selected = sel.saturating_sub(1);
                self.mac.name_edit = None;
            }
        });

        if lib != before {
            self.store_macros(lib);
        }
    }
}

/// Where a saved macro is triggered from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TriggerKind {
    Controller,
    Keyboard,
}

impl App {
    /// Controller buttons in the profile being edited that play `name`, as (set index, element).
    fn macro_uses(&self, name: &str) -> Vec<(usize, Element)> {
        let mut out = Vec::new();
        let plays = |b: &Binding| b.actions.iter().chain(&b.hold_actions).any(|a| matches!(a, Action::MacroRef { name: n } if n == name));
        for (si, set) in self.edit.sets.iter().enumerate() {
            for (btn, b) in &set.buttons {
                if plays(b) {
                    out.push((si, Element::Button(*btn)));
                }
            }
            for side in [Side::Left, Side::Right] {
                if plays(&set.triggers[side.idx()].binding) {
                    out.push((si, Element::Trigger(side)));
                }
            }
        }
        out
    }

    fn trigger_card(&mut self, ui: &mut egui::Ui, m: &mut MacroDef) {
        let uses = self.macro_uses(&m.name);
        let mut mode = self.mac.trigger_mode.unwrap_or(if m.hotkey.is_some() && uses.is_empty() { TriggerKind::Keyboard } else { TriggerKind::Controller });
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Trigger");
            if segmented(ui, &mut mode, &[(TriggerKind::Controller, "Controller button"), (TriggerKind::Keyboard, "Keyboard or mouse")]) {
                self.mac.trigger_mode = Some(mode);
            }
            ui.add_space(4.0);
            match mode {
                TriggerKind::Controller => {
                    ui.label(RichText::new(format!("Plays when you press the button in the {} profile. Picking a button replaces what it does now.", self.edit.name)).size(12.0).color(pal().muted));
                    let kind = self.kind;
                    let set_name = |i: usize, s: &Set| if s.name.trim().is_empty() { format!("Set {}", i + 1) } else { s.name.clone() };
                    let mut remove: Option<(usize, Element)> = None;
                    for (si, e) in &uses {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(e.label(kind)).family(semibold()));
                            ui.label(RichText::new(set_name(*si, &self.edit.sets[*si])).size(12.0).color(pal().faint));
                            if ui.add(egui::Button::new(RichText::new("Remove").size(12.0).color(pal().danger)).frame(false)).clicked() {
                                remove = Some((*si, *e));
                            }
                        });
                    }
                    let mut pick: Option<Element> = None;
                    ui.horizontal(|ui| {
                        let cur = self.edit_set.min(self.edit.sets.len() - 1);
                        egui::ComboBox::from_id_salt(("macro-trigger", &m.name)).width(220.0).selected_text(if uses.is_empty() { "Choose a button…".to_string() } else { "Add another button…".to_string() }).show_ui(ui, |ui| {
                            let mut elems: Vec<Element> = Btn::ALL.iter().filter(|b| **b != Btn::Touchpad || kind.has_touchpad()).map(|b| Element::Button(*b)).collect();
                            elems.push(Element::Trigger(Side::Left));
                            elems.push(Element::Trigger(Side::Right));
                            for e in elems {
                                if ui.selectable_label(false, e.label(kind)).clicked() {
                                    pick = Some(e);
                                }
                            }
                        });
                        ui.label(RichText::new(format!("in {}", set_name(cur, &self.edit.sets[cur]))).color(pal().muted));
                    });
                    let mut changed = false;
                    if let Some((si, e)) = remove {
                        let b = binding_mut(&mut self.edit.sets[si], e);
                        b.actions.retain(|a| !matches!(a, Action::MacroRef { name: n } if *n == m.name));
                        b.hold_actions.retain(|a| !matches!(a, Action::MacroRef { name: n } if *n == m.name));
                        changed = true;
                    }
                    if let Some(e) = pick {
                        let si = self.edit_set.min(self.edit.sets.len() - 1);
                        let b = binding_mut(&mut self.edit.sets[si], e);
                        *b = Binding { actions: vec![Action::MacroRef { name: m.name.clone() }], ..Default::default() };
                        changed = true;
                    }
                    if changed {
                        self.commit_profile();
                    }
                }
                TriggerKind::Keyboard => {
                    ui.label(RichText::new("Plays when you press this key, in any app, while Mapping is on. Left click can't be used.").size(12.0).color(pal().muted));
                    ui.horizontal(|ui| {
                        let mut vk = m.hotkey.unwrap_or(0);
                        let id = ui.id().with(("macro-hotkey", &m.name));
                        if m.hotkey.is_some() || self.cap.active() {
                            if super::editor::key_field(ui, &mut self.cap, &mut vk, id) {
                                if vk == 0x01 {
                                    self.notify("Left click would play the macro on every click. Pick another key or mouse button.", true);
                                } else {
                                    m.hotkey = Some(vk);
                                }
                            }
                        }
                        if m.hotkey.is_none() && !self.cap.active() && ui.add(primary_button("Set key")).clicked() {
                            m.hotkey = Some(0x75); // F6 placeholder; the field below captures the real key
                            self.cap.start(id);
                        }
                        if m.hotkey.is_some() && ui.add(egui::Button::new(RichText::new("Remove").size(12.0).color(pal().danger)).frame(false)).clicked() {
                            m.hotkey = None;
                        }
                    });
                }
            }
        });
    }
}

fn binding_mut(set: &mut Set, e: Element) -> &mut Binding {
    match e {
        Element::Button(b) => set.buttons.entry(b).or_default(),
        Element::Trigger(s) => &mut set.triggers[s.idx()].binding,
        Element::Stick(s) => &mut set.sticks[s.idx()].up,
    }
}

/// One lane per key or mouse button, with a bar wherever it is held during one play of the macro.
/// Fixed repeats are drawn out in full; hover a bar for its exact times.
fn timeline_view(ui: &mut egui::Ui, steps: &[MacroStep]) {
    let (bars, total) = crate::model::timeline(steps);
    if bars.is_empty() || total == 0 {
        return;
    }
    let mut lanes: Vec<u16> = Vec::new();
    for b in &bars {
        if !lanes.contains(&b.vk) {
            lanes.push(b.vk);
        }
    }
    let p = pal();
    const LANE_H: f32 = 18.0;
    const LABEL_W: f32 = 92.0;
    let width = ui.available_width();
    let height = lanes.len() as f32 * LANE_H + 18.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, Rounding::same(8.0), p.inset);
    let track = egui::Rect::from_min_max(egui::pos2(rect.left() + LABEL_W, rect.top() + 4.0), egui::pos2(rect.right() - 10.0, rect.bottom() - 16.0));
    let x_at = |ms: u64| track.left() + track.width() * (ms as f32 / total as f32);
    let mut hovered: Option<String> = None;
    for (li, vk) in lanes.iter().enumerate() {
        let y = track.top() + li as f32 * LANE_H;
        let name = crate::keys::name(*vk);
        painter.text(egui::pos2(rect.left() + 10.0, y + LANE_H / 2.0), egui::Align2::LEFT_CENTER, &name, egui::FontId::proportional(12.0), p.muted);
        painter.hline(track.x_range(), y + LANE_H / 2.0, Stroke::new(1.0_f32, p.border));
        let colour = if crate::keys::is_mouse(*vk) { p.teal } else { p.accent };
        for b in bars.iter().filter(|b| b.vk == *vk) {
            let x0 = x_at(b.start);
            let x1 = x_at(b.end).max(x0 + 2.0);
            let bar = egui::Rect::from_min_max(egui::pos2(x0, y + 3.0), egui::pos2(x1, y + LANE_H - 3.0));
            painter.rect_filled(bar, Rounding::same(3.0), colour);
            if resp.hover_pos().is_some_and(|h| bar.expand2(vec2(2.0, 0.0)).contains(h)) {
                hovered = Some(format!("{name}: held {}–{} ms ({} ms)", b.start, b.end, b.end - b.start));
            }
        }
    }
    let axis_y = rect.bottom() - 8.0;
    painter.text(egui::pos2(track.left(), axis_y), egui::Align2::LEFT_CENTER, "0", egui::FontId::proportional(11.0), p.faint);
    painter.text(egui::pos2(track.right(), axis_y), egui::Align2::RIGHT_CENTER, fmt_duration(total), egui::FontId::proportional(11.0), p.faint);
    if let Some(text) = hovered {
        resp.on_hover_text(text);
    }
    ui.add_space(6.0);
}

/// The limits that stop a repeating macro running for ever, in the Macros page's Limits menu.
fn macro_limits(ui: &mut egui::Ui, cfg: &mut Config) {
    ui.set_width(380.0);
    let mut limit_passes = cfg.macro_max_passes > 0;
    setting_row(ui, "Limit repeats", "Most passes a repeated section makes before moving on", |ui| {
        {
            if toggle(ui, &mut limit_passes).changed() {
                cfg.macro_max_passes = if limit_passes { 10_000 } else { 0 };
            }
            if limit_passes {
                ui.add(egui::DragValue::new(&mut cfg.macro_max_passes).range(1..=1_000_000).suffix(" passes"));
            } else {
                ui.label(RichText::new("No limit").color(pal().muted));
            }
        }
    });
    let mut limit_time = cfg.macro_max_secs > 0;
    setting_row(ui, "Limit run time", "A macro stops itself after this long", |ui| {
        {
            if toggle(ui, &mut limit_time).changed() {
                cfg.macro_max_secs = if limit_time { 600 } else { 0 };
            }
            if limit_time {
                let mut mins = (cfg.macro_max_secs as f32 / 60.0).max(0.1);
                if ui.add(egui::DragValue::new(&mut mins).range(0.1..=1440.0).speed(0.5).max_decimals(1).suffix(" min")).changed() {
                    cfg.macro_max_secs = ((mins * 60.0).round() as u32).max(6);
                }
            } else {
                ui.label(RichText::new("No limit").color(pal().muted));
            }
        }
    });
    if cfg.macro_max_passes == 0 || cfg.macro_max_secs == 0 {
        ui.label(RichText::new("Without a limit, a repeating macro runs until you press its trigger again, click Stop all in Macros, or turn Mapping off. Held keys are always released when it stops.").size(12.0).color(pal().face_y));
    }
}
