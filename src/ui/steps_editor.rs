//! The Advanced tab of a rebind: its list of steps, everything that can be added to it, and how
//! it is timed. Steps that begin a new part of the list (a longer press, letting go, a push
//! farther, the next press) read as headings with what belongs to them under them.

use super::editor::{self, Capture, action_fields, action_label};
use super::theme::*;
use crate::keys::{join_command, split_command};
use crate::model::*;
use crate::platform;
use eframe::egui::{self, Rounding, Stroke, vec2};

const LONGEST: u32 = 600_000;

/// What a step is called.
pub(super) fn step_name(s: &Step) -> &'static str {
    match s {
        Step::Do { actions } => actions.first().map_or("Nothing", editor::action_kind),
        Step::Move { .. } => "Move the mouse",
        Step::MouseSpeed { .. } => "Mouse speed",
        Step::Profile { .. } => "Load a profile",
        Step::Delay { .. } => "Delay",
        Step::Pause { .. } => "Pause",
        Step::PressTime { .. } => "Press time",
        Step::Hold { .. } => "Hold",
        Step::Release { .. } => "Release",
        Step::Distance { .. } => "Distance",
        Step::Cycle => "Cycle",
    }
}

/// What a step does, where its name alone doesn't say it.
fn about(s: &Step) -> &'static str {
    match s {
        Step::Move { .. } => "Keeps moving for as long as it is held. On a trigger or stick it goes faster the farther it is pushed.",
        Step::MouseSpeed { .. } => "How fast everything in Padloom that moves the mouse goes while this is held.",
        Step::Profile { .. } => "Lets go of everything and changes to that profile.",
        Step::Delay { .. } => "Waits with everything still pressed. Letting go of the button ends the list here.",
        Step::Pause { .. } => "Lets go of what is pressed, waits, then goes on, even if you have let go of the button.",
        Step::PressTime { .. } => "The steps after it are pressed for this long and then let go of.",
        Step::Hold { .. } => "Done once the button has been held this long. What came before is let go of first.",
        Step::Release { .. } => "Done when you let go. With several of these, the longest one you held for is the one that counts.",
        Step::Distance { .. } => "Done when a trigger or stick is pushed this much farther. A key or button counts as pushed all the way.",
        Step::Cycle => "Each press does one part of the list, the next press the part after it.",
        Step::Do { .. } => "",
    }
}

/// Whether a step begins a new part of the list.
fn begins(s: &Step) -> bool {
    matches!(s, Step::Hold { .. } | Step::Release { .. } | Step::Distance { .. } | Step::Cycle)
}

/// A list in a few words, for the pictures and lists of rebinds.
pub(super) fn summary(a: &Advanced) -> String {
    if !a.name.trim().is_empty() {
        return a.name.trim().to_string();
    }
    let word = |s: &Step| match s {
        Step::Do { actions } => actions.iter().map(action_label).collect::<Vec<_>>().join(" + "),
        _ => ts(step_name(s)),
    };
    let mut out = a.steps.iter().take(5).map(word).collect::<Vec<_>>().join(", ");
    if a.steps.len() > 5 {
        out.push('…');
    }
    out
}

#[derive(Clone, Copy)]
enum Act {
    Remove,
    Up,
    Down,
    Above,
    Copy,
    Join,
    Split,
}

pub(super) fn steps_editor(ui: &mut egui::Ui, cap: &mut Capture, b: &mut Binding, id: egui::Id) -> bool {
    // In a layout of its own: a card's column stretches the words of every line to its width.
    ui.vertical(|ui| everything(ui, cap, b, id)).inner
}

