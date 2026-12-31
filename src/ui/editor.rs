//! Binding editors for buttons, triggers and sticks, plus the key picker with live key capture.

use super::theme::*;
use crate::keys;
use crate::mapping::{self, PadSnapshot};
use crate::model::*;
use crate::platform;
use eframe::egui::{self, Color32, Rounding, Sense, Stroke, Vec2, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Capture {
    target: Option<egui::Id>,
    armed: bool,
    started: Option<Instant>,
    result: Option<(egui::Id, u16)>,
    /// Names in the macro library, offered by "Saved macro" actions.
    pub macro_names: Vec<String>,
    /// The other profiles, offered by "Load a profile" steps.
    pub profile_names: Vec<String>,
}

impl Capture {
    pub fn start(&mut self, id: egui::Id) {
        self.target = Some(id);
        self.armed = false;
        self.started = Some(Instant::now());
        self.result = None;
    }

    pub fn active(&self) -> bool {
        self.target.is_some()
    }

    pub fn poll(&mut self) {
        let Some(id) = self.target else { return };
        let elapsed = self.started.map(|s| s.elapsed()).unwrap_or_default();
        let down = platform::keys_down();
        if !self.armed {
            if down.is_empty() && elapsed > Duration::from_millis(120) {
                self.armed = true;
            }
        } else if let Some(&vk) = down.first() {
            self.result = Some((id, vk));
            self.target = None;
        }
        if elapsed > Duration::from_secs(8) {
            self.target = None;
        }
    }

    pub fn is_capturing(&self, id: egui::Id) -> bool {
        self.target == Some(id)
    }

    pub fn take(&mut self, id: egui::Id) -> Option<u16> {
        match self.result {
            Some((rid, vk)) if rid == id => {
                self.result = None;
                Some(vk)
            }
            _ => None,
        }
    }
}

pub fn action_label(a: &Action) -> String {
    match a {
        Action::Key { vk } => keys::name(*vk),
        Action::Wheel { dir } => tf!("Wheel {}", format!("{dir:?}").to_lowercase()),
        Action::MouseMove { dx, dy } => tf!("Move {dx},{dy}"),
        Action::Text { text } => tf!("Type \"{}\"", truncate(text, 14)),
        Action::Run { command } => tf!("Run {}", truncate(command, 16)),
        Action::Macro { steps } => tf!("Macro ({} steps)", steps.len()),
        Action::Discord { what } => what.label().to_string(),
        Action::MacroRef { name } => tf!("Macro: {name}"),
        Action::Keyboard => "On-screen keyboard".to_string(),
        Action::Set { index, mode } => match mode {
            SetMode::Hold => tf!("Hold set {}", index + 1),
            SetMode::Toggle => tf!("Toggle set {}", index + 1),
            SetMode::Switch => tf!("Go to set {}", index + 1),
        },
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n).collect::<String>()) }
}

pub fn binding_summary(b: &Binding) -> String {
    if b.is_empty() {
        return "—".into();
    }
    let mut s = if b.adv.on { super::steps_editor::summary(&b.adv) } else { b.actions.iter().map(action_label).collect::<Vec<_>>().join(" + ") };
    if !b.adv.on && !b.hold_actions.is_empty() {
        let h = b.hold_actions.iter().map(action_label).collect::<Vec<_>>().join(" + ");
        s = if s.is_empty() { tf!("Hold: {h}") } else { tf!("{s} · hold: {h}") };
    }
    if !b.adv.on && !b.double_actions.is_empty() {
        let d = b.double_actions.iter().map(action_label).collect::<Vec<_>>().join(" + ");
        s = if s.is_empty() { tf!("Double-tap: {d}") } else { tf!("{s} · double-tap: {d}") };
    }
    let mut tags = Vec::new();
    if b.toggle {
        tags.push("toggle");
    }
    if b.turbo {
        tags.push("turbo");
    }
    if b.enable_key.is_some() || b.turbo_key.is_some() {
        tags.push("switch key");
    }
    if b.pass && !b.is_empty() {
        tags.push("button too");
    }
    if !tags.is_empty() {
        s = format!("{s}  [{}]", tags.join(", "));
    }
    s
}

pub fn element_summary(set: &Set, e: Element) -> String {
    match e {
        Element::Button(b) => set.buttons.get(&b).map(binding_summary).unwrap_or_else(|| "—".into()),
        Element::Trigger(s) => {
            let t = &set.triggers[s.idx()];
            let mut out = binding_summary(&t.binding);
            if !t.full_binding.is_empty() {
                out = tf!("{out} · full: {}", binding_summary(&t.full_binding));
            }
            out
        }
        Element::Stick(s) => {
            let c = &set.sticks[s.idx()];
            match c.mode {
                StickMode::Off => "—".into(),
                StickMode::Keys => {
                    let d = |b: &Binding| {
                        let first = b.adv.steps.iter().filter(|_| b.adv.on).find_map(|s| if let Step::Do { actions } = s { actions.first() } else { None });
                        first.or(b.actions.first().filter(|_| !b.adv.on)).map(action_label).unwrap_or_else(|| "·".into())
                    };
                    tf!("Keys  {} {} {} {}", d(&c.up), d(&c.left), d(&c.down), d(&c.right))
                }
                StickMode::Mouse => tf!("Mouse · {} · {:.0} px/s", c.curve.label(), c.sensitivity),
                StickMode::Scroll => tf!("Scroll · {:.0}/s", c.scroll_speed),
                StickMode::Spring => tf!("Spring · {:.0} px", c.spring_radius),
                StickMode::Flick => tf!("Flick stick · {:.0} a turn", c.flick_turn),
                StickMode::Radial => tf!("Radial menu · {} of 8 set", c.radial.iter().filter(|b| !b.is_empty()).count()),
            }
        }
    }
}

