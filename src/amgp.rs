//! AntiMicroX profile files (.amgp, "gamecontroller" root) import and export.
//!
//! Confirmed from a real AntiMicroX 2.24 file (configversion 19):
//!   - `<button index="N">` uses SDL GameController button numbers + 1 (index 3 = X, 5 = Back, 21 = Touchpad).
//!   - keyboard slot codes are Qt key codes (0x4f = O, 0x1000038 = F9).
//! Taken from AntiMicroX's format but not yet confirmed against a file: stick/trigger/dpad child element
//! names, mouse slot codes, turbo/toggle/set-select tags. Anything Padloom can't represent is reported, never
//! silently dropped.

use crate::model::*;

/// SDL_GameControllerButton order. AntiMicroX writes index = position + 1.
const SDL_BUTTONS: [Option<Btn>; 21] = [
    Some(Btn::A),
    Some(Btn::B),
    Some(Btn::X),
    Some(Btn::Y),
    Some(Btn::Back),
    Some(Btn::Guide),
    Some(Btn::Start),
    Some(Btn::LStick),
    Some(Btn::RStick),
    Some(Btn::LB),
    Some(Btn::RB),
    Some(Btn::DUp),
    Some(Btn::DDown),
    Some(Btn::DLeft),
    Some(Btn::DRight),
    Some(Btn::Misc1),
    None, // paddle 1
    None, // paddle 2
    None, // paddle 3
    None, // paddle 4
    Some(Btn::Touchpad),
];

fn sdl_index(b: Btn) -> usize {
    SDL_BUTTONS.iter().position(|x| *x == Some(b)).map(|i| i + 1).unwrap_or(0)
}

const QT_F1: u32 = 0x0100_0030;

/// (Windows VK, Qt key). The first entry for a Qt key is the one used on import.
const KEYMAP: &[(u16, u32)] = &[
    (0x20, 0x20),
    (0xBA, 0x3B),
    (0xBB, 0x3D),
    (0xBC, 0x2C),
    (0xBD, 0x2D),
    (0xBE, 0x2E),
    (0xBF, 0x2F),
    (0xC0, 0x60),
    (0xDB, 0x5B),
    (0xDC, 0x5C),
    (0xDD, 0x5D),
    (0xDE, 0x27),
    (0x1B, 0x0100_0000),
    (0x09, 0x0100_0001),
    (0x08, 0x0100_0003),
    (0x0D, 0x0100_0004),
    (0x2D, 0x0100_0006),
    (0x2E, 0x0100_0007),
    (0x13, 0x0100_0008),
    (0x2C, 0x0100_0009),
    (0x24, 0x0100_0010),
    (0x23, 0x0100_0011),
    (0x25, 0x0100_0012),
    (0x26, 0x0100_0013),
    (0x27, 0x0100_0014),
    (0x28, 0x0100_0015),
    (0x21, 0x0100_0016),
    (0x22, 0x0100_0017),
    (0x10, 0x0100_0020),
    (0xA0, 0x0100_0020),
    (0xA1, 0x0100_0020),
    (0x11, 0x0100_0021),
    (0xA2, 0x0100_0021),
    (0xA3, 0x0100_0021),
    (0x5B, 0x0100_0022),
    (0x5C, 0x0100_0022),
    (0x12, 0x0100_0023),
    (0xA4, 0x0100_0023),
    (0xA5, 0x0100_1103),
    (0x14, 0x0100_0024),
    (0x90, 0x0100_0025),
    (0x91, 0x0100_0026),
    (0x5D, 0x0100_0055),
    (0xAE, 0x0100_0070),
    (0xAD, 0x0100_0071),
    (0xAF, 0x0100_0072),
    (0xB3, 0x0100_0080),
    (0xB2, 0x0100_0081),
    (0xB1, 0x0100_0082),
    (0xB0, 0x0100_0083),
    (0xA6, 0x0100_0061),
    (0xA7, 0x0100_0062),
    (0x6A, 0x2A),
    (0x6B, 0x2B),
];

pub fn qt_to_vk(qt: u32) -> Option<u16> {
    match qt {
        0x30..=0x39 | 0x41..=0x5A => Some(qt as u16),
        0x61..=0x7A => Some((qt - 0x20) as u16),
        q if (QT_F1..QT_F1 + 24).contains(&q) => Some(0x70 + (q - QT_F1) as u16),
        _ => KEYMAP.iter().find(|(_, q)| *q == qt).map(|(v, _)| *v),
    }
}

/// Returns the Qt key and whether the conversion lost information (e.g. numpad → digit).
pub fn vk_to_qt(vk: u16) -> Option<(u32, bool)> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u32, false)),
        0x70..=0x87 => Some((QT_F1 + (vk - 0x70) as u32, false)),
        0x60..=0x69 => Some((0x30 + (vk - 0x60) as u32, true)),
        0x6D => Some((0x2D, true)),
        0x6E => Some((0x2E, true)),
        0x6F => Some((0x2F, true)),
        0xA1 | 0xA3 | 0x5C => KEYMAP.iter().find(|(v, _)| *v == vk).map(|(_, q)| (*q, true)),
        _ => KEYMAP.iter().find(|(v, _)| *v == vk).map(|(_, q)| (*q, false)),
    }
}

/// AntiMicroX mouse button codes: 1 left, 2 middle, 3 right, 4-7 wheel up/down/left/right, 8 back, 9 forward.
enum MouseOut {
    Key(u16),
    Wheel(WheelDir),
}

fn amx_mouse(code: u32) -> Option<MouseOut> {
    Some(match code {
        1 => MouseOut::Key(0x01),
        2 => MouseOut::Key(0x04),
        3 => MouseOut::Key(0x02),
        4 => MouseOut::Wheel(WheelDir::Up),
        5 => MouseOut::Wheel(WheelDir::Down),
        6 => MouseOut::Wheel(WheelDir::Left),
        7 => MouseOut::Wheel(WheelDir::Right),
        8 => MouseOut::Key(0x05),
        9 => MouseOut::Key(0x06),
        _ => return None,
    })
}

fn mouse_code_for_vk(vk: u16) -> u32 {
    match vk {
        0x01 => 1,
        0x04 => 2,
        0x02 => 3,
        0x05 => 8,
        _ => 9,
    }
}

