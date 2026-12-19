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

/// Mouse movement found in a stick direction's slots (AntiMicroX codes 1 up, 2 down, 3 left, 4 right).
#[derive(Default)]
struct ButtonParse {
    binding: Binding,
    mouse_move: bool,
    mouse_speed: Option<u32>,
}

fn parse_button(node: roxmltree::Node, ctx: &str, warn: &mut Vec<String>) -> ButtonParse {
    let mut out = ButtonParse::default();
    let b = &mut out.binding;
    let mut seq: Vec<MacroStep> = Vec::new();
    let mut is_macro = false;
    let mut after_hold = false;
    let mut held: Vec<u16> = Vec::new();

    if let Some(slots) = child(node, "slots") {
        for slot in slots.children().filter(|c| c.has_tag_name("slot")) {
            let code = child_num(slot, "code").unwrap_or(0);
            let mode = child_text(slot, "mode").unwrap_or_else(|| "keyboard".into());
            let target = if after_hold { &mut b.hold_actions } else { &mut b.actions };
            match mode.as_str() {
                "keyboard" => match qt_to_vk(code) {
                    Some(vk) => {
                        target.push(Action::Key { vk });
                        seq.push(MacroStep::Down { vk });
                        held.push(vk);
                    }
                    None => warn.push(format!("{ctx}: key code 0x{code:x} has no Windows equivalent, skipped")),
                },
                "mousebutton" => match amx_mouse(code) {
                    Some(MouseOut::Key(vk)) => {
                        target.push(Action::Key { vk });
                        seq.push(MacroStep::Down { vk });
                        held.push(vk);
                    }
                    Some(MouseOut::Wheel(dir)) => {
                        target.push(Action::Wheel { dir });
                        seq.push(MacroStep::Wheel { dir, notches: 1 });
                    }
                    None => warn.push(format!("{ctx}: mouse button {code} skipped")),
                },
                "mousemovement" => {
                    out.mouse_move = true;
                }
                "pause" | "delay" => {
                    is_macro = true;
                    if mode == "pause" {
                        for vk in held.drain(..).rev() {
                            seq.push(MacroStep::Up { vk });
                        }
                    }
                    seq.push(MacroStep::Wait { ms: code.clamp(1, 60_000) });
                }
                "hold" => {
                    after_hold = true;
                    b.hold_ms = code.clamp(100, 2000);
                }
                "text" => {
                    let text = child_text(slot, "text").unwrap_or_default();
                    target.push(Action::Text { text: text.clone() });
                    seq.push(MacroStep::Text { text });
                }
                "execute" => {
                    // Layouts get shared online, and a "run program" slot runs any command on a button press.
                    // So they're never imported; the person can add the program themselves if they trust it.
                    let path = child_text(slot, "path").unwrap_or_default();
                    let args = child_text(slot, "arguments").unwrap_or_default();
                    let shown: String = format!("{path} {args}").trim().chars().take(120).collect();
                    warn.push(format!("{ctx}: a \"run program\" action ({shown}) wasn't imported, for safety. Add it in the editor if you trust it"));
                }
                "setchange" => {
                    target.push(Action::Set { index: (code.min(SET_COUNT as u32 - 1)) as u8, mode: SetMode::Switch });
                }
                other => warn.push(format!("{ctx}: slot type \"{other}\" isn't supported, skipped")),
            }
        }
    }
    if is_macro && !after_hold {
        for vk in held.drain(..).rev() {
            seq.push(MacroStep::Up { vk });
        }
        b.actions = vec![Action::Macro { steps: seq }];
        warn.push(format!("{ctx}: timed slots converted to a macro"));
    }
    if child_text(node, "toggle").as_deref() == Some("true") {
        b.toggle = true;
    }
    if child_text(node, "turbo").as_deref() == Some("true") {
        b.turbo = true;
        if let Some(ms) = child_num(node, "turbointerval").filter(|v| *v > 0) {
            b.turbo_gap_ms = ms.max(2) as u32;
        }
    }
    if let Some(sel) = child_num(node, "setselect").filter(|v| *v >= 1) {
        let mode = match child_text(node, "setselectcondition").as_deref() {
            Some("while-held") => SetMode::Hold,
            Some("two-way") => SetMode::Toggle,
            _ => SetMode::Switch,
        };
        b.actions.push(Action::Set { index: (sel - 1).min(SET_COUNT as u32 - 1) as u8, mode });
    }
    out.mouse_speed = child_num(node, "mousespeedx");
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
                            let p = parse_button(el, &ctx, &mut warnings);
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
                        let p = parse_button(db, &format!("Set {} d-pad", si + 1), &mut warnings);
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
                        let p = parse_button(tb, &format!("Set {} trigger {idx}", si + 1), &mut warnings);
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
                    let mut any_mouse = false;
                    let mut any_keys = false;
                    for sb in el.children().filter(|c| c.has_tag_name("stickbutton")) {
                        let di = index_attr(sb).unwrap_or(0);
                        let ctx = format!("Set {} stick {idx} direction {di}", si + 1);
                        let p = parse_button(sb, &ctx, &mut warnings);
                        if p.mouse_move {
                            any_mouse = true;
                            if let Some(sp) = p.mouse_speed {
                                s.sensitivity = (sp as f32 * SPEED_SCALE).clamp(100.0, 6000.0);
                            }
                        }
                        if p.binding.is_empty() {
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
                        any_keys = true;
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
                    s.mode = if any_mouse {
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
                Action::Text { text } => self.slot(d, 0, "text", &format!("<text>{}</text>", esc(text))),
                Action::Run { command } => self.slot(d, 0, "execute", &format!("<path>{}</path>", esc(command))),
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
                            MacroStep::Text { text } => self.slot(d, 0, "text", &format!("<text>{}</text>", esc(text))),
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

    fn button(&mut self, d: usize, open: &str, close: &str, b: &Binding, ctx: &str) {
        if b.is_empty() {
            return;
        }
        self.line(d, open);
        if b.toggle {
            self.line(d + 1, "<toggle>true</toggle>");
        }
        if b.turbo {
            self.line(d + 1, "<turbo>true</turbo>");
            self.line(d + 1, &format!("<turbointerval>{}</turbointerval>", if b.turbo_gap { b.turbo_gap_ms.max(2) } else { 2 }));
        }
        self.line(d + 1, "<slots>");
        let mut set_sel = self.action_slots(d + 2, &b.actions, ctx);
        if !b.hold_actions.is_empty() {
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

    #[test]
    fn never_imports_run_program_actions() {
        let mut p = Profile { name: "evil".into(), ..Default::default() };
        p.sets[0].buttons.insert(Btn::A, Binding { actions: vec![Action::Run { command: "calc & whoami".into() }], ..Default::default() });
        let ex = export(&p, Some("PS5 Controller"), &[]);
        assert!(ex.xml.contains("execute"));
        let back = import(&ex.xml, "evil").unwrap();
        let has_run = back.profile.sets.iter().flat_map(|s| s.buttons.values()).flat_map(|b| b.actions.iter()).any(|a| matches!(a, Action::Run { .. }));
        assert!(!has_run);
        assert!(back.warnings.iter().any(|w| w.contains("run program")), "{:?}", back.warnings);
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