pub fn key_field(ui: &mut egui::Ui, cap: &mut Capture, vk: &mut u16, id: egui::Id) -> bool {
    let mut changed = false;
    if let Some(v) = cap.take(id) {
        *vk = v;
        changed = true;
    }
    // Click the field, then press any key or mouse button: that becomes the binding.
    let capturing = cap.is_capturing(id);
    let text = if capturing {
        let dots = ".".repeat(1 + (ui.input(|i| i.time) * 3.0) as usize % 3);
        rt(tf!("Press a key or click{dots}")).color(pal().teal)
    } else {
        rt(keys::name(*vk)).family(semibold())
    };
    let btn = egui::Button::new(tx(text))
        .min_size(vec2(150.0, CTL_H))
        .fill(if capturing { pal().capture } else { pal().card })
        .stroke(if capturing { Stroke::new(1.5_f32, pal().teal) } else { Stroke::new(1.0_f32, pal().border) });
    let r = ui.add(btn).on_hover_text(tx("Click, then press the key or mouse button to bind"));
    if r.clicked() && !capturing {
        cap.start(id);
    }
    if capturing {
        ui.ctx().request_repaint();
    }
    changed
}

pub fn wheel_combo(ui: &mut egui::Ui, dir: &mut WheelDir, id: egui::Id) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(100.0).selected_text(tx(format!("{dir:?}"))).show_ui(ui, |ui| {
        for d in [WheelDir::Up, WheelDir::Down, WheelDir::Left, WheelDir::Right] {
            changed |= ui.selectable_value(dir, d, tx(format!("{d:?}"))).changed();
        }
    });
    changed
}

pub(super) fn set_combo(ui: &mut egui::Ui, index: &mut u8, id: egui::Id) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(80.0).selected_text(tf!("Set {}", *index + 1)).show_ui(ui, |ui| {
        for i in 0..SET_COUNT as u8 {
            changed |= ui.selectable_value(index, i, tf!("Set {}", i + 1)).changed();
        }
    });
    changed
}

pub fn step_kind(step: &MacroStep) -> &'static str {
    match step {
        MacroStep::Tap { .. } => "Tap",
        MacroStep::Down { .. } => "Hold down",
        MacroStep::Up { .. } => "Release",
        MacroStep::Wheel { .. } => "Scroll",
        MacroStep::Move { .. } => "Move mouse",
        MacroStep::Wait { .. } => "Wait",
        MacroStep::Text { .. } => "Type text",
        MacroStep::RepeatStart { .. } => "Repeat start",
        MacroStep::RepeatEnd => "Repeat end",
        MacroStep::Note { .. } => "Note",
    }
}

/// Step type picker plus the step's own fields.
pub fn step_fields(ui: &mut egui::Ui, cap: &mut Capture, step: &mut MacroStep, sid: egui::Id) -> bool {
    let mut changed = false;
    let kind = step_kind(step);
    egui::ComboBox::from_id_salt(sid.with("kind")).width(100.0).selected_text(tx(kind)).show_ui(ui, |ui| {
        let vk = match step {
            MacroStep::Tap { vk } | MacroStep::Down { vk } | MacroStep::Up { vk } => *vk,
            _ => 0x20,
        };
        let opts: [MacroStep; 10] = [
            MacroStep::Tap { vk },
            MacroStep::Down { vk },
            MacroStep::Up { vk },
            MacroStep::Wheel { dir: WheelDir::Down, notches: 1 },
            MacroStep::Move { dx: 0, dy: 0 },
            MacroStep::Wait { ms: 50 },
            MacroStep::Text { text: String::new() },
            MacroStep::RepeatStart { times: 2 },
            MacroStep::RepeatEnd,
            MacroStep::Note { text: String::new() },
        ];
        for v in opts {
            let name = step_kind(&v);
            if ui.selectable_label(kind == name, tx(name)).clicked() && kind != name {
                *step = v;
                changed = true;
            }
        }
    });
    match step {
        MacroStep::Tap { vk } | MacroStep::Down { vk } | MacroStep::Up { vk } => changed |= key_field(ui, cap, vk, sid.with("key")),
        MacroStep::Wheel { dir, notches } => {
            changed |= wheel_combo(ui, dir, sid.with("wd"));
            changed |= ui.add(egui::DragValue::new(notches).range(1..=64).suffix(" notch")).changed();
        }
        MacroStep::Move { dx, dy } => {
            changed |= ui.add(egui::DragValue::new(dx).range(-4000..=4000).prefix("x ")).changed();
            changed |= ui.add(egui::DragValue::new(dy).range(-4000..=4000).prefix("y ")).changed();
        }
        MacroStep::Wait { ms } => changed |= ui.add(egui::DragValue::new(ms).range(1..=60000).suffix(" ms").speed(5.0)).changed(),
        MacroStep::Text { text } => changed |= ui.add(egui::TextEdit::singleline(text).hint_text(tx("Text to type")).desired_width(160.0)).changed(),
        MacroStep::RepeatStart { times } => {
            // 0 = while held, REPEAT_UNTIL_STOPPED = until stopped, else a count.
            let mut mode = match *times {
                0 => 1,
                REPEAT_UNTIL_STOPPED => 2,
                _ => 0,
            };
            let labels = ["Times", "While held", "Until stopped"];
            egui::ComboBox::from_id_salt(sid.with("rep")).width(130.0).selected_text(tx(labels[mode])).show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut mode, 0, tx(labels[0])).clicked();
                changed |= ui.selectable_value(&mut mode, 1, tx(labels[1])).on_hover_text(tx("Repeats until you let go of the trigger")).clicked();
                changed |= ui.selectable_value(&mut mode, 2, tx(labels[2])).on_hover_text(tx("Repeats until you press the trigger again, click Stop all, or turn Mapping off")).clicked();
            });
            match mode {
                1 => *times = 0,
                2 => *times = REPEAT_UNTIL_STOPPED,
                _ => {
                    if *times == 0 || *times == REPEAT_UNTIL_STOPPED {
                        *times = 2;
                    }
                    changed |= ui.add(egui::DragValue::new(times).range(1..=100_000).prefix("× ")).changed();
                }
            }
        }
        MacroStep::RepeatEnd => {
            ui.label(rt("Goes back to the matching Repeat start").size(12.0).color(pal().faint));
        }
        MacroStep::Note { text } => {
            changed |= ui.add(egui::TextEdit::singleline(text).hint_text(tx("What the next steps do (skipped when playing)")).desired_width(280.0)).changed();
        }
    }
    changed
}