fn wheel_code(d: WheelDir) -> u32 {
    match d {
        WheelDir::Up => 4,
        WheelDir::Down => 5,
        WheelDir::Left => 6,
        WheelDir::Right => 7,
    }
}

fn parse_num(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16).ok()
    } else {
        s.parse::<i64>().ok().and_then(|v| u32::try_from(v).ok())
    }
}

pub struct ImportResult {
    pub profile: Profile,
    pub controller_name: Option<String>,
    pub warnings: Vec<String>,
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn child_text(n: roxmltree::Node, name: &str) -> Option<String> {
    child(n, name).and_then(|c| c.text()).map(|t| t.trim().to_string())
}

fn child_num(n: roxmltree::Node, name: &str) -> Option<u32> {
    child_text(n, name).and_then(|t| parse_num(&t))
}

fn index_attr(n: roxmltree::Node) -> Option<u32> {
    n.attribute("index").and_then(parse_num)
}

/// A button of the file: what it does, and how fast a stick's mouse is when moving the mouse is
/// all there is to it.
#[derive(Default)]
struct ButtonParse {
    binding: Binding,
    mouse_only: bool,
    mouse_speed: Option<u32>,
}

/// One slot as a step. Those that aren't known, or have nothing like them here, are told of.
fn parse_slot(slot: roxmltree::Node, speed: [u32; 2], ctx: &str, warn: &mut Vec<String>) -> Option<Step> {
    let code = child_num(slot, "code").unwrap_or(0);
    let mode = child_text(slot, "mode").unwrap_or_else(|| "keyboard".into());
    let one = |a: Action| Some(Step::Do { actions: vec![a] });
    match mode.as_str() {
        "keyboard" => match qt_to_vk(code) {
            Some(vk) => one(Action::Key { vk }),
            None => {
                warn.push(format!("{ctx}: key code 0x{code:x} has no Windows equivalent, skipped"));
                None
            }
        },
        "mousebutton" => match amx_mouse(code) {
            Some(MouseOut::Key(vk)) => one(Action::Key { vk }),
            Some(MouseOut::Wheel(dir)) => one(Action::Wheel { dir }),
            None => {
                warn.push(format!("{ctx}: mouse button {code} skipped"));
                None
            }
        },
        "mousemovement" => {
            let dir = [MoveDir::Up, MoveDir::Down, MoveDir::Left, MoveDir::Right].get((code as usize).wrapping_sub(1)).copied()?;
            Some(Step::Move { dir, speed: speed[matches!(dir, MoveDir::Up | MoveDir::Down) as usize] })
        }
        "pause" => Some(Step::Pause { ms: code }),
        "delay" => Some(Step::Delay { ms: code }),
        "keypress" => Some(Step::PressTime { ms: code }),
        "hold" => Some(Step::Hold { ms: code }),
        "release" => Some(Step::Release { ms: code }),
        "distance" => Some(Step::Distance { percent: code.clamp(1, 100) }),
        "cycle" => Some(Step::Cycle),
        "mousespeedmod" => Some(Step::MouseSpeed { percent: code.clamp(1, 1000) }),
        "loadprofile" => {
            let name = profile_name_from_path(std::path::Path::new(&child_text(slot, "profile")?));
            warn.push(format!("{ctx}: changes to the profile \"{name}\", so import that one too"));
            Some(Step::Profile { name })
        }
        "setchange" => one(Action::Set { index: code.min(SET_COUNT as u32 - 1) as u8, mode: SetMode::Switch }),
        // Padloom wrote "text" itself for a time.
        "textentry" | "text" => one(Action::Text { text: child(slot, "text").and_then(|t| t.text()).unwrap_or_default().to_string() }),
        "execute" => {
            let path = child_text(slot, "path").unwrap_or_default();
            let args = child_text(slot, "arguments").unwrap_or_default();
            one(Action::Run { command: if args.is_empty() { format!("\"{path}\"") } else { format!("\"{path}\" {args}") } })
        }
        // Several pressed at once.
        "mix" => {
            let each = child(slot, "slots").into_iter().flat_map(|s| s.children()).filter(|c| c.has_tag_name("slot"));
            let mut together = Vec::new();
            for s in each {
                match parse_slot(s, speed, ctx, warn) {
                    Some(Step::Do { actions }) => together.extend(actions),
                    None => {}
                    _ => warn.push(format!("{ctx}: a slot that isn't a key can't be joined with others, skipped")),
                }
            }
            Some(Step::Do { actions: together }).filter(|s| *s != Step::Do { actions: Vec::new() })
        }
        other => {
            warn.push(format!("{ctx}: slot type \"{other}\" isn't supported, skipped"));
            None
        }
    }
}

/// `press_ms` is how long the file has a key pressed that isn't held.
fn parse_button(node: roxmltree::Node, press_ms: u32, ctx: &str, warn: &mut Vec<String>) -> ButtonParse {
    let mut out = ButtonParse { mouse_speed: child_num(node, "mousespeedx"), ..Default::default() };
    let b = &mut out.binding;
    let on = |name: &str| child_text(node, name).as_deref() == Some("true");
    let speed = ["mousespeedx", "mousespeedy"].map(|n| (child_num(node, n).unwrap_or(50) as f32 * SPEED_SCALE).clamp(10.0, 20_000.0) as u32);
    let slots = child(node, "slots").into_iter().flat_map(|s| s.children()).filter(|c| c.has_tag_name("slot"));
    let mut steps: Vec<Step> = slots.filter_map(|s| parse_slot(s, speed, ctx, warn)).collect();
    out.mouse_only = !steps.is_empty() && steps.iter().all(|s| matches!(s, Step::Move { .. }));

    b.toggle = on("toggle");
    // Padloom wrote "turbo" itself for a time.
    if on("useturbo") || on("turbo") {
        b.turbo = true;
        if let Some(ms) = child_num(node, "turbointerval").filter(|v| *v > 0) {
            b.turbo_gap_ms = ms.max(2);
        }
        b.adv.pace = match child_text(node, "turbomode").as_deref() {
            Some("gradient") => Pace::Longer,
            Some("pulse") => Pace::Faster,
            _ => Pace::Steady,
        };
    }
    if on("cycleresetactive") {
        b.adv.reset = true;
        b.adv.reset_ms = child_num(node, "cycleresetinterval").filter(|v| *v > 0).unwrap_or(b.adv.reset_ms);
    }
    b.adv.name = child_text(node, "actionname").unwrap_or_default();
    b.adv.press_ms = press_ms;
    if let Some(sel) = child_num(node, "setselect").filter(|v| *v >= 1) {
        let mode = match child_text(node, "setselectcondition").as_deref() {
            Some("while-held") => SetMode::Hold,
            Some("two-way") => SetMode::Toggle,
            _ => SetMode::Switch,
        };
        // It is for every press, so for each turn of a cycle.
        let set = Step::Do { actions: vec![Action::Set { index: (sel - 1).min(SET_COUNT as u32 - 1) as u8, mode }] };
        let turns: Vec<&[Step]> = steps.split(|s| *s == Step::Cycle).collect();
        steps = turns.iter().map(|t| [t, std::slice::from_ref(&set)].concat()).collect::<Vec<_>>().join(&Step::Cycle);
    }
    // Keys and the like one after the other are an ordinary rebind; anything more is one of steps.
    if b.adv.pace == Pace::Steady && b.adv.name.is_empty() && steps.iter().all(|s| matches!(s, Step::Do { .. })) {
        b.actions = steps.into_iter().flat_map(|s| if let Step::Do { actions } = s { actions } else { Vec::new() }).collect();
        b.adv = Advanced::default();
    } else {
        b.adv.on = true;
        b.adv.steps = steps;
    }
    out
}

/// AntiMicroX axis values are SDL raw units (0..32767).
fn axis_frac(v: u32) -> f32 {
    (v as f32 / 32767.0).clamp(0.0, 1.0)
}

/// AntiMicroX mouse speed setting (default 50) to Padloom px/s. Scale chosen so the defaults match (50 → 1400).
const SPEED_SCALE: f32 = 28.0;

pub fn import(xml: &str, fallback_name: &str) -> Result<ImportResult, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Not a valid XML file: {e}"))?;
    let root = doc.root_element();
    match root.tag_name().name() {
        "gamecontroller" => {}
        "joystick" => return Err("This is a raw joystick profile. Only game controller profiles (.gamecontroller.amgp) can be imported.".into()),
        other => return Err(format!("Not an AntiMicroX profile (root element <{other}>)")),
    }
    let mut warnings = Vec::new();
    let mut profile = Profile { name: fallback_name.to_string(), ..Default::default() };
    let controller_name = child_text(root, "sdlname");