fn everything(ui: &mut egui::Ui, cap: &mut Capture, b: &mut Binding, id: egui::Id) -> bool {
    let mut changed = false;
    let clear_id = id.with("clear");
    ui.horizontal(|ui| {
        section_title(ui, "On press");
        if !b.adv.steps.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.data(|d| d.get_temp::<bool>(clear_id)).is_some() {
                    if ui.add(ghost_button("Keep them")).clicked() {
                        ui.data_mut(|d| d.remove::<bool>(clear_id));
                    }
                    if ui.add(egui::Button::new(rt("Remove every step").color(pal().danger)).min_size(vec2(0.0, CTL_H)).rounding(Rounding::same(8.0))).clicked() {
                        ui.data_mut(|d| d.remove::<bool>(clear_id));
                        b.adv.steps.clear();
                        changed = true;
                    }
                } else if ui.add(ghost_button("Clear all")).clicked() {
                    ui.data_mut(|d| d.insert_temp(clear_id, true));
                }
            });
        }
    });
    ui.add(egui::Label::new(rt("Done from top to bottom. What a step presses stays pressed until you let go of the button, unless another step says otherwise.").size(12.0).color(pal().muted)).wrap());
    ui.add_space(6.0);
    changed |= list(ui, cap, &mut b.adv.steps, id);

    ui.add_space(8.0);
    section_title(ui, "Timing");
    changed |= setting_row(ui, "Press time", "How long a step is pressed when you aren't holding the button and no step says how long", |ui| ui.add(egui::DragValue::new(&mut b.adv.press_ms).range(1..=LONGEST).suffix(" ms").speed(2.0)).changed());
    if b.adv.steps.contains(&Step::Cycle) {
        changed |= toggle_row(ui, "Start over", "Back to the first part of a cycle when you haven't pressed the button for a while", &mut b.adv.reset);
        if b.adv.reset {
            let mut secs = b.adv.reset_ms as f32 / 1000.0;
            changed |= setting_row(ui, "After", "", |ui| ui.add(egui::DragValue::new(&mut secs).range(0.1..=600.0).suffix(" s").speed(0.1).max_decimals(1)).changed());
            b.adv.reset_ms = (secs * 1000.0).round() as u32;
        }
    }
    let name = egui::TextEdit::singleline(&mut b.adv.name).hint_text(tx("Peek and reload")).char_limit(40).desired_width(170.0).margin(egui::Margin::symmetric(8.0, 7.0));
    changed |= setting_row(ui, "Name", "Shown for this rebind in place of its steps", |ui| ui.add(name).changed());
    ui.add_space(6.0);
    changed |= editor::behaviour(ui, b, id);
    ui.add_space(6.0);
    changed |= editor::turbo(ui, b, id);
    changed
}

fn list(ui: &mut egui::Ui, cap: &mut Capture, steps: &mut Vec<Step>, id: egui::Id) -> bool {
    let mut changed = false;
    // Where the next step goes: the end, unless a place in between was chosen.
    let mark_id = id.with("insert-at");
    let mut mark: Option<usize> = ui.data(|d| d.get_temp(mark_id)).filter(|m| *m < steps.len());
    let mut act = None;
    let mut inside = false;
    let kinds: Vec<bool> = steps.iter().map(|s| matches!(s, Step::Do { .. })).collect();
    if steps.is_empty() {
        ui.label(rt("No steps yet. Add the first one below.").color(pal().faint));
    }
    for (i, step) in steps.iter_mut().enumerate() {
        if mark == Some(i) {
            ui.horizontal(|ui| {
                ui.label(rt("New steps go here").size(12.0).color(pal().teal));
                if ui.add(egui::Button::new(rt("At the end instead").size(12.0).color(pal().muted)).frame(false)).clicked() {
                    mark = None;
                }
            });
        }
        let can = (i > 0, i + 1 < kinds.len(), kinds[i] && kinds.get(i + 1) == Some(&true));
        let sid = id.with(("step", i));
        let mut controls = |ui: &mut egui::Ui, joined: bool| {
            if let Some(a) = controls(ui, can, joined) {
                act = Some((i, a));
            }
        };
        if begins(step) {
            inside = true;
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                changed |= heading(ui, step);
                controls(ui, false);
            });
            ui.add(egui::Label::new(rt(about(step)).size(11.5).color(pal().faint)).wrap());
        } else {
            ui.horizontal(|ui| {
                if inside {
                    ui.add_space(14.0);
                }
                egui::Frame::none().fill(pal().card_hi).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(10.0, 8.0)).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        changed |= row(ui, cap, step, sid, &mut controls);
                    });
                });
            });
        }
    }
    if let Some((i, a)) = act {
        changed |= !matches!(a, Act::Above);
        match a {
            Act::Remove => {
                steps.remove(i);
                mark = mark.map(|m| if m > i { m - 1 } else { m });
            }
            Act::Up => steps.swap(i, i - 1),
            Act::Down => steps.swap(i, i + 1),
            Act::Above => mark = Some(i),
            Act::Copy => steps.insert(i, steps[i].clone()),
            Act::Join | Act::Split => rejoin(steps, i, matches!(a, Act::Join)),
        }
    }
    ui.add_space(8.0);
    if let Some(new) = palette(ui, cap) {
        match mark {
            Some(m) => {
                steps.insert(m, new);
                mark = Some(m + 1);
            }
            None => steps.push(new),
        }
        changed = true;
    }
    ui.data_mut(|d| match mark {
        Some(m) => d.insert_temp(mark_id, m),
        None => d.remove::<usize>(mark_id),
    });
    changed
}