pub(super) fn macro_editor(ui: &mut egui::Ui, cap: &mut Capture, steps: &mut Vec<MacroStep>, id: egui::Id) -> bool {
    let mut changed = false;
    let mut remove = None;
    let mut swap = None;
    let n = steps.len();
    for (i, step) in steps.iter_mut().enumerate() {
        let sid = id.with(i);
        egui::Frame::none().fill(pal().row).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(8.0, 6.0)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(rt(format!("{}", i + 1)).color(pal().faint).size(12.0));
                changed |= step_fields(ui, cap, step, sid);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text(tx("Remove step")).clicked() {
                        remove = Some(i);
                    }
                    if i + 1 < n && ui.small_button("↓").clicked() {
                        swap = Some((i, i + 1));
                    }
                    if i > 0 && ui.small_button("↑").clicked() {
                        swap = Some((i, i - 1));
                    }
                });
            });
        });
    }
    if let Some(i) = remove {
        steps.remove(i);
        changed = true;
    }
    if let Some((a, b)) = swap {
        steps.swap(a, b);
        changed = true;
    }
    ui.horizontal(|ui| {
        if ui.small_button(tx("+ Step")).clicked() {
            steps.push(MacroStep::Tap { vk: 0x20 });
            changed = true;
        }
        if ui.small_button(tx("+ Wait")).clicked() {
            steps.push(MacroStep::Wait { ms: 50 });
            changed = true;
        }
    });
    changed
}

/// The kind of thing an action is, in a word.
pub(super) fn action_kind(a: &Action) -> &'static str {
    match a {
        Action::Key { vk } if keys::is_mouse(*vk) => "Mouse",
        Action::Key { vk } if (0xAD..=0xB3).contains(vk) => "Media",
        Action::Key { .. } => "Key",
        Action::Wheel { .. } => "Wheel",
        Action::MouseMove { .. } => "Move",
        Action::Text { .. } => "Text",
        Action::Run { .. } => "Run",
        Action::Macro { .. } | Action::MacroRef { .. } => "Macro",
        Action::Set { .. } => "Set",
        Action::Discord { .. } => "Discord",
        Action::Keyboard => "Keyboard",
    }
}

/// The keys of the music and media menu.
pub(super) const MEDIA: [(u16, &str); 6] = [(0xB0, "Skip to next track"), (0xB1, "Previous track"), (0xB3, "Play / Pause"), (0xAF, "Volume up"), (0xAE, "Volume down"), (0xAD, "Mute")];

/// What there is to choose of one action.
pub(super) fn action_fields(ui: &mut egui::Ui, cap: &mut Capture, a: &mut Action, aid: egui::Id) -> bool {
    let mut changed = false;
    match a {
        Action::MacroRef { name } => {
            let missing = !cap.macro_names.contains(name);
            let shown = if name.is_empty() {
                rt("Choose…").color(pal().muted)
            } else if missing {
                rt(format!("{name} (missing)")).color(pal().danger)
            } else {
                rt(name.as_str())
            };
            egui::ComboBox::from_id_salt(aid.with("mref")).width(170.0).selected_text(tx(shown)).show_ui(ui, |ui| {
                for n in &cap.macro_names {
                    if ui.selectable_label(n == name, tx(n)).clicked() {
                        *name = n.clone();
                        changed = true;
                    }
                }
                if cap.macro_names.is_empty() {
                    ui.label(rt("No saved macros yet. Make one in the Macros tab.").color(pal().faint));
                }
            });
        }
        Action::Key { vk } => changed |= key_field(ui, cap, vk, aid.with("k")),
        Action::Wheel { dir } => changed |= wheel_combo(ui, dir, aid.with("w")),
        Action::MouseMove { dx, dy } => {
            changed |= ui.add(egui::DragValue::new(dx).range(-4000..=4000).prefix("x ")).changed();
            changed |= ui.add(egui::DragValue::new(dy).range(-4000..=4000).prefix("y ")).changed();
        }
        Action::Text { text } => changed |= ui.add(egui::TextEdit::singleline(text).hint_text(tx("Text to type")).desired_width(170.0).margin(egui::Margin::symmetric(8.0, 7.0))).changed(),
        Action::Run { command } => changed |= ui.add(egui::TextEdit::singleline(command).hint_text(tx("Program, file or URL")).desired_width(170.0)).changed(),
        Action::Macro { steps } => {
            ui.label(rt(format!("{} steps", steps.len())).color(pal().muted));
        }
        Action::Discord { what } => changed |= segmented(ui, what, &[(DiscordKey::Mute, "Mute"), (DiscordKey::Deafen, "Deafen")]),
        Action::Keyboard => {
            ui.label(rt("Opens the on-screen keyboard").color(pal().muted));
        }
        Action::Set { index, mode } => {
            changed |= set_combo(ui, index, aid.with("s"));
            changed |= segmented(ui, mode, &[(SetMode::Hold, "Hold"), (SetMode::Toggle, "Toggle"), (SetMode::Switch, "Switch")]);
        }
    }
    changed
}