    let press_ms = child_num(root, "keyPressTime").filter(|v| *v > 0).unwrap_or(100);

    let Some(sets) = child(root, "sets") else { return Ok(ImportResult { profile, controller_name, warnings }) };
    for set_node in sets.children().filter(|c| c.has_tag_name("set")) {
        let Some(si) = index_attr(set_node).and_then(|i| i.checked_sub(1)).map(|i| i as usize) else { continue };
        if si >= SET_COUNT {
            warnings.push(format!("Set {} is beyond Padloom's {SET_COUNT} sets, skipped", si + 1));
            continue;
        }
        let set = &mut profile.sets[si];
        if let Some(n) = child_text(set_node, "name") {
            set.name = n;
        }
        for el in set_node.children().filter(|c| c.is_element()) {
            let idx = index_attr(el).unwrap_or(0);
            match el.tag_name().name() {
                "button" => {
                    let btn = idx.checked_sub(1).and_then(|i| SDL_BUTTONS.get(i as usize).copied().flatten());
                    let ctx = format!("Set {} button {idx}", si + 1);
                    match btn {
                        Some(b) => {
                            let p = parse_button(el, press_ms, &ctx, &mut warnings);
                            if !p.binding.is_empty() {
                                set.buttons.insert(b, p.binding);
                            }
                        }
                        None => warnings.push(format!("{ctx}: no matching button (paddles aren't supported), skipped")),
                    }
                }
                "dpad" => {
                    for db in el.children().filter(|c| c.has_tag_name("dpadbutton")) {
                        let dir = match index_attr(db) {
                            Some(1) => Btn::DUp,
                            Some(2) => Btn::DRight,
                            Some(4) => Btn::DDown,
                            Some(8) => Btn::DLeft,
                            other => {
                                warnings.push(format!("Set {} d-pad diagonal {:?} skipped", si + 1, other));
                                continue;
                            }
                        };
                        let p = parse_button(db, press_ms, &format!("Set {} d-pad", si + 1), &mut warnings);
                        if !p.binding.is_empty() {
                            set.buttons.insert(dir, p.binding);
                        }
                    }
                }
                "trigger" => {
                    let side = match idx {
                        1 => Side::Left,
                        2 => Side::Right,
                        _ => continue,
                    };
                    let t = &mut set.triggers[side.idx()];
                    if let Some(dz) = child_num(el, "deadZone") {
                        t.threshold = axis_frac(dz).clamp(0.05, 0.95);
                    }
                    for tb in el.children().filter(|c| c.has_tag_name("triggerbutton") || c.has_tag_name("axisbutton")) {
                        if index_attr(tb) == Some(1) && el.children().any(|c| (c.has_tag_name("triggerbutton") || c.has_tag_name("axisbutton")) && index_attr(c) == Some(2)) {
                            continue;
                        }
                        let p = parse_button(tb, press_ms, &format!("Set {} trigger {idx}", si + 1), &mut warnings);
                        if !p.binding.is_empty() {
                            t.binding = p.binding;
                        }
                    }
                }
                "stick" => {
                    let side = match idx {
                        1 => Side::Left,
                        2 => Side::Right,
                        _ => continue,
                    };
                    let s = &mut set.sticks[side.idx()];
                    if let Some(v) = child_num(el, "deadZone") {
                        s.deadzone = axis_frac(v).min(0.6);
                    }
                    if let Some(v) = child_num(el, "maxZone") {
                        s.outer = axis_frac(v).max(s.deadzone + 0.05);
                    }
                    if let Some(v) = child_num(el, "diagonalRange") {
                        s.diagonal = (v as f32).clamp(0.0, 90.0);
                        s.eight_way = v > 0;
                    }
                    let mut mouse_speed = None;
                    let (mut any_mouse, mut any_keys) = (false, false);
                    for sb in el.children().filter(|c| c.has_tag_name("stickbutton")) {
                        let di = index_attr(sb).unwrap_or(0);
                        let ctx = format!("Set {} stick {idx} direction {di}", si + 1);
                        let p = parse_button(sb, press_ms, &ctx, &mut warnings);
                        if p.mouse_only {
                            any_mouse = true;
                            mouse_speed = p.mouse_speed.or(mouse_speed);
                        }
                        if p.binding.is_empty() || p.mouse_only && matches!(di, 2 | 4 | 6 | 8) {
                            continue;
                        }
                        let slot = match di {
                            1 => &mut s.up,
                            3 => &mut s.right,
                            5 => &mut s.down,
                            7 => &mut s.left,
                            _ => {
                                warnings.push(format!("{ctx}: diagonal bindings aren't supported, skipped"));
                                continue;
                            }
                        };
                        *slot = p.binding;
                        any_keys |= !p.mouse_only;
                    }
                    if let Some(c) = child_text(el, "mouseacceleration") {
                        s.curve = match c.as_str() {
                            "linear" => Curve::Linear,
                            "cubic" => Curve::Cubic,
                            "precision" => Curve::Precision,
                            c if c.starts_with("easing") => Curve::EaseInOut,
                            _ => Curve::Quadratic,
                        };
                    }
                    // A stick that only moves the mouse does so as a whole; with keys on some of its
                    // directions, the others each move it as a step.
                    if any_mouse && !any_keys {
                        for d in [&mut s.up, &mut s.right, &mut s.down, &mut s.left] {
                            *d = Binding::default();
                        }
                        if let Some(sp) = mouse_speed {
                            s.sensitivity = (sp as f32 * SPEED_SCALE).clamp(100.0, 6000.0);
                        }
                    }
                    s.mode = if any_mouse && !any_keys {
                        if child_text(el, "mousemode").as_deref() == Some("spring") { StickMode::Spring } else { StickMode::Mouse }
                    } else if any_keys {
                        StickMode::Keys
                    } else {
                        StickMode::Off
                    };
                }
                "names" | "name" | "vdpad" => {}
                other => warnings.push(format!("Set {}: <{other}> isn't supported, skipped", si + 1)),
            }
        }
    }
    profile.normalize();
    Ok(ImportResult { profile, controller_name, warnings })
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

struct Writer<'a> {
    out: String,
    warnings: Vec<String>,
    macros: &'a [MacroDef],
}