/// Makes a step and the one after it one that presses both at once, or one like that several.
fn rejoin(steps: &mut Vec<Step>, i: usize, join: bool) {
    if join {
        if let (Some(Step::Do { .. }), Some(Step::Do { actions: more })) = (steps.get(i), steps.get(i + 1)) {
            let more = more.clone();
            steps.remove(i + 1);
            if let Step::Do { actions } = &mut steps[i] {
                actions.extend(more);
            }
        }
    } else if let Some(Step::Do { actions }) = steps.get(i) {
        let each: Vec<Step> = actions.iter().map(|a| Step::Do { actions: vec![a.clone()] }).collect();
        steps.splice(i..=i, each);
    }
}

/// What can be done with a step itself, at the end of its line. `can` is whether it can go up, go
/// down and be joined with the next.
fn controls(ui: &mut egui::Ui, can: (bool, bool, bool), joined: bool) -> Option<Act> {
    let mut act = None;
    let small = |text: &str| egui::Button::new(rt(text).size(14.0).color(pal().muted)).frame(false).min_size(vec2(18.0, CTL_H - 8.0));
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui.add(small("×")).on_hover_text(tx("Remove step")).clicked() {
            act = Some(Act::Remove);
        }
        ui.menu_button(rt("More").size(12.0).color(pal().muted), |ui| {
            ui.set_min_width(190.0);
            for (name, a, can) in [
                ("Move up", Act::Up, can.0),
                ("Move down", Act::Down, can.1),
                ("Add steps above it", Act::Above, true),
                ("Copy", Act::Copy, true),
                ("Press together with the next", Act::Join, can.2),
                ("Split up", Act::Split, joined),
            ] {
                if can && ui.button(tx(name)).clicked() {
                    act = Some(a);
                    ui.close_menu();
                }
            }
        });
        // Each keeps its place when there is nowhere to go, so that they line up from step to step.
        if ui.available_width() > 60.0 {
            if ui.add_enabled(can.1, small("↓")).on_hover_text(tx("Move down")).clicked() {
                act = Some(Act::Down);
            }
            if ui.add_enabled(can.0, small("↑")).on_hover_text(tx("Move up")).clicked() {
                act = Some(Act::Up);
            }
        }
    });
    act
}

fn time(ui: &mut egui::Ui, ms: &mut u32) -> bool {
    ui.add(egui::DragValue::new(ms).range(0..=LONGEST).suffix(" ms").speed(5.0)).changed()
}