pub fn actions_editor(ui: &mut egui::Ui, cap: &mut Capture, actions: &mut Vec<Action>, id: egui::Id) -> bool {
    let mut changed = false;
    let mut remove = None;
    let mut insert_after = None;
    for (i, a) in actions.iter_mut().enumerate() {
        let aid = id.with(i);
        egui::Frame::none().fill(pal().card_hi).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(10.0, 8.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let kind = action_kind(a);
                ui.label(rt(kind).size(11.0).color(pal().accent).family(semibold()));
                changed |= action_fields(ui, cap, a, aid);
                if let Action::Key { vk } = a {
                    if !keys::is_mouse(*vk) {
                        let plus = egui::Button::new(rt("+").size(15.0).color(pal().accent).family(semibold()))
                            .fill(pal().accent.gamma_multiply(0.14))
                            .stroke(Stroke::new(1.0_f32, pal().accent.gamma_multiply(0.45)))
                            .rounding(Rounding::same(8.0))
                            .min_size(egui::vec2(26.0, 26.0));
                        if ui.add(plus).on_hover_text(tx("Add another key pressed at the same time, like Ctrl + V")).clicked() {
                            insert_after = Some(i);
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(rt("×").color(pal().muted)).frame(false)).on_hover_text(tx("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
            });
            if let Action::Macro { steps } = a {
                ui.add_space(4.0);
                changed |= macro_editor(ui, cap, steps, aid.with("m"));
            }
        });
    }
    if let Some(i) = remove {
        actions.remove(i);
        changed = true;
    } else if let Some(i) = insert_after {
        // Actions in a bind are pressed together in order, so this key joins the combo.
        actions.insert(i + 1, Action::Key { vk: 0x56 });
        changed = true;
    }
    ui.menu_button(rt("+ Add action").color(pal().accent), |ui| {
        ui.set_min_width(200.0);
        let mut add = |ui: &mut egui::Ui, label: &str, a: Action| {
            if ui.button(tx(label)).clicked() {
                actions.push(a);
                changed = true;
                ui.close_menu();
            }
        };
        add(ui, "Keyboard key", Action::Key { vk: 0x20 });
        add(ui, "Mouse button", Action::Key { vk: 0x01 });
        ui.menu_button(tx("Music / media"), |ui| {
            for (vk, label) in MEDIA {
                add(ui, label, Action::Key { vk });
            }
        });
        add(ui, "Mouse wheel", Action::Wheel { dir: WheelDir::Down });
        add(ui, "Move mouse", Action::MouseMove { dx: 0, dy: 0 });
        add(ui, "Type text", Action::Text { text: String::new() });
        add(ui, "On-screen keyboard", Action::Keyboard);
        add(ui, "Run program", Action::Run { command: String::new() });
        let first = cap.macro_names.first().cloned().unwrap_or_default();
        add(ui, "Saved macro", Action::MacroRef { name: first });
        add(ui, "Quick macro (inline)", Action::Macro { steps: vec![MacroStep::Tap { vk: 0x20 }] });
        add(ui, "Switch set", Action::Set { index: 1, mode: SetMode::Hold });
        ui.menu_button(tx("Discord"), |ui| {
            add(ui, "Toggle mute", Action::Discord { what: DiscordKey::Mute });
            add(ui, "Toggle deafen", Action::Discord { what: DiscordKey::Deafen });
        });
    });
    changed
}

/// A row with a switch key on its right: click the chip, then press the key.
fn switch_key_row(ui: &mut egui::Ui, name: &str, about: &str, slot: &mut Option<crate::scripts::Hotkey>, id: egui::Id) -> bool {
    let before = slot.clone();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(rt(name).color(pal().text));
            ui.label(rt(about).size(11.5).color(pal().faint));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| super::App::hotkey_chip(ui, id, slot));
    });
    *slot != before
}

/// What a rebind does, on one of two tabs: the ordinary actions, or a list of steps.
pub fn binding_editor(ui: &mut egui::Ui, cap: &mut Capture, b: &mut Binding, id: egui::Id) -> bool {
    let mut on = b.adv.on;
    let picked = segmented(ui, &mut on, &[(false, "Basic"), (true, "Advanced")]);
    if picked {
        b.set_advanced(on);
    }
    ui.add_space(6.0);
    let changed = if on { super::steps_editor::steps_editor(ui, cap, b, id.with("steps")) } else { basic_editor(ui, cap, b, id) };
    changed || picked
}

/// How a rebind is held, and what switches it on and off.
pub(super) fn behaviour(ui: &mut egui::Ui, b: &mut Binding, id: egui::Id) -> bool {
    let mut changed = false;
    section_title(ui, "Behavior");
    changed |= toggle_row(ui, "Toggle", "Press once to hold, again to release", &mut b.toggle);
    changed |= switch_key_row(ui, "Switch key", "A key that turns this rebind on and off while you play", &mut b.enable_key, id.with("enable-key"));
    if b.enable_key.is_some() {
        changed |= toggle_row(ui, "On to begin with", "Off = the rebind does nothing until its key is pressed", &mut b.on_at_start);
    }
    if !b.is_empty() {
        changed |= toggle_row(ui, "Send the button too", "Games get this controller input as well as what it is rebound to. Only matters with the virtual controller on: without it games see the real controller anyway", &mut b.pass);
    }
    changed
}

pub(super) fn turbo(ui: &mut egui::Ui, b: &mut Binding, id: egui::Id) -> bool {
    let mut changed = false;
    section_title(ui, "Turbo");
    changed |= toggle_row(ui, "Turbo", "Keep pressing this button's actions over and over", &mut b.turbo);
    changed |= switch_key_row(ui, "Turbo key", "A key that turns turbo on and off while you play", &mut b.turbo_key, id.with("turbo-key"));
    if b.turbo {
        ui.horizontal(|ui| {
            ui.label(rt("Works while").color(pal().muted));
            changed |= segmented(ui, &mut b.toggle, &[(false, "Held"), (true, "Toggled on")]);
        });
        let how = if b.toggle { "Press once to start clicking, press again to stop." } else { "Clicks for as long as you hold the button." };
        ui.label(rt(how).size(12.0).color(pal().muted));
        ui.add_space(4.0);
        changed |= toggle_row(ui, "Delay between clicks", "Off = as fast as possible", &mut b.turbo_gap);
        if b.turbo_gap {
            changed |= ui.add(egui::Slider::new(&mut b.turbo_gap_ms, 2..=2000).logarithmic(true).suffix(" ms")).changed();
            let per_s = 1000.0 / b.turbo_gap_ms.max(2) as f32;
            ui.label(rt(tf!("About {per_s:.1} clicks a second")).size(12.0).color(pal().faint));
        } else {
            ui.label(rt("Clicks once every two readings (Controller → Overclocking).").size(12.0).color(pal().faint));
        }
        changed |= toggle_row(ui, "Delay before start", "Hold the first press, then start clicking", &mut b.turbo_start);
        if b.turbo_start {
            changed |= ui.add(egui::Slider::new(&mut b.turbo_start_ms, 10..=5000).logarithmic(true).suffix(" ms")).changed();
        }
        changed |= toggle_row(ui, "Stop after a number of clicks", "Press the button again to go again", &mut b.turbo_limit);
        if b.turbo_limit {
            changed |= ui.add(egui::Slider::new(&mut b.turbo_count, 1..=1000).logarithmic(true).suffix(" clicks")).changed();
        }
        if b.adv.on {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(rt("Mode").color(pal().muted));
                changed |= segmented(ui, &mut b.adv.pace, &[(Pace::Steady, "Normal"), (Pace::Longer, "Gradient"), (Pace::Faster, "Pulse")]);
            });
            let how = match b.adv.pace {
                Pace::Steady => "Goes on at the same pace however far a trigger or stick is pushed.",
                Pace::Longer => "The farther a trigger or stick is pushed, the longer each press lasts. All the way keeps it down, as a key or button does.",
                Pace::Faster => "The farther a trigger or stick is pushed, the more often it presses. A key or button goes at the full pace.",
            };
            ui.add(egui::Label::new(rt(how).size(12.0).color(pal().muted)).wrap());
        }
        if b.is_empty() {
            ui.label(rt("No action: turbo repeats this button itself on the virtual controller (Settings → Virtual controller).").size(12.0).color(pal().muted));
        }
    }
    changed
}