impl Writer<'_> {
    fn line(&mut self, depth: usize, s: &str) {
        for _ in 0..depth {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn slot(&mut self, d: usize, code: u32, mode: &str, extra: &str) {
        self.line(d, "<slot>");
        self.line(d + 1, &format!("<code>0x{code:x}</code>"));
        self.line(d + 1, &format!("<mode>{mode}</mode>"));
        if !extra.is_empty() {
            self.line(d + 1, extra);
        }
        self.line(d, "</slot>");
    }

    fn action_slots(&mut self, d: usize, actions: &[Action], ctx: &str) -> Option<(u8, SetMode)> {
        let mut set_sel = None;
        for a in actions {
            match a {
                Action::Key { vk } if crate::keys::is_mouse(*vk) => self.slot(d, mouse_code_for_vk(*vk), "mousebutton", ""),
                Action::Key { vk } => match vk_to_qt(*vk) {
                    Some((qt, lossy)) => {
                        if lossy {
                            self.warnings.push(format!("{ctx}: {} exported as the closest AntiMicroX key", crate::keys::name(*vk)));
                        }
                        self.slot(d, qt, "keyboard", "");
                    }
                    None => self.warnings.push(format!("{ctx}: {} has no AntiMicroX key code, skipped", crate::keys::name(*vk))),
                },
                Action::Wheel { dir } => self.slot(d, wheel_code(*dir), "mousebutton", ""),
                Action::Text { text } => self.slot(d, 0, "textentry", &format!("<text>{}</text>", esc(text))),
                Action::Run { command } => {
                    let (path, with) = crate::keys::split_command(command);
                    let with = if with.is_empty() { with } else { format!("<arguments>{}</arguments>", esc(&with)) };
                    self.slot(d, 0, "execute", &format!("<path>{}</path>{with}", esc(&path)));
                }
                Action::Keyboard => self.warnings.push(format!("{ctx}: AntiMicroX has no on-screen keyboard, skipped")),
                Action::Discord { what } => self.action_slots(d, &[Action::Macro { steps: what.steps() }], ctx).map_or((), |_| ()),
                Action::MacroRef { name } => match self.macros.iter().find(|m| &m.name == name).map(|m| m.steps.clone()) {
                    Some(steps) => self.action_slots(d, &[Action::Macro { steps }], ctx).map_or((), |_| ()),
                    None => self.warnings.push(format!("{ctx}: saved macro \"{name}\" not found, skipped")),
                },
                Action::Macro { steps } => {
                    let (steps, open_ended) = unroll_steps(steps);
                    if open_ended && !self.warnings.iter().any(|w| w.starts_with(&format!("{ctx}: repeat"))) {
                        self.warnings.push(format!("{ctx}: repeat sections that run while held or until stopped can't be exported; their steps are written once"));
                    }
                    for s in &steps {
                        match s {
                            MacroStep::Tap { vk } | MacroStep::Down { vk } => {
                                if crate::keys::is_mouse(*vk) {
                                    self.slot(d, mouse_code_for_vk(*vk), "mousebutton", "");
                                } else if let Some((qt, _)) = vk_to_qt(*vk) {
                                    self.slot(d, qt, "keyboard", "");
                                }
                                if matches!(s, MacroStep::Tap { .. }) {
                                    self.slot(d, 15, "pause", "");
                                }
                            }
                            MacroStep::Up { .. } => {}
                            MacroStep::Wait { ms } => self.slot(d, *ms, "pause", ""),
                            MacroStep::Wheel { dir, .. } => self.slot(d, wheel_code(*dir), "mousebutton", ""),
                            MacroStep::Text { text } => self.slot(d, 0, "textentry", &format!("<text>{}</text>", esc(text))),
                            MacroStep::Move { .. } => self.warnings.push(format!("{ctx}: macro mouse moves can't be exported, skipped")),
                            MacroStep::RepeatStart { .. } | MacroStep::RepeatEnd | MacroStep::Note { .. } => {}
                        }
                    }
                    self.warnings.push(format!("{ctx}: macro exported approximately"));
                }
                Action::MouseMove { .. } => self.warnings.push(format!("{ctx}: one-shot mouse move can't be exported, skipped")),
                Action::Set { index, mode } => set_sel = Some((*index, *mode)),
            }
        }
        set_sel
    }

    /// The steps of an advanced rebind, and the set it goes to when that isn't for good: only a
    /// whole button can do that there.
    fn step_slots(&mut self, d: usize, steps: &[Step], ctx: &str) -> Option<(u8, SetMode)> {
        let mut set_sel: Option<(u8, SetMode)> = None;
        for s in steps {
            match s {
                Step::Do { actions } => {
                    let (sets, others): (Vec<Action>, Vec<Action>) = actions.iter().cloned().partition(|a| matches!(a, Action::Set { .. }));
                    let simple = |a: &Action| matches!(a, Action::Key { .. } | Action::Wheel { .. } | Action::Text { .. } | Action::Run { .. });
                    if others.len() > 1 && others.iter().all(simple) {
                        self.line(d, "<slot>");
                        self.line(d + 1, "<slots>");
                        self.action_slots(d + 2, &others, ctx);
                        self.line(d + 1, "</slots>");
                        self.line(d + 1, "<mode>mix</mode>");
                        self.line(d, "</slot>");
                    } else {
                        self.action_slots(d, &others, ctx);
                    }
                    for a in sets {
                        match a {
                            Action::Set { index, mode: SetMode::Switch } => self.slot(d, index as u32, "setchange", ""),
                            Action::Set { index, mode } if set_sel.is_none_or(|s| s == (index, mode)) => set_sel = Some((index, mode)),
                            _ => self.warnings.push(format!("{ctx}: AntiMicroX can only change to one set from a button, skipped")),
                        }
                    }
                }
                Step::Move { dir, .. } => self.slot(d, *dir as u32 + 1, "mousemovement", ""),
                Step::MouseSpeed { percent } => self.slot(d, *percent, "mousespeedmod", ""),
                Step::Profile { name } => {
                    self.slot(d, 0, "loadprofile", &format!("<profile>{}.gamecontroller.amgp</profile>", esc(name)));
                    self.warnings.push(format!("{ctx}: changes to the profile \"{name}\". Export that one too and choose its file in AntiMicroX"));
                }
                Step::Delay { ms } => self.slot(d, *ms, "delay", ""),
                Step::Pause { ms } => self.slot(d, *ms, "pause", ""),
                Step::PressTime { ms } => self.slot(d, *ms, "keypress", ""),
                Step::Hold { ms } => self.slot(d, *ms, "hold", ""),
                Step::Release { ms } => self.slot(d, *ms, "release", ""),
                Step::Distance { percent } => self.slot(d, *percent, "distance", ""),
                Step::Cycle => self.slot(d, 0, "cycle", ""),
            }
        }
        set_sel
    }

    /// What goes with an advanced rebind besides its steps.
    fn step_settings(&mut self, d: usize, b: &Binding, ctx: &str) {
        let a = &b.adv;
        match a.pace {
            Pace::Longer if b.turbo => self.line(d, "<turbomode>gradient</turbomode>"),
            Pace::Faster if b.turbo => self.line(d, "<turbomode>pulse</turbomode>"),
            _ => {}
        }
        if a.reset {
            self.line(d, "<cycleresetactive>true</cycleresetactive>");
            self.line(d, &format!("<cycleresetinterval>{}</cycleresetinterval>", a.reset_ms));
        }
        if !a.name.trim().is_empty() {
            self.line(d, &format!("<actionname>{}</actionname>", esc(a.name.trim())));
        }
        // It has one speed for going sideways and one for up and down.
        for (tag, sideways) in [("mousespeedx", true), ("mousespeedy", false)] {
            let all: Vec<u32> = a.steps.iter().filter_map(|s| if let Step::Move { dir, speed } = s { (matches!(dir, MoveDir::Left | MoveDir::Right) == sideways).then_some(*speed) } else { None }).collect();
            if let Some(first) = all.first() {
                self.line(d, &format!("<{tag}>{}</{tag}>", (*first as f32 / SPEED_SCALE).round().max(1.0) as u32));
                if all.iter().any(|s| s != first) {
                    self.warnings.push(format!("{ctx}: every mouse move of a button is as fast as its first one in AntiMicroX"));
                }
            }
        }
    }

    fn button(&mut self, d: usize, open: &str, close: &str, b: &Binding, ctx: &str) {
        if b.is_empty() {
            return;
        }
        self.line(d, open);
        if b.toggle {
            self.line(d + 1, "<toggle>true</toggle>");
        }
        if b.turbo {
            self.line(d + 1, "<useturbo>true</useturbo>");
            self.line(d + 1, &format!("<turbointerval>{}</turbointerval>", if b.turbo_gap { b.turbo_gap_ms.max(2) } else { 2 }));
        }
        if b.adv.on {
            self.step_settings(d + 1, b, ctx);
        }
        self.line(d + 1, "<slots>");
        let mut set_sel = if b.adv.on { self.step_slots(d + 2, &b.adv.steps, ctx) } else { self.action_slots(d + 2, &b.actions, ctx) };
        if !b.adv.on && !b.hold_actions.is_empty() {
            self.slot(d + 2, b.hold_ms, "hold", "");
            set_sel = set_sel.or(self.action_slots(d + 2, &b.hold_actions, ctx));
        }
        self.line(d + 1, "</slots>");
        if let Some((idx, mode)) = set_sel {
            let cond = match mode {
                SetMode::Hold => "while-held",
                SetMode::Toggle => "two-way",
                SetMode::Switch => "one-way",
            };
            self.line(d + 1, &format!("<setselect>{}</setselect>", idx + 1));
            self.line(d + 1, &format!("<setselectcondition>{cond}</setselectcondition>"));
        }
        self.line(d, close);
    }
}

pub struct ExportResult {
    pub xml: String,
    pub warnings: Vec<String>,
}

pub fn export(p: &Profile, controller_name: Option<&str>, macros: &[MacroDef]) -> ExportResult {
    let mut w = Writer { out: String::new(), warnings: Vec::new(), macros };
    w.line(0, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    w.line(0, "<gamecontroller configversion=\"19\" appversion=\"2.24\">");
    w.line(1, "<!--Exported by Padloom-->");
    if let Some(n) = controller_name {
        w.line(1, &format!("<sdlname>{}</sdlname>", esc(n)));
    }
    if !p.easy.is_off() {
        w.warnings.push("AntiMicroX has nothing like one-handed play or press-once buttons, skipped".into());
    }
    // How long it presses what isn't held is one time for the whole file there.
    let mut pad = p.clone();
    pad.sets.iter_mut().for_each(|s| s.keys.clear());
    let mut times: Vec<u32> = crate::bundle::bindings_mut(&mut pad).into_iter().filter(|b| b.adv.on).map(|b| b.adv.press_ms).collect();
    times.dedup();
    if let Some(ms) = times.first().filter(|_| times.iter().any(|t| *t != 100)) {
        w.line(1, &format!("<keyPressTime>{ms}</keyPressTime>"));
        if times.len() > 1 {
            w.warnings.push(format!("AntiMicroX has one press time for all buttons, so all of them have {ms} ms"));
        }
    }
    w.line(1, "<names/>");
    w.line(1, "<sets>");
    for (si, set) in p.sets.iter().enumerate() {
        let empty = set.buttons.values().all(|b| b.is_empty())
            && set.triggers.iter().all(|t| t.binding.is_empty() && t.full_binding.is_empty())
            && set.sticks.iter().all(|s| s.mode == StickMode::Off)
            && set.name.is_empty();
        if empty {
            continue;
        }
        w.line(2, &format!("<set index=\"{}\">", si + 1));
        if !set.name.is_empty() {
            w.line(3, &format!("<name>{}</name>", esc(&set.name)));
        }
        for (side, s) in set.sticks.iter().enumerate() {
            if s.mode == StickMode::Off {
                continue;
            }
            let ctx = format!("Set {} stick {}", si + 1, side + 1);
            w.line(3, &format!("<stick index=\"{}\">", side + 1));
            w.line(4, &format!("<deadZone>{}</deadZone>", (s.deadzone * 32767.0).round() as u32));
            w.line(4, &format!("<maxZone>{}</maxZone>", (s.outer * 32767.0).round() as u32));
            w.line(4, &format!("<diagonalRange>{}</diagonalRange>", if s.eight_way { s.diagonal.round() as u32 } else { 0 }));
            match s.mode {
                StickMode::Keys => {
                    for (di, b) in [(1, &s.up), (3, &s.right), (5, &s.down), (7, &s.left)] {
                        w.button(4, &format!("<stickbutton index=\"{di}\">"), "</stickbutton>", b, &ctx);
                    }
                }
                StickMode::Mouse | StickMode::Spring => {
                    if s.mode == StickMode::Spring {
                        w.line(4, "<mousemode>spring</mousemode>");
                        w.warnings.push(format!("{ctx}: spring radius isn't exported"));
                    }
                    let curve = match s.curve {
                        Curve::Linear => "linear",
                        Curve::Quadratic => "quadratic",
                        Curve::Cubic => "cubic",
                        Curve::EaseInOut => "easing-quadratic",
                        Curve::Precision => "precision",
                    };
                    let speed = (s.sensitivity / SPEED_SCALE).round().max(1.0) as u32;
                    for (di, code) in [(1u32, 1u32), (3, 4), (5, 2), (7, 3)] {
                        w.line(4, &format!("<stickbutton index=\"{di}\">"));
                        w.line(5, &format!("<mousespeedx>{speed}</mousespeedx>"));
                        w.line(5, &format!("<mousespeedy>{speed}</mousespeedy>"));
                        w.line(5, &format!("<mouseacceleration>{curve}</mouseacceleration>"));
                        w.line(5, "<slots>");
                        w.slot(6, code, "mousemovement", "");
                        w.line(5, "</slots>");
                        w.line(4, "</stickbutton>");
                    }
                }
                StickMode::Scroll => {
                    for (di, dir) in [(1, WheelDir::Up), (3, WheelDir::Right), (5, WheelDir::Down), (7, WheelDir::Left)] {
                        let b = Binding { actions: vec![Action::Wheel { dir }], ..Default::default() };
                        w.button(4, &format!("<stickbutton index=\"{di}\">"), "</stickbutton>", &b, &ctx);
                    }
                    w.warnings.push(format!("{ctx}: scroll speed isn't exported"));
                }
                StickMode::Flick | StickMode::Radial => w.warnings.push(format!("{ctx}: flick stick and radial menus aren't exported")),
                StickMode::Off => {}
            }
            w.line(3, "</stick>");
        }
        for (side, t) in set.triggers.iter().enumerate() {
            let ctx = format!("Set {} trigger {}", si + 1, side + 1);
            if !t.full_binding.is_empty() {
                w.warnings.push(format!("{ctx}: full-pull stage isn't exported"));
            }
            if t.binding.is_empty() {
                continue;
            }
            w.line(3, &format!("<trigger index=\"{}\">", side + 1));
            w.line(4, &format!("<deadZone>{}</deadZone>", (t.threshold * 32767.0).round() as u32));
            w.line(4, "<throttle>positivehalf</throttle>");
            w.button(4, "<triggerbutton index=\"2\">", "</triggerbutton>", &t.binding, &ctx);
            w.line(3, "</trigger>");
        }
        let dpad: Vec<(u32, &Binding)> = [(1, Btn::DUp), (2, Btn::DRight), (4, Btn::DDown), (8, Btn::DLeft)]
            .into_iter()
            .filter_map(|(i, b)| set.button(b).map(|x| (i, x)))
            .collect();
        if !dpad.is_empty() {
            w.line(3, "<dpad index=\"1\">");
            for (i, b) in dpad {
                w.button(4, &format!("<dpadbutton index=\"{i}\">"), "</dpadbutton>", b, &format!("Set {} d-pad", si + 1));
            }
            w.line(3, "</dpad>");
        }
        let mut buttons: Vec<(usize, &Binding)> = set
            .buttons
            .iter()
            .filter(|(b, x)| !x.is_empty() && !matches!(b, Btn::DUp | Btn::DDown | Btn::DLeft | Btn::DRight))
            .map(|(b, x)| (sdl_index(*b), x))
            .collect();
        buttons.sort_by_key(|(i, _)| *i);
        for (i, b) in buttons {
            w.button(3, &format!("<button index=\"{i}\">"), "</button>", b, &format!("Set {} button {i}", si + 1));
        }
        w.line(2, "</set>");
    }
    w.line(1, "</sets>");
    w.line(0, "</gamecontroller>");
    let mut warnings = w.warnings;
    warnings.dedup();
    ExportResult { xml: w.out, warnings }
}

/// "rlps5.gamecontroller.amgp" -> "rlps5".
pub fn profile_name_from_path(path: &std::path::Path) -> String {
    let stem = path.file_name().and_then(|s| s.to_str()).unwrap_or("Imported");
    let stem = stem.strip_suffix(".amgp").unwrap_or(stem);
    let stem = stem.strip_suffix(".gamecontroller").or_else(|| stem.strip_suffix(".joystick")).unwrap_or(stem);
    if stem.trim().is_empty() { "Imported".into() } else { stem.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unroll_expands_fixed_repeats_and_flags_open_ended() {
        let s = |vk| MacroStep::Tap { vk };
        let steps = vec![s(1), MacroStep::RepeatStart { times: 2 }, s(2), MacroStep::RepeatStart { times: 3 }, s(3), MacroStep::RepeatEnd, MacroStep::RepeatEnd, s(4)];
        let (out, open) = unroll_steps(&steps);
        assert!(!open);
        let vks: Vec<u16> = out.iter().map(|x| if let MacroStep::Tap { vk } = x { *vk } else { 0 }).collect();
        assert_eq!(vks, vec![1, 2, 3, 3, 3, 2, 3, 3, 3, 4]);
        let (out, open) = unroll_steps(&[MacroStep::RepeatStart { times: 0 }, s(5), MacroStep::RepeatEnd]);
        assert!(open);
        assert_eq!(out, vec![s(5)]);
    }

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gamecontroller configversion="19" appversion="2.24">
    <sdlname>PS5 Controller</sdlname>
    <guid>030000004c050000e60c000000016800</guid>
    <names/>
    <sets>
        <set index="1">
            <trigger index="1"><throttle>positivehalf</throttle></trigger>
            <trigger index="2"><throttle>positivehalf</throttle></trigger>
            <button index="3"><slots><slot><code>0x4f</code><mode>keyboard</mode></slot></slots></button>
            <button index="5"><slots><slot><code>0x1000038</code><mode>keyboard</mode></slot></slots></button>
            <button index="21"><slots><slot><code>0x49</code><mode>keyboard</mode></slot></slots></button>
        </set>
    </sets>
</gamecontroller>"#;

    fn key(b: &Binding) -> u16 {
        match b.actions.as_slice() {
            [Action::Key { vk }] => *vk,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn imports_real_antimicrox_file() {
        let r = import(SAMPLE, "rlps5").unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(r.controller_name.as_deref(), Some("PS5 Controller"));
        let s = &r.profile.sets[0];
        assert_eq!(key(&s.buttons[&Btn::X]), 0x4F);
        assert_eq!(key(&s.buttons[&Btn::Back]), 0x78);
        assert_eq!(key(&s.buttons[&Btn::Touchpad]), 0x49);
        assert_eq!(s.buttons.len(), 3);
    }

    #[test]
    fn export_then_import_round_trips() {
        let mut p = Profile { name: "rt".into(), ..Default::default() };
        let k = |vk| Binding { actions: vec![Action::Key { vk }], ..Default::default() };
        p.sets[0].buttons.insert(Btn::A, k(0x20));
        p.sets[0].buttons.insert(Btn::Touchpad, k(0x49));
        p.sets[0].buttons.insert(Btn::DUp, k(0x26));
        p.sets[0].buttons.insert(Btn::RB, Binding { turbo: true, ..k(0x01) });
        p.sets[0].buttons.insert(Btn::LB, Binding { actions: vec![Action::Set { index: 1, mode: SetMode::Hold }], ..Default::default() });
        p.sets[0].triggers[1].binding = k(0x11);
        p.sets[0].sticks[0].mode = StickMode::Keys;
        p.sets[0].sticks[0].up = k(0x57);
        p.sets[0].sticks[1].mode = StickMode::Mouse;
        p.sets[1].buttons.insert(Btn::B, k(0x70 + 8));
        let ex = export(&p, Some("PS5 Controller"), &[]);
        let back = import(&ex.xml, "rt").unwrap();
        assert!(back.warnings.is_empty(), "{:?}\n{}", back.warnings, ex.xml);
        let s = &back.profile.sets[0];
        assert_eq!(key(&s.buttons[&Btn::A]), 0x20);
        assert_eq!(key(&s.buttons[&Btn::Touchpad]), 0x49);
        assert_eq!(key(&s.buttons[&Btn::DUp]), 0x26);
        assert!(s.buttons[&Btn::RB].turbo);
        assert_eq!(s.buttons[&Btn::LB].actions, vec![Action::Set { index: 1, mode: SetMode::Hold }]);
        assert_eq!(key(&s.triggers[1].binding), 0x11);
        assert_eq!(s.sticks[0].mode, StickMode::Keys);
        assert_eq!(key(&s.sticks[0].up), 0x57);
        assert_eq!(s.sticks[1].mode, StickMode::Mouse);
        assert_eq!(key(&back.profile.sets[1].buttons[&Btn::B]), 0x78);
    }

    /// A file with one button of these slots and settings.
    fn one_button(inside: &str) -> String {
        format!("<gamecontroller configversion=\"19\"><keyPressTime>80</keyPressTime><sets><set index=\"1\"><button index=\"1\">{inside}</button></set></sets></gamecontroller>")
    }

    fn slot(mode: &str, code: &str) -> String {
        format!("<slot><code>{code}</code><mode>{mode}</mode></slot>")
    }

    #[test]
    fn every_kind_of_slot_is_a_step() {
        let slots = [
            slot("keyboard", "0x41"),
            format!("<slot><slots>{}{}</slots><mode>mix</mode></slot>", slot("keyboard", "0x1000021"), slot("keyboard", "0x56")),
            slot("mousemovement", "4"),
            slot("mousemovement", "1"),
            slot("mousespeedmod", "40"),
            slot("delay", "10"),
            slot("pause", "20"),
            slot("keypress", "30"),
            slot("hold", "40"),
            slot("release", "50"),
            slot("distance", "60"),
            slot("cycle", "0"),
            slot("setchange", "2"),
            "<slot><text>hi &amp; bye</text><mode>textentry</mode></slot>".into(),
            "<slot><path>C:/a b/c.exe</path><arguments>-x 1</arguments><mode>execute</mode></slot>".into(),
            "<slot><profile>C:/p/Other one.gamecontroller.amgp</profile><mode>loadprofile</mode></slot>".into(),
        ]
        .concat();
        let xml = one_button(&format!("<useturbo>true</useturbo><turbointerval>90</turbointerval><turbomode>gradient</turbomode><cycleresetactive>true</cycleresetactive><cycleresetinterval>1500</cycleresetinterval><actionname>Peek</actionname><mousespeedx>10</mousespeedx><mousespeedy>20</mousespeedy><slots>{slots}</slots>"));
        let r = import(&xml, "x").unwrap();
        assert_eq!(r.warnings, ["Set 1 button 1: changes to the profile \"Other one\", so import that one too"]);
        let b = &r.profile.sets[0].buttons[&Btn::A];
        let one = |a| Step::Do { actions: vec![a] };
        let k = |vk| Action::Key { vk };
        let steps = vec![
            one(k(0x41)),
            Step::Do { actions: vec![k(0x11), k(0x56)] },
            Step::Move { dir: MoveDir::Right, speed: 280 },
            Step::Move { dir: MoveDir::Up, speed: 560 },
            Step::MouseSpeed { percent: 40 },
            Step::Delay { ms: 10 },
            Step::Pause { ms: 20 },
            Step::PressTime { ms: 30 },
            Step::Hold { ms: 40 },
            Step::Release { ms: 50 },
            Step::Distance { percent: 60 },
            Step::Cycle,
            one(Action::Set { index: 2, mode: SetMode::Switch }),
            one(Action::Text { text: "hi & bye".into() }),
            one(Action::Run { command: "\"C:/a b/c.exe\" -x 1".into() }),
            Step::Profile { name: "Other one".into() },
        ];
        assert_eq!(b.adv, Advanced { on: true, name: "Peek".into(), steps, press_ms: 80, reset: true, reset_ms: 1500, pace: Pace::Longer });
        assert!(b.turbo && b.turbo_gap_ms == 90 && b.actions.is_empty());

        // Written again and read again, it is the same.
        let ex = export(&r.profile, None, &[]);
        let back = import(&ex.xml, "x").unwrap();
        assert_eq!(&back.profile.sets[0].buttons[&Btn::A], b, "{}", ex.xml);
    }

    #[test]
    fn an_ordinary_button_stays_an_ordinary_rebind() {
        let two = format!("<slots>{}{}</slots>", slot("keyboard", "0x41"), slot("mousebutton", "1"));
        let b = import(&one_button(&two), "x").unwrap().profile.sets[0].buttons[&Btn::A].clone();
        assert_eq!(b, Binding { actions: vec![Action::Key { vk: 0x41 }, Action::Key { vk: 1 }], ..Default::default() });
        // A set changed for as long as it is held, with steps: it goes there with each turn.
        let turns = format!("<setselect>2</setselect><setselectcondition>while-held</setselectcondition><slots>{}{}{}</slots>", slot("keyboard", "0x41"), slot("cycle", "0"), slot("keyboard", "0x42"));
        let r = import(&one_button(&turns), "x").unwrap();
        let set = Step::Do { actions: vec![Action::Set { index: 1, mode: SetMode::Hold }] };
        let k = |vk| Step::Do { actions: vec![Action::Key { vk }] };
        assert_eq!(r.profile.sets[0].buttons[&Btn::A].adv.steps, [k(0x41), set.clone(), Step::Cycle, k(0x42), set]);
        let back = import(&export(&r.profile, None, &[]).xml, "x").unwrap();
        assert_eq!(back.profile.sets[0].buttons, r.profile.sets[0].buttons);
    }

    #[test]
    fn a_stick_can_have_keys_and_the_mouse() {
        let dir = |i: u32, s: &str| format!("<stickbutton index=\"{i}\"><mousespeedx>10</mousespeedx><slots>{s}</slots></stickbutton>");
        let file = |all: &str| format!("<gamecontroller><sets><set index=\"1\"><stick index=\"1\">{all}</stick></set></sets></gamecontroller>");
        let stick = |all: &str| {
            let r = import(&file(all), "x").unwrap();
            assert!(r.warnings.is_empty(), "{:?}", r.warnings);
            r.profile.sets[0].sticks[0].clone()
        };
        let mouse: String = [(1, "1"), (3, "4"), (5, "2"), (7, "3"), (2, "1")].iter().map(|(i, c)| dir(*i, &slot("mousemovement", c))).collect();
        let s = stick(&mouse);
        assert!(s.mode == StickMode::Mouse && s.sensitivity == 280.0 && s.up.is_blank(), "{s:?}");
        let s = stick(&(dir(1, &slot("keyboard", "0x57")) + &dir(3, &slot("mousemovement", "4"))));
        assert!(s.mode == StickMode::Keys && key(&s.up) == 0x57, "{s:?}");
        assert_eq!(s.right.adv.steps, [Step::Move { dir: MoveDir::Right, speed: 280 }]);
    }

    #[test]
    fn rejects_non_profiles() {
        assert!(import("<joystick/>", "x").is_err());
        assert!(import("not xml", "x").is_err());
    }

    #[test]
    fn name_from_path() {
        assert_eq!(profile_name_from_path(std::path::Path::new("C:/x/rlps5.gamecontroller.amgp")), "rlps5");
        assert_eq!(profile_name_from_path(std::path::Path::new("plain.amgp")), "plain");
    }
}