fn heading(ui: &mut egui::Ui, step: &mut Step) -> bool {
    let say = |ui: &mut egui::Ui, text: &str| ui.label(rt(text).size(14.0).family(semibold()));
    match step {
        Step::Hold { ms } => {
            say(ui, "After holding for");
            time(ui, ms)
        }
        Step::Release { ms } => {
            say(ui, "On letting go after");
            time(ui, ms)
        }
        Step::Distance { percent } => {
            say(ui, "When pushed farther by");
            ui.add(egui::DragValue::new(percent).range(1..=100).suffix("%").speed(0.5)).changed()
        }
        _ => {
            say(ui, "On the next press");
            false
        }
    }
}

fn row(ui: &mut egui::Ui, cap: &mut Capture, step: &mut Step, sid: egui::Id, controls: &mut dyn FnMut(&mut egui::Ui, bool)) -> bool {
    let mut changed = false;
    let name = step_name(step);
    let hint = about(step);
    let title = |ui: &mut egui::Ui, name: &str| ui.label(rt(name).size(11.0).color(pal().accent).family(semibold()));
    if let Step::Do { actions } = step {
        let many = actions.len() > 1;
        let (mut gone, mut more) = (None, false);
        for (n, a) in actions.iter_mut().enumerate() {
            let aid = sid.with(("action", n));
            ui.horizontal(|ui| {
                if n > 0 {
                    ui.label(rt("+").color(pal().muted));
                }
                title(ui, editor::action_kind(a));
                changed |= match a {
                    // On lines of its own, below.
                    Action::Run { .. } => false,
                    Action::Set { index, mode } => {
                        let how = |m: SetMode| match m {
                            SetMode::Hold => "While held",
                            SetMode::Toggle => "There and back",
                            SetMode::Switch => "One way",
                        };
                        let picked = editor::set_combo(ui, index, aid.with("set"));
                        egui::ComboBox::from_id_salt(aid.with("mode")).width(120.0).selected_text(tx(how(*mode))).show_ui(ui, |ui| {
                            let tips = [(SetMode::Switch, "Stays in that set"), (SetMode::Toggle, "Pressing the same button again comes back"), (SetMode::Hold, "Comes back when you let go")];
                            tips.into_iter().any(|(m, tip)| ui.selectable_value(mode, m, tx(how(m))).on_hover_text(tx(tip)).changed())
                        }).inner.unwrap_or(false) || picked
                    }
                    _ => action_fields(ui, cap, a, aid),
                };
                if n == 0 {
                    if matches!(a, Action::Key { .. } | Action::Wheel { .. }) {
                        more = ui.add(egui::Button::new(rt("+").size(15.0).color(pal().accent)).frame(false)).on_hover_text(tx("Add another key pressed at the same time, like Ctrl + V")).clicked();
                    }
                    controls(ui, many);
                } else if ui.add(egui::Button::new(rt("×").color(pal().muted)).frame(false)).on_hover_text(tx("Remove")).clicked() {
                    gone = Some(n);
                }
            });
            if let Action::Run { command } = a {
                changed |= program(ui, command);
            }
            if let Action::Macro { steps } = a {
                ui.add_space(4.0);
                changed |= editor::macro_editor(ui, cap, steps, aid.with("macro"));
            }
        }
        if let Some(n) = gone {
            actions.remove(n);
            changed = true;
        } else if more {
            actions.push(Action::Key { vk: 0x56 });
            changed = true;
        }
        return changed;
    }
    ui.horizontal(|ui| {
        title(ui, name);
        changed |= match step {
            Step::Delay { ms } | Step::Pause { ms } | Step::PressTime { ms } => time(ui, ms),
            Step::MouseSpeed { percent } => ui.add(egui::DragValue::new(percent).range(1..=1000).suffix("%")).changed(),
            Step::Move { dir, speed } => {
                let mut moved = false;
                egui::ComboBox::from_id_salt(sid.with("dir")).width(76.0).selected_text(tx(format!("{dir:?}"))).show_ui(ui, |ui| {
                    for d in [MoveDir::Up, MoveDir::Down, MoveDir::Left, MoveDir::Right] {
                        moved |= ui.selectable_value(dir, d, tx(format!("{d:?}"))).changed();
                    }
                });
                moved | ui.add(egui::DragValue::new(speed).range(10..=20_000).suffix(" px/s").speed(10.0)).changed()
            }
            Step::Profile { name } => {
                let shown = if name.is_empty() {
                    rt("Choose…").color(pal().muted)
                } else if !cap.profile_names.contains(name) {
                    rt(tf!("{name} (missing)")).color(pal().danger)
                } else {
                    egui::RichText::new(name.as_str())
                };
                let mut picked = false;
                egui::ComboBox::from_id_salt(sid.with("profile")).width(150.0).selected_text(shown).show_ui(ui, |ui| {
                    for n in &cap.profile_names {
                        picked |= ui.selectable_value(name, n.clone(), n.as_str()).changed();
                    }
                });
                picked
            }
            _ => false,
        };
        controls(ui, false);
    });
    if !hint.is_empty() {
        ui.add(egui::Label::new(rt(hint).size(11.5).color(pal().faint)).wrap());
    }
    changed
}