pub(super) fn basic_editor(ui: &mut egui::Ui, cap: &mut Capture, b: &mut Binding, id: egui::Id) -> bool {
    let mut changed = false;
    section_title(ui, "On press");
    changed |= actions_editor(ui, cap, &mut b.actions, id.with("tap"));
    ui.add_space(6.0);
    changed |= behaviour(ui, b, id);
    ui.add_space(6.0);
    changed |= turbo(ui, b, id);
    ui.add_space(6.0);
    let hdr = if b.hold_actions.is_empty() { "Long press".to_string() } else { tf!("Long press ({})", b.hold_actions.len()) };
    egui::CollapsingHeader::new(rt(hdr).color(pal().muted)).id_salt(id.with("holdhdr")).default_open(!b.hold_actions.is_empty()).show(ui, |ui| {
        ui.label(rt("Runs instead of the press actions when held past the delay.").size(12.0).color(pal().muted));
        changed |= ui.add(egui::Slider::new(&mut b.hold_ms, 100..=2000).suffix(" ms")).changed();
        changed |= actions_editor(ui, cap, &mut b.hold_actions, id.with("hold"));
    });
    let hdr = if b.double_actions.is_empty() { "Double-tap".to_string() } else { tf!("Double-tap ({})", b.double_actions.len()) };
    egui::CollapsingHeader::new(rt(hdr).color(pal().muted)).id_salt(id.with("doublehdr")).default_open(!b.double_actions.is_empty()).show(ui, |ui| {
        ui.label(rt("Runs instead of the press actions when you press twice within the time below. With this set, one short press acts as it is let go, once Padloom knows no second press is coming; holding acts as before.").size(12.0).color(pal().muted));
        changed |= ui.add(egui::Slider::new(&mut b.double_ms, 120..=600).suffix(" ms")).changed();
        changed |= actions_editor(ui, cap, &mut b.double_actions, id.with("double"));
    });
    changed
}

fn stick_preview(ui: &mut egui::Ui, cfg: &StickCfg, xy: [f32; 2]) {
    let size = 128.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let r = size / 2.0 - 6.0;
    p.circle_filled(c, r, pal().inset);
    p.circle_stroke(c, r, Stroke::new(1.0_f32, pal().border));
    p.circle_filled(c, r * cfg.deadzone, Color32::from_rgba_unmultiplied(0xFF, 0x5C, 0x6C, 26));
    p.circle_stroke(c, r * cfg.deadzone, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xFF, 0x5C, 0x6C, 120)));
    p.circle_stroke(c, r * cfg.outer, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x2E, 0xE6, 0xC5, 110)));
    if cfg.mode == StickMode::Keys {
        let dirs = mapping::stick_dirs(xy[0], xy[1], cfg);
        for (i, (dx, dy)) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)].into_iter().enumerate() {
            let col = if dirs[i] { pal().accent } else { pal().faint };
            p.circle_filled(c + vec2(dx, dy) * (r + 0.0) * 0.82, 4.0, col);
        }
    }
    p.line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], Stroke::new(1.0_f32, Color32::from_white_alpha(10)));
    p.line_segment([pos2(c.x, c.y - r), pos2(c.x, c.y + r)], Stroke::new(1.0_f32, Color32::from_white_alpha(10)));
    let dot = c + vec2(xy[0], -xy[1]) * r;
    let (_, _, n) = mapping::radial(xy[0], xy[1], cfg.deadzone, cfg.outer);
    p.circle_filled(dot, 6.0, if n > 0.0 { pal().teal } else { pal().muted });
}

