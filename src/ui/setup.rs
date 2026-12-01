//! Button setup: walks through every button and records the raw code the controller really sends,
//! so buttons Windows doesn't name (or names wrongly) still register.

use super::App;
use super::theme::*;
use crate::engine::{Status, code_key};
use crate::model::*;
use eframe::egui::{self, RichText};
use std::collections::BTreeMap;

pub struct SetupWizard {
    steps: Vec<Btn>,
    idx: usize,
    captured: BTreeMap<Btn, u32>,
    baseline: Vec<u32>,
    waiting_release: bool,
    warn: Option<String>,
}

impl SetupWizard {
    pub fn new(kind: ControllerKind, pressed: Vec<u32>) -> Self {
        let mut steps = vec![
            Btn::A,
            Btn::B,
            Btn::X,
            Btn::Y,
            Btn::DUp,
            Btn::DRight,
            Btn::DDown,
            Btn::DLeft,
            Btn::LB,
            Btn::RB,
            Btn::LStick,
            Btn::RStick,
            Btn::Back,
            Btn::Start,
            Btn::Guide,
        ];
        if kind.has_touchpad() {
            steps.push(Btn::Touchpad);
        }
        if kind != ControllerKind::PlayStation4 {
            steps.push(Btn::Misc1);
        }
        Self { steps, idx: 0, captured: BTreeMap::new(), baseline: pressed, waiting_release: false, warn: None }
    }

}

fn hint(kind: ControllerKind, b: Btn) -> &'static str {
    match b {
        Btn::A => "bottom face button",
        Btn::B => "right face button",
        Btn::X => "left face button",
        Btn::Y => "top face button",
        Btn::LStick => "press the left stick in",
        Btn::RStick => "press the right stick in",
        Btn::Guide => "the logo button in the middle",
        Btn::Touchpad => "click the touchpad down",
        Btn::Misc1 if kind.is_playstation() => "the small button under the logo",
        Btn::Misc1 => "the small extra button in the middle",
        _ => "",
    }
}

impl App {
    /// Draws the setup card and advances it from live controller input. Returns the ring target.
    pub(super) fn setup_card(&mut self, ui: &mut egui::Ui, status: &Status, cfg: &mut Config) -> Option<Element> {
        let kind = self.kind;
        let pad = status.pads.get(self.selected_pad).or(status.pads.first()).cloned();
        let Some(w) = self.setup.as_mut() else { return None };
        let mut close = false;
        let mut target = None;

        // Advance from input.
        if let Some(p) = &pad {
            if w.idx < w.steps.len() {
                if w.waiting_release {
                    if p.raw_pressed.is_empty() {
                        w.waiting_release = false;
                        w.baseline.clear();
                    }
                } else if let Some(&code) = p.raw_pressed.iter().find(|c| !w.baseline.contains(c)) {
                    let btn = w.steps[w.idx];
                    if let Some((other, _)) = w.captured.iter().find(|(b, v)| **v == code && **b != btn) {
                        w.warn = Some(format!("That's already set as {}. Press {} instead, or skip.", kind.label(*other), kind.label(btn)));
                        w.baseline.push(code);
                    } else {
                        w.captured.insert(btn, code);
                        w.idx += 1;
                        w.waiting_release = true;
                        w.warn = None;
                    }
                }
            }
        }

        card().stroke(egui::Stroke::new(1.0_f32, pal().teal)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Button setup").size(16.0).family(semibold()));
                ui.label(RichText::new(format!("{} of {}", (w.idx + 1).min(w.steps.len()), w.steps.len())).color(pal().muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(ghost_button("Cancel")).clicked() {
                        close = true;
                    }
                });
            });
            if pad.is_none() {
                ui.label(RichText::new("Connect your controller to set up its buttons.").color(pal().muted));
                return;
            }
            if w.idx < w.steps.len() {
                let btn = w.steps[w.idx];
                target = Some(Element::Button(btn));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Press").size(20.0).color(pal().muted));
                    ui.label(RichText::new(kind.label(btn)).size(20.0).family(semibold()).color(pal().teal));
                    let h = hint(kind, btn);
                    if !h.is_empty() {
                        ui.label(RichText::new(format!("({h})")).color(pal().faint));
                    }
                });
                if w.waiting_release {
                    ui.label(RichText::new("Got it. Let go of the button.").size(12.0).color(pal().muted));
                }
                if let Some(msg) = &w.warn {
                    ui.label(RichText::new(msg).size(12.0).color(pal().danger));
                }
                ui.horizontal(|ui| {
                    if ui.button("Skip").on_hover_text("Keep the default for this button").clicked() {
                        w.idx += 1;
                        w.warn = None;
                        w.baseline = pad.as_ref().map(|p| p.raw_pressed.clone()).unwrap_or_default();
                    }
                    if w.idx > 0 && ui.button("Back").clicked() {
                        w.idx -= 1;
                        let b = w.steps[w.idx];
                        w.captured.remove(&b);
                        w.warn = None;
                        w.baseline = pad.as_ref().map(|p| p.raw_pressed.clone()).unwrap_or_default();
                    }
                });
            } else {
                let skipped: Vec<&str> = w.steps.iter().filter(|b| !w.captured.contains_key(b)).map(|b| kind.label(*b)).collect();
                ui.label(RichText::new(format!("Recorded {} of {} buttons.", w.captured.len(), w.steps.len())).size(16.0).family(semibold()));
                if !skipped.is_empty() {
                    ui.label(RichText::new(format!("Skipped (kept as they were): {}", skipped.join(", "))).size(12.0).color(pal().muted));
                }
                ui.horizontal(|ui| {
                    if ui.add(primary_button("Save")).clicked() {
                        for (b, code) in &w.captured {
                            cfg.extra_codes.insert(code_key(*b), *code);
                        }
                        close = true;
                        self.toast = Some(("Buttons saved. Press any button to see it light up.".into(), std::time::Instant::now(), false));
                    }
                    if ui.button("Back").clicked() {
                        w.idx = w.idx.saturating_sub(1);
                        let b = w.steps[w.idx];
                        w.captured.remove(&b);
                    }
                });
            }
        });
        ui.add_space(10.0);
        if close {
            self.setup = None;
        }
        target
    }
}