fn program(ui: &mut egui::Ui, command: &mut String) -> bool {
    let (mut program, mut with) = split_command(command);
    fn field<'a>(text: &'a mut String, hint: &str) -> egui::TextEdit<'a> {
        egui::TextEdit::singleline(text).hint_text(tx(hint)).margin(egui::Margin::symmetric(8.0, 7.0))
    }
    let mut changed = false;
    ui.horizontal(|ui| {
        let room = (ui.available_width() - 78.0).max(80.0);
        changed |= ui.add(field(&mut program, "Program, file or URL").desired_width(room)).changed();
        if ui.add(ghost_button("Find")).on_hover_text(tx("Choose the program or file")).clicked() {
            if let Some(p) = platform::open_program_dialog(0) {
                program = p.display().to_string();
                changed = true;
            }
        }
    });
    changed |= ui.add(field(&mut with, "Arguments").desired_width(f32::INFINITY)).changed();
    if changed {
        *command = join_command(&program, &with);
    }
    changed
}

/// Everything a list can be made of, each a click away.
fn palette(ui: &mut egui::Ui, cap: &Capture) -> Option<Step> {
    let mut new = None;
    let one = |a: Action| Step::Do { actions: vec![a] };
    let first = |names: &[String]| names.first().cloned().unwrap_or_default();
    let chip = |text: &str| egui::Button::new(rt(text).size(12.5)).fill(pal().inset).stroke(Stroke::new(1.0_f32, pal().border)).rounding(Rounding::same(7.0)).min_size(vec2(0.0, 28.0));
    let groups: [(&str, Vec<(&str, Step)>); 4] = [
        ("Press", vec![
            ("Key", one(Action::Key { vk: 0x20 })),
            ("Mouse button", one(Action::Key { vk: 0x01 })),
            ("Mouse wheel", one(Action::Wheel { dir: WheelDir::Down })),
            ("Move the mouse", Step::Move { dir: MoveDir::Right, speed: 1400 }),
            ("Mouse speed", Step::MouseSpeed { percent: 50 }),
        ]),
        ("Time", vec![("Delay", Step::Delay { ms: 100 }), ("Pause", Step::Pause { ms: 100 }), ("Press time", Step::PressTime { ms: 100 })]),
        ("New part", vec![("Hold", Step::Hold { ms: 500 }), ("Release", Step::Release { ms: 0 }), ("Distance", Step::Distance { percent: 50 }), ("Cycle", Step::Cycle)]),
        ("Other", vec![
            ("Type text", one(Action::Text { text: String::new() })),
            ("Run program", one(Action::Run { command: String::new() })),
            ("Switch set", one(Action::Set { index: 1, mode: SetMode::Switch })),
            ("Load a profile", Step::Profile { name: first(&cap.profile_names) }),
            ("Saved macro", one(Action::MacroRef { name: first(&cap.macro_names) })),
            ("Quick macro (inline)", one(Action::Macro { steps: vec![MacroStep::Tap { vk: 0x20 }] })),
            ("On-screen keyboard", one(Action::Keyboard)),
        ]),
    ];
    section_title(ui, "Add a step");
    for (group, all) in groups {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(62.0, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(62.0);
                ui.label(rt(group).size(12.0).color(pal().muted));
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let other = group == "Other";
                for (name, step) in all {
                    let r = ui.add(chip(name));
                    let r = if about(&step).is_empty() { r } else { r.on_hover_text(tx(about(&step))) };
                    if r.clicked() {
                        new = Some(step);
                    }
                }
                if other {
                    // A menu's button, looking like the others.
                    let v = &mut ui.visuals_mut().widgets;
                    for w in [&mut v.inactive, &mut v.hovered, &mut v.active, &mut v.open] {
                        (w.weak_bg_fill, w.bg_stroke, w.rounding) = (pal().inset, Stroke::new(1.0_f32, pal().border), Rounding::same(7.0));
                    }
                    for (name, all) in [
                        ("Music / media", editor::MEDIA.map(|(vk, label)| (label, Action::Key { vk })).to_vec()),
                        ("Discord", vec![("Toggle mute", Action::Discord { what: DiscordKey::Mute }), ("Toggle deafen", Action::Discord { what: DiscordKey::Deafen })]),
                    ] {
                        ui.menu_button(rt(name).size(12.5), |ui| {
                            for (label, a) in all {
                                if ui.button(tx(label)).clicked() {
                                    new = Some(one(a));
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                }
            });
        });
        ui.add_space(2.0);
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_and_its_arguments_are_one_line() {
        for (program, with) in [("notepad", ""), ("notepad", "a b.txt"), (r"C:\Program Files\A\a.exe", "-x  -y "), (r"C:\Program Files\A\a.exe", ""), ("", "-x"), ("https://padloom.app", ""), ("a b", "\"c d\"")] {
            let line = join_command(program, with);
            assert_eq!(split_command(&line), (program.to_string(), with.to_string()), "{line}");
        }
        assert_eq!(join_command(r"C:\Program Files\A\a.exe", "-x"), r#""C:\Program Files\A\a.exe" -x"#);
        assert_eq!(split_command("\"unfinished path"), ("unfinished path".into(), String::new()));
    }

    #[test]
    fn steps_are_joined_and_split_up_again() {
        let key = |vk| Action::Key { vk };
        let one = |vk| Step::Do { actions: vec![key(vk)] };
        let mut steps = vec![one(1), one(2), Step::Cycle, one(3)];
        rejoin(&mut steps, 0, true);
        assert_eq!(steps, vec![Step::Do { actions: vec![key(1), key(2)] }, Step::Cycle, one(3)]);
        // Only what is pressed can be joined.
        rejoin(&mut steps, 0, true);
        assert_eq!(steps.len(), 3);
        rejoin(&mut steps, 0, false);
        assert_eq!(steps, vec![one(1), one(2), Step::Cycle, one(3)]);
    }

    #[test]
    fn a_list_is_said_in_a_few_words() {
        let key = |vk| Step::Do { actions: vec![Action::Key { vk }] };
        let mut a = Advanced { on: true, steps: vec![Step::Do { actions: vec![Action::Key { vk: 0x41 }, Action::Key { vk: 0x42 }] }, Step::Pause { ms: 5 }, key(0x43)], ..Default::default() };
        assert_eq!(summary(&a), "A + B, Pause, C");
        a.steps.extend([Step::Cycle, key(0x44), key(0x45)]);
        assert_eq!(summary(&a), "A + B, Pause, C, Cycle, D…");
        a.name = " Peek ".into();
        assert_eq!(summary(&a), "Peek");
        assert_eq!(editor::binding_summary(&Binding { adv: a, toggle: true, ..Default::default() }), "Peek  [toggle]");
    }
}