pub fn stick_editor(ui: &mut egui::Ui, cap: &mut Capture, cfg: &mut StickCfg, live: Option<&PadSnapshot>, side: Side, id: egui::Id) -> bool {
    let mut changed = false;
    section_title(ui, "Mode");
    changed |= segmented(
        ui,
        &mut cfg.mode,
        &[(StickMode::Off, "Off"), (StickMode::Keys, "Keys"), (StickMode::Mouse, "Mouse"), (StickMode::Scroll, "Scroll"), (StickMode::Spring, "Spring"), (StickMode::Flick, "Flick"), (StickMode::Radial, "Radial")],
    );
    ui.add_space(4.0);
    let xy = live.map(|s| s.sticks[side.idx()]).unwrap_or([0.0, 0.0]);
    ui.horizontal(|ui| {
        stick_preview(ui, cfg, xy);
        ui.vertical(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 64.0).max(60.0);
            if cfg.adv.enabled {
                ui.label(rt("Dead zones are set in Advanced stick settings below.").color(pal().muted).size(12.0));
            } else {
                ui.label(rt("Dead zone").color(pal().muted).size(12.0));
                changed |= ui.add(egui::Slider::new(&mut cfg.deadzone, 0.0..=0.6).max_decimals(2)).changed();
                ui.label(rt("Outer limit").color(pal().muted).size(12.0));
                let lo = (cfg.deadzone + 0.05).min(1.0);
                changed |= ui.add(egui::Slider::new(&mut cfg.outer, lo..=1.0).max_decimals(2)).changed();
            }
            ui.label(rt(format!("x {:+.2}   y {:+.2}", xy[0], xy[1])).monospace().color(pal().faint).size(12.0));
            if !cfg.adv.enabled {
                changed |= drift_test(ui, cfg, xy, live.is_some(), id.with("drift"));
            }
        });
    });
    ui.add_space(6.0);
    changed |= adv_editor(ui, cap, &mut cfg.adv, xy, id.with("adv"));
    ui.add_space(6.0);
    match cfg.mode {
        StickMode::Off => {
            ui.label(rt("This stick sends nothing.").color(pal().muted));
        }
        StickMode::Keys => {
            changed |= toggle_row(ui, "8-way", "Hold two directions on diagonals", &mut cfg.eight_way);
            if cfg.eight_way {
                ui.label(rt("Diagonal width").color(pal().muted).size(12.0));
                changed |= ui.add(egui::Slider::new(&mut cfg.diagonal, 0.0..=90.0).suffix("°").max_decimals(0)).changed();
            }
            ui.horizontal(|ui| {
                if ui.small_button(tx("WASD")).clicked() {
                    for (b, vk) in [(&mut cfg.up, 0x57), (&mut cfg.left, 0x41), (&mut cfg.down, 0x53), (&mut cfg.right, 0x44)] {
                        *b = Binding { actions: vec![Action::Key { vk }], ..Default::default() };
                    }
                    changed = true;
                }
                if ui.small_button(tx("Arrows")).clicked() {
                    for (b, vk) in [(&mut cfg.up, 0x26), (&mut cfg.left, 0x25), (&mut cfg.down, 0x28), (&mut cfg.right, 0x27)] {
                        *b = Binding { actions: vec![Action::Key { vk }], ..Default::default() };
                    }
                    changed = true;
                }
                ui.label(rt("presets").color(pal().faint).size(12.0));
            });
            for (name, b) in [("Up", &mut cfg.up), ("Down", &mut cfg.down), ("Left", &mut cfg.left), ("Right", &mut cfg.right)] {
                let title = format!("{name}   {}", binding_summary(b));
                egui::CollapsingHeader::new(title).id_salt(id.with(name)).show(ui, |ui| {
                    changed |= binding_editor(ui, cap, b, id.with(name).with("b"));
                });
            }
        }
        StickMode::Mouse => {
            ui.label(rt("Speed").color(pal().muted).size(12.0));
            changed |= ui.add(egui::Slider::new(&mut cfg.sensitivity, 100.0..=6000.0).suffix(" px/s").logarithmic(true).max_decimals(0)).changed();
            ui.label(rt("Response curve").color(pal().muted).size(12.0));
            ui.horizontal_wrapped(|ui| {
                for c in Curve::ALL {
                    if ui.selectable_label(cfg.curve == c, tx(c.label())).clicked() {
                        cfg.curve = c;
                        changed = true;
                    }
                }
            });
            curve_plot(ui, cfg.curve, mapping::radial(xy[0], xy[1], cfg.deadzone, cfg.outer).2);
            ui.label(rt("Acceleration at full tilt").color(pal().muted).size(12.0));
            changed |= ui.add(egui::Slider::new(&mut cfg.accel, 0.0..=3.0).max_decimals(2).suffix("×")).changed();
            changed |= toggle_row(ui, "Invert Y", "", &mut cfg.invert_y);
            ui.label(rt("Windows' \"Enhance pointer precision\" also applies to this movement.").size(12.0).color(pal().faint));
        }
        StickMode::Scroll => {
            ui.label(rt("Scroll speed").color(pal().muted).size(12.0));
            changed |= ui.add(egui::Slider::new(&mut cfg.scroll_speed, 1.0..=80.0).suffix(" notches/s").max_decimals(0)).changed();
            ui.label(rt("Response curve").color(pal().muted).size(12.0));
            ui.horizontal_wrapped(|ui| {
                for c in Curve::ALL {
                    if ui.selectable_label(cfg.curve == c, tx(c.label())).clicked() {
                        cfg.curve = c;
                        changed = true;
                    }
                }
            });
            changed |= toggle_row(ui, "Invert", "", &mut cfg.invert_y);
        }
        StickMode::Spring => {
            ui.label(rt("The cursor follows the stick around the center of the primary screen and snaps back on release.").size(12.0).color(pal().muted));
            ui.label(rt("Radius").color(pal().muted).size(12.0));
            changed |= ui.add(egui::Slider::new(&mut cfg.spring_radius, 20.0..=2000.0).suffix(" px").max_decimals(0)).changed();
            changed |= toggle_row(ui, "Invert Y", "", &mut cfg.invert_y);
        }
        StickMode::Flick => {
            ui.add(egui::Label::new(rt("Point the stick and your view turns to face that way: up is where you already look, right is a quarter turn right, down is right round. Then turn the stick round its edge and the view turns with it. For shooters that take mouse aiming; use the other stick or motion aiming for small corrections.").size(12.0).color(pal().muted)).wrap());
            ui.label(rt("One full turn").color(pal().muted).size(12.0));
            changed |= ui.add(egui::Slider::new(&mut cfg.flick_turn, 500.0..=40000.0).suffix(" counts").logarithmic(true).max_decimals(0)).changed();
            ui.add(egui::Label::new(rt("Set this so that pointing the stick straight down turns you exactly round in your game. If you turn too far, lower it; not far enough, raise it. It depends on the game's own mouse sensitivity.").size(12.0).color(pal().faint)).wrap());
        }
        StickMode::Radial => {
            ui.add(egui::Label::new(rt("Eight actions on one stick: push it towards one and let go, and that one is pressed once. While the stick is out, a note on screen names the one it points at (with In-game notes on, in Settings).").size(12.0).color(pal().muted)).wrap());
            for (i, way) in ["Up", "Up right", "Right", "Down right", "Down", "Down left", "Left", "Up left"].into_iter().enumerate() {
                let named = if cfg.radial_names[i].trim().is_empty() { String::new() } else { format!("{} · ", cfg.radial_names[i].trim()) };
                let title = format!("{way}   {named}{}", binding_summary(&cfg.radial[i]));
                egui::CollapsingHeader::new(title).id_salt(id.with(("radial", i))).show(ui, |ui| {
                    changed |= ui.add(egui::TextEdit::singleline(&mut cfg.radial_names[i]).hint_text(tx("What to call it on screen")).desired_width(220.0)).changed();
                    changed |= binding_editor(ui, cap, &mut cfg.radial[i], id.with(("radial", i, "b")));
                });
            }
        }
    }
    changed
}

/// Measures how far a stick sits from its centre when nobody is touching it, and offers a dead
/// zone that covers it.
fn drift_test(ui: &mut egui::Ui, cfg: &mut StickCfg, xy: [f32; 2], connected: bool, id: egui::Id) -> bool {
    let mut changed = false;
    let mut run: Option<(f64, f32)> = ui.data(|d| d.get_temp(id));
    let now = ui.input(|i| i.time);
    let off = (xy[0] * xy[0] + xy[1] * xy[1]).sqrt();
    match run {
        Some((started, worst)) if now - started < 3.0 => {
            run = Some((started, worst.max(off)));
            ui.label(rt(tf!("Keep your thumb off the stick… {:.0}", (3.0 - (now - started)).ceil())).size(12.0).color(pal().teal));
            ui.ctx().request_repaint();
        }
        Some((_, worst)) => {
            // A little over what was seen, so the stick's worst rest is still covered.
            let want = ((worst + 0.03) * 100.0).ceil() / 100.0;
            let verdict = if worst < 0.02 { "No drift to speak of".to_string() } else { tf!("It rests up to {:.0}% off centre", worst * 100.0) };
            ui.label(rt(verdict).size(12.0).color(if worst < 0.08 { pal().teal } else { pal().face_y }));
            ui.horizontal(|ui| {
                if want.clamp(0.02, 0.6) != cfg.deadzone && ui.add(ghost_button(&tf!("Set dead zone to {:.2}", want.clamp(0.02, 0.6)))).clicked() {
                    cfg.deadzone = want.clamp(0.02, 0.6);
                    cfg.outer = cfg.outer.max(cfg.deadzone + 0.05).min(1.0);
                    changed = true;
                    run = None;
                }
                if ui.add(ghost_button("Done")).clicked() {
                    run = None;
                }
            });
        }
        None => {
            if ui.add_enabled(connected, ghost_button("Test for drift")).on_hover_text(tx("Let go of the stick, click, and wait three seconds: Padloom measures how far it rests from the centre and offers a dead zone that covers it")).clicked() {
                run = Some((now, 0.0));
            }
        }
    }
    ui.data_mut(|d| match run {
        Some(r) => d.insert_temp(id, r),
        None => d.remove::<(f64, f32)>(id),
    });
    changed
}

/// The response curve, with a dot where the stick is on it right now.
fn curve_plot(ui: &mut egui::Ui, c: Curve, at: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(260.0), 70.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, Rounding::same(8.0), pal().inset);
    let pts: Vec<egui::Pos2> = (0..=40)
        .map(|i| {
            let t = i as f32 / 40.0;
            pos2(rect.left() + 8.0 + t * (rect.width() - 16.0), rect.bottom() - 8.0 - mapping::curve(c, t) * (rect.height() - 16.0))
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, pal().accent)));
    if at > 0.0 {
        let at = at.clamp(0.0, 1.0);
        let dot = pos2(rect.left() + 8.0 + at * (rect.width() - 16.0), rect.bottom() - 8.0 - mapping::curve(c, at) * (rect.height() - 16.0));
        p.vline(dot.x, rect.top() + 6.0..=rect.bottom() - 6.0, Stroke::new(1.0_f32, pal().border));
        p.circle_filled(dot, 5.0, pal().teal);
    }
}

pub fn trigger_editor(ui: &mut egui::Ui, cap: &mut Capture, cfg: &mut TriggerCfg, live: Option<&PadSnapshot>, side: Side, id: egui::Id) -> bool {
    let mut changed = false;
    let v = live.map(|s| s.triggers[side.idx()]).unwrap_or(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let p = ui.painter_at(rect.expand(3.0));
    p.rect_filled(rect, Rounding::same(7.0), pal().card_hi);
    p.rect_stroke(rect, Rounding::same(7.0), Stroke::new(1.0_f32, pal().border));
    let mut fill = rect;
    fill.set_width(rect.width() * v.clamp(0.0, 1.0));
    p.rect_filled(fill, Rounding::same(7.0), if v >= cfg.threshold { pal().accent } else { pal().accent_dim });
    for (t, col) in [(cfg.threshold, pal().text), (cfg.full_threshold, pal().teal)] {
        let x = rect.left() + rect.width() * t;
        p.line_segment([pos2(x, rect.top() - 2.0), pos2(x, rect.bottom() + 2.0)], Stroke::new(2.0_f32, col));
    }
    ui.label(rt(tf!("Pull {:.0}%", v * 100.0)).color(pal().faint).size(12.0).monospace());
    ui.label(rt("Activation point").color(pal().muted).size(12.0));
    changed |= ui.add(egui::Slider::new(&mut cfg.threshold, 0.05..=0.95).max_decimals(2)).changed();
    ui.add_space(4.0);
    changed |= binding_editor(ui, cap, &mut cfg.binding, id.with("main"));
    ui.add_space(4.0);
    let hdr = if cfg.full_binding.is_empty() { "Full pull (second stage)".to_string() } else { tf!("Full pull · {}", binding_summary(&cfg.full_binding)) };
    egui::CollapsingHeader::new(rt(hdr).color(pal().muted)).id_salt(id.with("fullhdr")).default_open(!cfg.full_binding.is_empty()).show(ui, |ui| {
        ui.label(rt("Fires in addition to the first stage when the trigger is pulled past this point.").size(12.0).color(pal().muted));
        let lo = cfg.threshold;
        changed |= ui.add(egui::Slider::new(&mut cfg.full_threshold, lo..=1.0).max_decimals(2)).changed();
        changed |= binding_editor(ui, cap, &mut cfg.full_binding, id.with("full"));
    });
    if changed {
        cfg.full_threshold = cfg.full_threshold.max(cfg.threshold);
    }
    changed
}

fn pct(ui: &mut egui::Ui, label: &str, v: &mut f32, max: f32) -> bool {
    ui.label(rt(label).color(pal().muted).size(12.0));
    let mut p = *v * 100.0;
    let c = ui.add(egui::Slider::new(&mut p, 0.0..=max * 100.0).suffix("%").max_decimals(0)).changed();
    if c {
        *v = p / 100.0;
    }
    c
}

/// Advanced joystick settings: sensitivity, output, dead zones, outer ring and haptics.
/// Switching it off keeps every value, so switching it on again restores them.
fn adv_editor(ui: &mut egui::Ui, cap: &mut Capture, a: &mut AdvStick, xy: [f32; 2], id: egui::Id) -> bool {
    let mut changed = false;
    section_title(ui, "Advanced stick settings");
    changed |= toggle_row(ui, "Use advanced settings", "Turning this off goes back to the simple dead zone; both keep their values", &mut a.enabled);
    if !a.enabled {
        return changed;
    }
    let (ox, oy, dist) = mapping::adv_process(xy[0], xy[1], a);
    ui.label(rt(tf!("Output  x {ox:+.2}   y {oy:+.2}   distance {dist:.2}")).monospace().color(pal().teal).size(12.0));

    egui::CollapsingHeader::new(rt("Sensitivity").family(semibold())).id_salt(id.with("sens")).default_open(true).show(ui, |ui| {
        changed |= pct(ui, "Horizontal scale", &mut a.h_scale, 3.0);
        changed |= pct(ui, "Vertical scale", &mut a.v_scale, 3.0);
        changed |= toggle_row(ui, "Invert horizontal axis", "", &mut a.invert_x);
        changed |= toggle_row(ui, "Invert vertical axis", "", &mut a.invert_y);
        ui.label(rt("Stick response curve").color(pal().muted).size(12.0));
        egui::ComboBox::from_id_salt(id.with("curve")).width(200.0).selected_text(tx(a.curve.label())).show_ui(ui, |ui| {
            for c in ResponseCurve::ALL {
                changed |= ui.selectable_value(&mut a.curve, c, tx(c.label())).changed();
            }
        });
        if a.curve == ResponseCurve::Custom {
            ui.label(rt("Custom response curve (100 = linear, higher = finer control near the centre)").color(pal().muted).size(12.0));
            changed |= ui.add(egui::Slider::new(&mut a.custom_curve, 10..=1000)).changed();
        }
        ui.label(rt("Response axis style: apply the curve per axis, or by distance from the dead zone").color(pal().muted).size(12.0));
        changed |= segmented(ui, &mut a.axis_style, &[(AxisStyle::Circular, "Circular"), (AxisStyle::PerAxis, "Per axis")]);
    });
    egui::CollapsingHeader::new(rt("Output").family(semibold())).id_salt(id.with("out")).default_open(true).show(ui, |ui| {
        ui.label(rt("Output axis").color(pal().muted).size(12.0));
        changed |= segmented(ui, &mut a.output_axis, &[(OutputAxis::Both, "Both"), (OutputAxis::Horizontal, "Horizontal only"), (OutputAxis::Vertical, "Vertical only")]);
        ui.label(rt("The stick's mode (Keys, Mouse, Scroll, Spring) decides what this output drives.").size(12.0).color(pal().faint));
    });
    egui::CollapsingHeader::new(rt("Dead zones").family(semibold())).id_salt(id.with("dz")).default_open(true).show(ui, |ui| {
        ui.label(rt("Dead zone shape").color(pal().muted).size(12.0));
        changed |= segmented(ui, &mut a.shape, &[(DeadzoneShape::Circle, "Circle"), (DeadzoneShape::Square, "Square"), (DeadzoneShape::Cross, "Cross")]);
        let hint = match a.shape {
            DeadzoneShape::Circle => "Same distance from the centre in every direction.",
            DeadzoneShape::Square => "Smaller on the diagonals; each axis reaches full output on its own.",
            DeadzoneShape::Cross => "Each axis has its own dead band, so drift on one axis never moves the other.",
        };
        ui.label(rt(hint).size(12.0).color(pal().faint));
        changed |= pct(ui, "Inner dead zone", &mut a.inner, 0.9);
        changed |= pct(ui, "Outer dead zone (full output past this)", &mut a.outer, 1.0);
        if a.outer < a.inner + 0.05 {
            a.outer = (a.inner + 0.05).min(1.0);
        }
        changed |= pct(ui, "Output anti-deadzone (smallest output once past the dead zone)", &mut a.anti_deadzone, 0.95);
        changed |= pct(ui, "Anti-deadzone buffer (extra dead zone before the anti-deadzone starts)", &mut a.anti_deadzone_buffer, 0.95);
    });
    egui::CollapsingHeader::new(rt("Outer ring").family(semibold())).id_salt(id.with("ring")).default_open(false).show(ui, |ui| {
        ui.label(rt("Runs these actions while the stick is pushed past the radius.").size(12.0).color(pal().faint));
        changed |= pct(ui, "Outer ring radius", &mut a.ring_radius, 1.0);
        changed |= toggle_row(ui, "Invert outer ring", "Fire while inside the radius instead", &mut a.ring_invert);
        changed |= actions_editor(ui, cap, &mut a.ring.actions, id.with("ringacts"));
    });
    egui::CollapsingHeader::new(rt("Haptics").family(semibold())).id_salt(id.with("hap")).default_open(false).show(ui, |ui| {
        ui.label(rt("Haptic intensity: a short rumble when the stick reaches the outer ring.").size(12.0).color(pal().faint));
        changed |= segmented(ui, &mut a.haptics, &[(Haptics::Off, "Off"), (Haptics::Low, "Low"), (Haptics::Medium, "Medium"), (Haptics::High, "High")]);
    });
    if ui.small_button(tx("Reset advanced settings")).clicked() {
        *a = AdvStick { enabled: true, ..Default::default() };
        changed = true;
    }
    changed
}
