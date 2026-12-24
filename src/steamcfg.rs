//! Importing a Steam Input layout: the controller settings Steam keeps for each game. Keys, mouse
//! buttons, long and double presses, toggles, turbo, sticks as keys, mouse, flick stick or radial
//! menu, action sets, layers and mode shifts come across. Buttons the layout only passes on need
//! nothing here, since the virtual controller does the same; what has no match is counted and said.

use crate::amgp::ImportResult;
use crate::games;
use crate::model::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- the file

/// Steam's own way of writing settings down: names with a value or with a block of more names.
/// A name can come up any number of times.
#[derive(Clone, Debug, PartialEq)]
enum Val {
    Text(String),
    Block(Vec<(String, Val)>),
}

impl Val {
    fn items(&self) -> &[(String, Val)] {
        if let Val::Block(v) = self { v } else { &[] }
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Val> {
        self.items().iter().filter(move |(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v)
    }

    fn get<'a>(&'a self, name: &'a str) -> Option<&'a Val> {
        self.all(name).next()
    }

    fn text(&self, name: &str) -> Option<&str> {
        match self.items().iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
            Some((_, Val::Text(t))) => Some(t),
            _ => None,
        }
    }

    fn number(&self, name: &str) -> Option<f32> {
        self.text(name)?.trim().parse().ok()
    }
}

fn parse(text: &str) -> Option<Val> {
    enum Token {
        Word(String),
        Open,
        Close,
    }
    let mut tokens = Vec::new();
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() || c == '\0' => {}
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            '/' if chars.peek() == Some(&'/') => while chars.next().is_some_and(|c| c != '\n') {},
            '"' => {
                let mut word = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => word.extend(chars.next()),
                        c => word.push(c),
                    }
                }
                tokens.push(Token::Word(word));
            }
            c => {
                let mut word = String::from(c);
                while let Some(c) = chars.next_if(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '"')) {
                    word.push(c);
                }
                tokens.push(Token::Word(word));
            }
        }
    }
    let mut open: Vec<(String, Vec<(String, Val)>)> = vec![(String::new(), Vec::new())];
    let mut name: Option<String> = None;
    for t in tokens {
        match (t, name.take()) {
            (Token::Word(w), None) => name = Some(w),
            (Token::Word(w), Some(n)) => open.last_mut()?.1.push((n, Val::Text(w))),
            // Far deeper than any layout goes.
            (Token::Open, Some(n)) if open.len() < 64 => open.push((n, Vec::new())),
            (Token::Close, None) if open.len() > 1 => {
                let (n, v) = open.pop()?;
                open.last_mut()?.1.push((n, Val::Block(v)));
            }
            _ => return None,
        }
    }
    (open.len() == 1).then(|| Val::Block(open.remove(0).1))
}

/// Whether the text is a Steam Input layout.
pub fn looks_like(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').trim_start().trim_start_matches('"').starts_with("controller_mappings")
}

// ---------------------------------------------------------------- names

/// Steam's name for a key.
fn key(name: &str) -> Option<u16> {
    let n = name.to_ascii_uppercase();
    let one = |s: &str| (s.len() == 1).then(|| s.as_bytes()[0]);
    if let Some(c) = one(&n).filter(u8::is_ascii_alphanumeric) {
        return Some(u16::from(c));
    }
    if let Some(f) = n.strip_prefix('F').and_then(|d| d.parse::<u16>().ok()).filter(|f| (1..=24).contains(f)) {
        return Some(0x6F + f);
    }
    if let Some(d) = n.strip_prefix("KEYPAD_").and_then(one).filter(u8::is_ascii_digit) {
        return Some(0x60 + u16::from(d - b'0'));
    }
    Some(match n.as_str() {
        "RETURN" | "ENTER" => 0x0D,
        "ESCAPE" => 0x1B,
        "BACKSPACE" => 0x08,
        "TAB" => 0x09,
        "SPACE" => 0x20,
        "DASH" | "MINUS" => 0xBD,
        "EQUALS" => 0xBB,
        "LEFT_BRACKET" | "BRACKET_LEFT" => 0xDB,
        "RIGHT_BRACKET" | "BRACKET_RIGHT" => 0xDD,
        "BACK_SLASH" | "BACKSLASH" => 0xDC,
        "SEMICOLON" => 0xBA,
        "SINGLE_QUOTE" | "QUOTE" | "APOSTROPHE" => 0xDE,
        "BACK_TICK" | "BACKTICK" | "GRAVE" | "TILDE" => 0xC0,
        "COMMA" => 0xBC,
        "PERIOD" => 0xBE,
        "FORWARD_SLASH" | "SLASH" => 0xBF,
        "CAPSLOCK" | "CAPS_LOCK" => 0x14,
        "PRINT_SCREEN" | "PRINTSCREEN" => 0x2C,
        "SCROLL_LOCK" | "SCROLLLOCK" => 0x91,
        "BREAK" | "PAUSE" => 0x13,
        "INSERT" => 0x2D,
        "HOME" => 0x24,
        "PAGE_UP" | "PAGEUP" => 0x21,
        "DELETE" => 0x2E,
        "END" => 0x23,
        "PAGE_DOWN" | "PAGEDOWN" => 0x22,
        "RIGHT_ARROW" => 0x27,
        "LEFT_ARROW" => 0x25,
        "DOWN_ARROW" => 0x28,
        "UP_ARROW" => 0x26,
        "NUM_LOCK" | "NUMLOCK" => 0x90,
        "KEYPAD_FORWARD_SLASH" | "KEYPAD_SLASH" => 0x6F,
        "KEYPAD_ASTERISK" => 0x6A,
        "KEYPAD_DASH" | "KEYPAD_MINUS" => 0x6D,
        "KEYPAD_PLUS" => 0x6B,
        "KEYPAD_ENTER" => 0x0D,
        "KEYPAD_PERIOD" => 0x6E,
        "LEFT_CONTROL" => 0xA2,
        "LEFT_SHIFT" => 0xA0,
        "LEFT_ALT" => 0xA4,
        "LEFT_WINDOWS" => 0x5B,
        "RIGHT_CONTROL" => 0xA3,
        "RIGHT_SHIFT" => 0xA1,
        "RIGHT_ALT" => 0xA5,
        "RIGHT_WINDOWS" => 0x5C,
        "VOLUME_UP" => 0xAF,
        "VOLUME_DOWN" => 0xAE,
        "MUTE" => 0xAD,
        "PLAY" => 0xB3,
        "STOP" => 0xB2,
        "NEXT_TRACK" => 0xB0,
        "PREV_TRACK" => 0xB1,
        _ => return None,
    })
}

/// Where on the controller a binding sits.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Button(Btn),
    Trigger(usize),
    Full(usize),
    /// Stick and direction: 0 up, 1 down, 2 left, 3 right.
    Stick(usize, usize),
    Ring(usize),
    Radial(usize, usize),
}

/// The controller's own input that Steam calls `name` when a binding presses one.
fn pad_input(name: &str) -> Option<Place> {
    use Place::*;
    Some(match name.to_ascii_lowercase().as_str() {
        "a" => Button(Btn::A),
        "b" => Button(Btn::B),
        "x" => Button(Btn::X),
        "y" => Button(Btn::Y),
        "shoulder_left" => Button(Btn::LB),
        "shoulder_right" => Button(Btn::RB),
        "joystick_left" => Button(Btn::LStick),
        "joystick_right" => Button(Btn::RStick),
        "start" => Button(Btn::Start),
        "select" => Button(Btn::Back),
        "guide" | "steam" => Button(Btn::Guide),
        "dpad_up" => Button(Btn::DUp),
        "dpad_down" => Button(Btn::DDown),
        "dpad_left" => Button(Btn::DLeft),
        "dpad_right" => Button(Btn::DRight),
        "trigger_left" => Trigger(0),
        "trigger_right" => Trigger(1),
        _ => return None,
    })
}

/// One of four directions, by either of the names a group can use for them: 0 up, 1 down, 2 left, 3 right.
fn direction(input: &str) -> Option<usize> {
    Some(match input {
        "dpad_north" | "button_y" => 0,
        "dpad_south" | "button_a" => 1,
        "dpad_west" | "button_x" => 2,
        "dpad_east" | "button_b" => 3,
        _ => return None,
    })
}

/// Where an input of a group goes, for the part of the controller the group is on.
fn place(source: &str, input: &str) -> Option<Place> {
    use Place::*;
    let stick = |side: usize| match input {
        "click" => Some(Button([Btn::LStick, Btn::RStick][side])),
        "edge" => Some(Ring(side)),
        _ => direction(input).map(|d| Stick(side, d)),
    };
    match source {
        "button_diamond" => direction(input).map(|d| Button([Btn::Y, Btn::A, Btn::X, Btn::B][d])),
        "dpad" => direction(input).map(|d| Button([Btn::DUp, Btn::DDown, Btn::DLeft, Btn::DRight][d])),
        "joystick" => stick(0),
        "right_joystick" => stick(1),
        "left_trigger" | "right_trigger" => {
            let side = usize::from(source == "right_trigger");
            match input {
                "edge" => Some(Trigger(side)),
                "click" => Some(Full(side)),
                _ => None,
            }
        }
        "switch" => Some(Button(match input {
            "left_bumper" => Btn::LB,
            "right_bumper" => Btn::RB,
            "button_escape" => Btn::Start,
            "button_menu" => Btn::Back,
            "button_steam" | "button_guide" => Btn::Guide,
            "button_capture" => Btn::Misc1,
            _ => return None,
        })),
        // The PlayStation touchpad is one button here, whichever part of it Steam has it on.
        "center_trackpad" | "left_trackpad" | "right_trackpad" => (input == "click").then_some(Button(Btn::Touchpad)),
        _ => None,
    }
}

fn slot(set: &mut Set, at: Place) -> &mut Binding {
    match at {
        Place::Button(b) => set.buttons.entry(b).or_default(),
        Place::Trigger(side) => &mut set.triggers[side].binding,
        Place::Full(side) => &mut set.triggers[side].full_binding,
        Place::Ring(side) => &mut set.sticks[side].adv.ring,
        Place::Radial(side, i) => &mut set.sticks[side].radial[i],
        Place::Stick(side, dir) => {
            let s = &mut set.sticks[side];
            match dir {
                0 => &mut s.up,
                1 => &mut s.down,
                2 => &mut s.left,
                _ => &mut s.right,
            }
        }
    }
}

// ---------------------------------------------------------------- reading a layout

/// Which of a binding's three lists something belongs to.
#[derive(Clone, Copy, PartialEq, Debug)]
enum When {
    Press,
    Hold,
    Double,
}

/// Holding one input swaps part of the controller for another group: made into a set of its own.
struct Shift {
    set: usize,
    at: Place,
    when: When,
    swaps: Vec<(String, String)>,
}

#[derive(Default)]
struct Reader {
    /// The sets by the number Steam gives them, starting at 1.
    order: BTreeMap<usize, usize>,
    /// The set a layer lies on top of.
    parent: BTreeMap<usize, usize>,
    shifts: Vec<Shift>,
    bound: usize,
    same: usize,
    pads: usize,
    native: usize,
    touch: usize,
    paddles: usize,
    other: usize,
    gyro: bool,
}

impl Reader {
    /// Reads one binding, as in `key_press SPACE, Jump`: what it does, if Padloom can do it.
    fn action(&mut self, text: &str, at: Option<Place>, set: usize, swaps: &mut Vec<(String, String)>, own: &mut bool) -> Option<Action> {
        let mut words = text.split(',').next().unwrap_or_default().split_whitespace();
        let (what, arg) = (words.next()?.to_ascii_lowercase(), words.next().unwrap_or_default());
        let found = match what.as_str() {
            "key_press" => key(arg).map(|vk| Action::Key { vk }),
            "mouse_button" => match arg.to_ascii_uppercase().as_str() {
                "LEFT" => Some(0x01),
                "RIGHT" => Some(0x02),
                "MIDDLE" => Some(0x04),
                "BACK" => Some(0x05),
                "FORWARD" => Some(0x06),
                _ => None,
            }
            .map(|vk| Action::Key { vk }),
            "mouse_wheel" => match arg.to_ascii_uppercase().as_str() {
                "SCROLL_UP" => Some(WheelDir::Up),
                "SCROLL_DOWN" => Some(WheelDir::Down),
                "SCROLL_LEFT" => Some(WheelDir::Left),
                "SCROLL_RIGHT" => Some(WheelDir::Right),
                _ => None,
            }
            .map(|dir| Action::Wheel { dir }),
            "xinput_button" | "gamepad_button" => {
                // A trigger is the same input whichever of its two stages presses it.
                let base = |p: Place| if let Place::Full(s) = p { Place::Trigger(s) } else { p };
                if at.is_some() && pad_input(arg) == at.map(base) {
                    *own = true;
                } else {
                    self.pads += 1;
                }
                return None;
            }
            "game_action" => {
                self.native += 1;
                return None;
            }
            "mode_shift" => {
                swaps.push((arg.to_ascii_lowercase(), words.next().unwrap_or_default().to_string()));
                return None;
            }
            "controller_action" => match arg.to_ascii_lowercase().as_str() {
                "show_keyboard" => Some(Action::Keyboard),
                layer @ ("change_preset" | "add_layer" | "hold_layer" | "remove_layer") => {
                    let n = words.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                    let to = if layer == "remove_layer" { self.parent.get(&n).or(self.parent.get(&(set + 1))).copied().or(Some(0)) } else { self.order.get(&n).copied() };
                    to.map(|i| Action::Set { index: i as u8, mode: if layer == "hold_layer" { SetMode::Hold } else { SetMode::Switch } })
                }
                // Nothing at all, or a part of the flick stick, which has it built in here.
                "empty_binding" | "camera_reset" => return None,
                _ => None,
            },
            _ => None,
        };
        if found.is_none() {
            self.other += 1;
        }
        found
    }

    /// Reads what one input does into the set.
    fn input(&mut self, set: &mut Set, index: usize, source: &str, at: Option<Place>, val: &Val) {
        let mut own = false;
        // Older layouts write the binding straight beside the input.
        let mut lists: Vec<(String, Vec<&str>, Option<&Val>)> = Vec::new();
        match val {
            Val::Text(t) => lists.push(("full_press".into(), vec![t], None)),
            Val::Block(_) => {
                for (name, activator) in val.all("activators").flat_map(Val::items) {
                    let texts = activator.all("bindings").flat_map(|b| b.all("binding")).filter_map(|b| if let Val::Text(t) = b { Some(t.as_str()) } else { None }).collect();
                    lists.push((name.to_ascii_lowercase(), texts, activator.get("settings")));
                }
            }
        }
        for (name, texts, settings) in lists {
            let texts: Vec<&str> = texts.into_iter().filter(|t| !t.trim().is_empty()).collect();
            if texts.is_empty() {
                continue;
            }
            let (when, at) = match (name.as_str(), at) {
                ("full_press" | "start_press", at) => (When::Press, at),
                // A light pull is the trigger's first stage. A button has only the one.
                ("soft_press", Some(Place::Full(side))) => (When::Press, Some(Place::Trigger(side))),
                ("soft_press", at) => (When::Press, at),
                ("long_press", at) => (When::Hold, at),
                ("double_press", at) => (When::Double, at),
                // On letting go, or together with another button.
                _ => {
                    self.other += texts.len();
                    continue;
                }
            };
            let mut swaps = Vec::new();
            let pads = self.pads;
            let actions: Vec<Action> = texts.iter().filter_map(|t| self.action(t, at, index, &mut swaps, &mut own)).collect();
            let turbo = settings.and_then(|s| s.number("hold_repeats")).is_some_and(|v| v != 0.0);
            let Some(at) = at else {
                // Whatever it does, it is on something Padloom doesn't read.
                let n = actions.len() + std::mem::replace(&mut self.pads, pads) - pads;
                *(if source == "switch" { &mut self.paddles } else { &mut self.touch }) += n;
                continue;
            };
            if !swaps.is_empty() {
                self.shifts.push(Shift { set: index, at, when, swaps });
            }
            if actions.is_empty() && !(own && turbo && when == When::Press) {
                self.same += usize::from(own);
                continue;
            }
            self.bound += 1;
            let b = slot(set, at);
            let list = match when {
                When::Press => &mut b.actions,
                When::Hold => &mut b.hold_actions,
                When::Double => &mut b.double_actions,
            };
            list.extend(actions);
            b.pass |= own;
            if let Some(s) = settings {
                if when == When::Press {
                    b.toggle |= s.number("toggle").is_some_and(|v| v != 0.0);
                    if turbo {
                        b.turbo = true;
                        b.turbo_gap_ms = s.number("repeat_rate").map_or(100, |ms| ms.clamp(2.0, 5000.0) as u32);
                    }
                }
                if let Some(ms) = s.number("long_press_time") {
                    b.hold_ms = ms.clamp(50.0, 3000.0) as u32;
                }
                if let Some(ms) = s.number("double_tap_time") {
                    b.double_ms = ms.clamp(80.0, 1000.0) as u32;
                }
            }
        }
    }

    /// Reads a group into the part of the set it is on.
    fn group(&mut self, set: &mut Set, index: usize, source: &str, group: &Val) {
        let mode = group.text("mode").unwrap_or_default().to_ascii_lowercase();
        let settings = group.get("settings");
        let number = |name: &str| settings.and_then(|s| s.number(name));
        let side = match source {
            "joystick" => Some(0),
            "right_joystick" => Some(1),
            _ => None,
        };
        // A stick that turns the view through the game's own actions is the game's to read.
        let by_game = group.get("gameactions").is_some_and(|g| !g.items().is_empty());
        if by_game {
            self.native += 1;
        }
        let menu = matches!(mode.as_str(), "radial_menu" | "touch_menu");
        if let Some(side) = side {
            let s = &mut set.sticks[side];
            s.mode = match mode.as_str() {
                "dpad" | "four_buttons" => StickMode::Keys,
                "joystick_mouse" | "absolute_mouse" if !by_game => StickMode::Mouse,
                // A plain stick, sent out as the mouse.
                "joystick_move" if !by_game && number("output_joystick") == Some(2.0) => StickMode::Mouse,
                "flickstick" => StickMode::Flick,
                "scrollwheel" => StickMode::Scroll,
                "radial_menu" | "touch_menu" => StickMode::Radial,
                _ => StickMode::Off,
            };
            if let Some(dz) = number("deadzone_inner_radius") {
                s.deadzone = (dz / 32767.0).clamp(0.0, 0.9);
                s.adv.inner = s.deadzone;
            }
        }
        if source == "gyro" && !by_game && matches!(mode.as_str(), "gyro_to_mouse" | "absolute_mouse" | "joystick_mouse") {
            set.gyro.enabled = true;
            self.gyro = true;
        }
        let inputs: Vec<&(String, Val)> = ["inputs", "bindings"].into_iter().flat_map(|n| group.all(n)).flat_map(Val::items).collect();
        let slices = inputs.iter().filter(|(n, _)| n.to_ascii_lowercase().starts_with("touch_menu_button_")).count();
        for (name, val) in inputs {
            let name = name.to_ascii_lowercase();
            let mut at = place(source, &name);
            if let (true, Some(side), Some(i)) = (menu, side, name.strip_prefix("touch_menu_button_").and_then(|n| n.parse::<usize>().ok())) {
                // Steam spreads its slices evenly from the top; there are eight places here.
                if i < slices && slices <= 8 {
                    let to = (i as f32 * 8.0 / slices as f32).round() as usize % 8;
                    at = Some(Place::Radial(side, to));
                    let label = val.all("activators").flat_map(Val::items).flat_map(|(_, a)| a.all("bindings")).find_map(|b| b.text("binding")).and_then(|t| t.split(',').nth(1)).unwrap_or_default().trim();
                    set.sticks[side].radial_names[to] = label.chars().take(24).collect();
                }
            }
            self.input(set, index, source, at, val);
            if let Some(Place::Ring(side)) = at {
                let s = &mut set.sticks[side];
                if !s.adv.ring.is_empty() {
                    s.adv.enabled = true;
                    s.adv.ring_radius = number("edge_binding_radius").map_or(0.76, |r| (r / 32767.0).clamp(0.1, 1.0));
                }
            }
        }
        // Full pull with nothing on the light one: then an ordinary pull does it.
        if let "left_trigger" | "right_trigger" = source {
            let t = &mut set.triggers[usize::from(source == "right_trigger")];
            if t.binding.is_empty() && !t.binding.turbo {
                t.binding = std::mem::take(&mut t.full_binding);
            }
        }
    }
}

/// Empties the part of a set that a group is about to be read into.
fn clear(set: &mut Set, source: &str) {
    let buttons: &[Btn] = match source {
        "button_diamond" => &[Btn::A, Btn::B, Btn::X, Btn::Y],
        "dpad" => &[Btn::DUp, Btn::DDown, Btn::DLeft, Btn::DRight],
        "joystick" => &[Btn::LStick],
        "right_joystick" => &[Btn::RStick],
        _ => &[],
    };
    set.buttons.retain(|b, _| !buttons.contains(b));
    match source {
        "joystick" => set.sticks[0] = StickCfg::default(),
        "right_joystick" => set.sticks[1] = StickCfg::default(),
        "left_trigger" => set.triggers[0] = TriggerCfg::default(),
        "right_trigger" => set.triggers[1] = TriggerCfg::default(),
        _ => {}
    }
}

/// A name that stands for a line of the layout's own translations, or the name itself.
fn said(root: &Val, text: &str) -> Option<String> {
    let text = match text.strip_prefix('#') {
        Some(id) => root.get("localization")?.get("english")?.text(id)?,
        None => text,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(48).collect())
}

/// What the layout is called, if whoever made it gave it a name.
fn title(root: &Val) -> Option<String> {
    said(root, root.text("title")?)
}

/// A name for the profile a layout becomes: the layout's own, or the game's that its folder is
/// named after.
pub fn name_for(text: &str, path: &Path) -> Option<String> {
    let folder = path.parent()?.file_name()?.to_string_lossy().into_owned();
    let of_game = path.file_stem()?.to_string_lossy().starts_with("controller_") && !matches!(folder.as_str(), "templates" | "config") && folder.parse::<u64>().is_err();
    if of_game {
        return Some(titled(&folder));
    }
    title(parse(text)?.get("controller_mappings")?)
}

pub fn import(text: &str, name: &str) -> Result<ImportResult, String> {
    let file = parse(text).ok_or("Not a Steam Input layout")?;
    let root = file.get("controller_mappings").ok_or("Not a Steam Input layout")?;
    let groups: BTreeMap<&str, &Val> = root.all("group").filter_map(|g| Some((g.text("id")?, g))).collect();
    let presets: Vec<&Val> = root.all("preset").collect();
    if presets.is_empty() {
        return Err("Not a Steam Input layout".into());
    }
    let mut r = Reader::default();
    let mut profile = Profile { name: name.to_string(), ..Default::default() };
    // What each set is called, and which is a layer over which.
    let about = |preset: &Val| {
        let id = preset.text("name").unwrap_or_default();
        let find = |list: &str| root.get(list).and_then(|l| l.get(id)).cloned();
        let layer = find("action_layers");
        let info = layer.clone().or_else(|| find("actions"));
        let called = info.as_ref().and_then(|i| i.text("title")).and_then(|t| said(root, t)).unwrap_or_else(|| if id.starts_with("Preset_") { String::new() } else { id.to_string() });
        (called, layer.and_then(|l| l.text("parent_set_name").map(str::to_string)))
    };
    for (i, p) in presets.iter().enumerate().take(SET_COUNT) {
        r.order.insert(i + 1, i);
        if let Some(parent) = about(p).1 {
            r.parent.insert(i + 1, presets.iter().position(|q| q.text("name") == Some(parent.as_str())).filter(|at| *at < i).unwrap_or(0));
        }
    }
    let mut used = presets.len().min(SET_COUNT);
    for (i, p) in presets.iter().enumerate().take(SET_COUNT) {
        let mut set = match r.parent.get(&(i + 1)) {
            Some(on) if *on < i => profile.sets[*on].clone(),
            _ => Set::default(),
        };
        let layer = r.parent.contains_key(&(i + 1));
        set.name = if presets.len() > 1 { about(p).0 } else { String::new() };
        for (id, on) in p.get("group_source_bindings").map(Val::items).unwrap_or_default() {
            let Val::Text(on) = on else { continue };
            let mut words = on.split_whitespace();
            let (Some(source), Some("active"), None) = (words.next(), words.next(), words.next()) else { continue };
            let Some(group) = groups.get(id.as_str()) else { continue };
            if layer {
                clear(&mut set, source);
            }
            r.group(&mut set, i, source, group);
        }
        // Bindings that belong to no one group: the bumpers and menu buttons, in older layouts.
        if let Some(list) = p.get("switch_bindings").or_else(|| root.get("switch_bindings")).and_then(|s| s.get("bindings")) {
            for (input, val) in list.items() {
                let input = input.to_ascii_lowercase();
                let at = match input.as_str() {
                    "left_trigger" => Some(Place::Trigger(0)),
                    "right_trigger" => Some(Place::Trigger(1)),
                    "left_trigger_threshold" | "right_trigger_threshold" => continue,
                    other => place("switch", other),
                };
                r.input(&mut set, i, "switch", at, val);
            }
        }
        profile.sets[i] = set;
    }
    let mut unfit = 0;
    for shift in std::mem::take(&mut r.shifts) {
        if used >= SET_COUNT {
            unfit += 1;
            continue;
        }
        // What is held swaps part of the controller: the same set, but for that part.
        let mut set = profile.sets[shift.set].clone();
        let was = (r.bound, r.same);
        for (source, id) in &shift.swaps {
            if let Some(g) = groups.get(id.as_str()) {
                clear(&mut set, source);
                r.group(&mut set, used, source, g);
            }
        }
        r.shifts.clear();
        if set == profile.sets[shift.set] {
            continue;
        }
        r.bound = was.0 + 1;
        set.name = tf!("While holding");
        profile.sets[used] = set;
        let b = slot(&mut profile.sets[shift.set], shift.at);
        let list = match shift.when {
            When::Press => &mut b.actions,
            When::Hold => &mut b.hold_actions,
            When::Double => &mut b.double_actions,
        };
        list.push(Action::Set { index: used as u8, mode: SetMode::Hold });
        used += 1;
    }
    for set in &mut profile.sets {
        set.buttons.retain(|_, b| !b.is_empty() || b.turbo);
        // Directions that turned out to be the game's own actions leave a stick with nothing to
        // do: it stays a stick.
        for s in set.sticks.iter_mut().filter(|s| s.mode == StickMode::Keys) {
            if [&s.up, &s.down, &s.left, &s.right].iter().all(|b| b.is_empty()) {
                s.mode = StickMode::Off;
            }
        }
    }
    let nothing = !r.gyro && profile.sets.iter().all(|s| {
        let is_set = |i: &Action| matches!(i, Action::Set { .. });
        let empty = |b: &Binding| !b.turbo && [&b.actions, &b.hold_actions, &b.double_actions].iter().all(|l| l.iter().all(is_set));
        s.buttons.values().chain(s.triggers.iter().flat_map(|t| [&t.binding, &t.full_binding])).all(empty) && s.sticks.iter().all(|s| s.mode == StickMode::Off && s.adv.ring.is_empty())
    });
    if nothing {
        return Err(if r.native > 0 {
            tf!("Nothing to bring in: this layout uses the game's own actions, which only Steam can send")
        } else {
            tf!("Nothing to bring in: this layout only passes the controller's own buttons on, and Padloom's virtual controller does that by itself")
        });
    }
    profile.set_count = used as u8;
    profile.normalize();
    let mut warnings = Vec::new();
    if r.native > 0 {
        warnings.push(tf!("{} binding(s) are the game's own actions, which only Steam can send", r.native));
    }
    if r.pads > 0 {
        warnings.push(tf!("{} binding(s) press another controller button, which Padloom can't do", r.pads));
    }
    if r.paddles > 0 {
        warnings.push(tf!("{} binding(s) on back buttons were left out", r.paddles));
    }
    if r.touch > 0 {
        warnings.push(tf!("{} binding(s) on the touchpad were left out", r.touch));
    }
    if r.other + unfit > 0 {
        warnings.push(tf!("{} binding(s) that Padloom has no match for were left out", r.other + unfit));
    }
    if presets.len() > SET_COUNT {
        warnings.push(tf!("only the first {SET_COUNT} action sets fit"));
    }
    if r.gyro {
        warnings.push(tf!("motion aiming is on: choose when it aims under Motion & feel"));
    }
    Ok(ImportResult { profile, controller_name: None, warnings })
}

// ---------------------------------------------------------------- finding them

/// A layout Steam uses for a game on this PC.
#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub game: String,
    /// The controller it is for, as people call it; empty for one Steam knows by its number.
    pub controller: &'static str,
    pub path: PathBuf,
}

/// "rocket league" as "Rocket League": Steam keeps a game that isn't its own in small letters.
fn titled(name: &str) -> String {
    name.split(' ').map(|w| w.chars().enumerate().map(|(i, c)| if i == 0 { c.to_uppercase().next().unwrap_or(c) } else { c }).collect::<String>()).collect::<Vec<_>>().join(" ")
}

fn controller(kind: &str) -> &'static str {
    match kind {
        "controller_ps5" => "PS5",
        "controller_ps4" => "PS4",
        "controller_ps3" => "PS3",
        "controller_xboxone" => "Xbox One",
        "controller_xbox360" => "Xbox 360",
        "controller_xboxelite" => "Xbox Elite",
        "controller_switch_pro" => "Switch Pro",
        "controller_neptune" => "Steam Deck",
        "controller_steamcontroller_gordon" => "Steam Controller",
        _ => "",
    }
}

/// The layouts Steam uses on this PC, by game: the ones changed here and the ones picked from
/// the community, where they hold something to bring in. Reads a handful of small files.
pub fn found() -> Vec<Layout> {
    let Some(root) = games::steam_root() else { return Vec::new() };
    let names = games::steam_names(&root);
    let mut out = found_in(&root, |app| names.iter().find(|(id, _)| id == app).map(|(_, n)| n.clone()));
    let read = |p: &Path| std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    out.retain(|l| read(&l.path).is_some_and(|t| import(&t, "").is_ok()));
    // Several people can use this PC's Steam, each with a layout of their own: the latest is shown.
    let changed = |l: &Layout| std::fs::metadata(&l.path).and_then(|m| m.modified()).ok();
    out.sort_by_key(|l| (l.game.to_lowercase(), l.controller, std::cmp::Reverse(changed(l))));
    out.dedup_by_key(|l| (l.game.to_lowercase(), l.controller));
    out
}

fn found_in(root: &Path, name: impl Fn(&str) -> Option<String>) -> Vec<Layout> {
    let list = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let steamapps = root.join("steamapps");
    let mut out: Vec<Layout> = Vec::new();
    for user in list(&steamapps.join("common").join("Steam Controller Configs")) {
        let config = user.join("config");
        for file in list(&config) {
            let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let Some(kind) = stem.strip_prefix("configset_") else { continue };
            let Some(set) = std::fs::read_to_string(&file).ok().and_then(|t| parse(&t)) else { continue };
            for (app, from) in set.get("controller_config").map(Val::items).unwrap_or_default() {
                // Steam's own full screen and its shortcuts with the guide button are no games.
                if matches!(app.as_str(), "413090" | "443510") {
                    continue;
                }
                // Its name goes into a path: only what is plainly a name.
                let plain = |s: &str| !s.is_empty() && !s.contains(['/', '\\', ':']) && !s.contains("..");
                let path = if let Some(id) = from.text("workshop").filter(|id| plain(id)) {
                    list(&steamapps.join("workshop").join("content").join("241100").join(id)).into_iter().find(|p| p.is_file())
                } else if from.text("autosave").is_some() && plain(app) && plain(kind) {
                    Some(config.join(app).join(format!("{kind}.vdf"))).filter(|p| p.is_file())
                } else {
                    None
                };
                let Some(path) = path.filter(|p| !out.iter().any(|l| l.path == *p)) else { continue };
                // A game that isn't on this PC any more goes by what its layout is called.
                let layout = || title(parse(&std::fs::read_to_string(&path).ok()?)?.get("controller_mappings")?).map(|t| tf!("{t} (Steam game {app})"));
                let game = name(app).unwrap_or_else(|| if app == "413080" { tf!("Steam's desktop layout") } else if app.parse::<u64>().is_ok() { layout().unwrap_or_else(|| tf!("Steam game {app}")) } else { titled(app) });
                out.push(Layout { game, controller: controller(kind), path });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"
"controller_mappings"
{
	"version"		"3"
	"title"		"#Title"
	"controller_type"		"controller_ps5"
	"actions" { "Default" { "title" "On foot" "legacy_set" "1" } "Car" { "title" "Driving" } }
	"action_layers" { "Preset_1000001" { "title" "Aim" "set_layer" "1" "parent_set_name" "Default" } }
	"localization" { "english" { "title" "Say \"hi\"" } }
	"group" { "id" "0" "mode" "four_buttons" "inputs" {
		"button_a" { "activators" {
			"Full_Press" { "bindings" { "binding" "key_press SPACE, Jump" } "settings" { "toggle" "1" } }
			"Long_Press" { "bindings" { "binding" "key_press LEFT_CONTROL" "binding" "key_press c" } "settings" { "long_press_time" "500" } }
			"release" { "bindings" { "binding" "key_press Q" } } } }
		"button_b" { "activators" { "Full_Press" { "bindings" { "binding" "xinput_button B, , " } } } }
		"button_x" { "activators" { "Full_Press" { "bindings" { "binding" "xinput_button X" "binding" "mouse_wheel SCROLL_UP" } "settings" { "hold_repeats" "1" "repeat_rate" "80" } } } }
		"button_y" { "activators" { "Full_Press" { "bindings" { "binding" "xinput_button A" } } } } } }
	"group" { "id" "1" "mode" "dpad" "inputs" {
		"dpad_north" { "activators" { "Full_Press" { "bindings" { "binding" "key_press W" } } } }
		"dpad_west" { "activators" { "Full_Press" { "bindings" { "binding" "key_press A" } } } }
		"click" { "activators" { "Full_Press" { "bindings" { "binding" "controller_action SHOW_KEYBOARD" } } } }
		"edge" { "activators" { "Full_Press" { "bindings" { "binding" "key_press LEFT_SHIFT" } } } } }
		"settings" { "deadzone_inner_radius" "8192" "edge_binding_radius" "29490" } }
	"group" { "id" "2" "mode" "joystick_mouse" "inputs" { } }
	"group" { "id" "3" "mode" "trigger" "inputs" { "click" { "activators" { "Full_Press" { "bindings" { "binding" "mouse_button LEFT" } } } } } }
	"group" { "id" "4" "mode" "trigger" "inputs" {
		"edge" { "activators" { "Full_Press" { "bindings" { "binding" "mode_shift right_joystick 6" "binding" "mouse_button RIGHT" } } } }
		"click" { "activators" { "Full_Press" { "bindings" { "binding" "key_press KEYPAD_7" } } } } } }
	"group" { "id" "5" "mode" "switches" "inputs" {
		"left_bumper" { "activators" { "Full_Press" { "bindings" { "binding" "controller_action hold_layer 3 0 0, Aim" } } } }
		"right_bumper" { "activators" { "Full_Press" { "bindings" { "binding" "controller_action CHANGE_PRESET 2 1 1" } } } }
		"button_escape" { "activators" { "Full_Press" { "bindings" { "binding" "game_action Menu open" } } } }
		"button_back_left" { "activators" { "Full_Press" { "bindings" { "binding" "key_press F5" } } } } } }
	"group" { "id" "6" "mode" "flickstick" "inputs" { } }
	"group" { "id" "7" "mode" "radial_menu" "inputs" {
		"touch_menu_button_0" { "activators" { "Full_Press" { "bindings" { "binding" "key_press 1, Rifle" } } } }
		"touch_menu_button_1" { "activators" { "Full_Press" { "bindings" { "binding" "key_press 2, Knife" } } } } } }
	"group" { "id" "8" "mode" "four_buttons" "inputs" { "button_a" { "activators" { "Full_Press" { "bindings" { "binding" "key_press V" } } } } } }
	"preset" { "id" "0" "name" "Default" "group_source_bindings" { "0" "button_diamond active" "1" "joystick active" "2" "right_joystick active" "3" "right_trigger active" "4" "left_trigger active" "5" "switch active" "6" "right_joystick active modeshift" "8" "dpad inactive" } }
	"preset" { "id" "1" "name" "Car" "group_source_bindings" { "7" "right_joystick active" } }
	"preset" { "id" "2" "name" "Preset_1000001" "group_source_bindings" { "8" "button_diamond active" } }
}"##;

    fn keys(b: &Binding) -> Vec<u16> {
        b.actions.iter().filter_map(|a| if let Action::Key { vk } = a { Some(*vk) } else { None }).collect()
    }

    #[test]
    fn a_layout_becomes_a_profile() {
        assert!(looks_like(SAMPLE) && !looks_like("<DS4Windows>"));
        let r = import(SAMPLE, "Game").unwrap();
        let set = &r.profile.sets[0];
        let a = &set.buttons[&Btn::A];
        assert_eq!((keys(a), a.toggle, a.hold_actions.len(), a.hold_ms), (vec![0x20], true, 2, 500));
        // B is its own button, and Y presses another one.
        assert!(!set.buttons.contains_key(&Btn::B) && !set.buttons.contains_key(&Btn::Y));
        let x = &set.buttons[&Btn::X];
        assert_eq!((x.actions.as_slice(), x.pass, x.turbo, x.turbo_gap_ms), ([Action::Wheel { dir: WheelDir::Up }].as_slice(), true, true, 80));
        let s = &set.sticks[0];
        assert_eq!((s.mode, keys(&s.up), keys(&s.left), keys(&s.adv.ring), s.adv.enabled), (StickMode::Keys, vec![0x57], vec![0x41], vec![0xA0], true));
        assert!((s.adv.ring_radius - 0.9).abs() < 0.001 && (s.deadzone - 0.25).abs() < 0.001);
        assert_eq!(set.buttons[&Btn::LStick].actions, [Action::Keyboard]);
        assert_eq!(set.sticks[1].mode, StickMode::Mouse);
        // A full pull alone is an ordinary pull; with a light one beside it, it stays the second stage.
        assert_eq!((keys(&set.triggers[1].binding), keys(&set.triggers[1].full_binding)), (vec![1], vec![]));
        assert_eq!((keys(&set.triggers[0].binding), keys(&set.triggers[0].full_binding)), (vec![2], vec![0x67]));
    }

    #[test]
    fn sets_layers_and_mode_shifts_become_sets() {
        let p = import(SAMPLE, "Game").unwrap().profile;
        assert_eq!(p.sets.iter().take(4).map(|s| s.name.as_str()).collect::<Vec<_>>(), ["On foot", "Driving", "Aim", "While holding"]);
        assert_eq!(p.shown_sets(), 4);
        assert_eq!(p.sets[0].buttons[&Btn::RB].actions, [Action::Set { index: 1, mode: SetMode::Switch }]);
        assert_eq!(p.sets[0].buttons[&Btn::LB].actions, [Action::Set { index: 2, mode: SetMode::Hold }]);
        // The layer changes the face buttons and keeps the rest of the set it is on.
        assert_eq!((p.sets[2].buttons.get(&Btn::X), keys(&p.sets[2].buttons[&Btn::A])), (None, vec![0x56]));
        assert_eq!(p.sets[2].sticks[0], p.sets[0].sticks[0]);
        // Holding the left trigger turns the mouse stick into a flick stick.
        assert!(p.sets[0].triggers[0].binding.actions.contains(&Action::Set { index: 3, mode: SetMode::Hold }));
        assert_eq!((p.sets[3].sticks[1].mode, p.sets[3].sticks[0].mode), (StickMode::Flick, StickMode::Keys));
        let wheel = &p.sets[1].sticks[1];
        assert_eq!((wheel.mode, keys(&wheel.radial[0]), keys(&wheel.radial[4]), wheel.radial_names[4].as_str()), (StickMode::Radial, vec![0x31], vec![0x32], "Knife"));
    }

    #[test]
    fn what_has_no_match_is_said() {
        let w = import(SAMPLE, "Game").unwrap().warnings;
        // The game's own action, Y pressing A, the back button and what happens on letting go.
        assert_eq!(w.len(), 4, "{w:?}");
        assert!(w.iter().all(|w| w.starts_with("1 binding(s)")), "{w:?}");
        assert!(import("\"controller_mappings\" { \"version\" \"3\" }", "x").is_err());
        assert!(import("{ { {", "x").is_err() && import("", "x").is_err());
        let only = |binding: &str| import(&format!(r#""controller_mappings" {{ "group" {{ "id" "0" "mode" "four_buttons" "bindings" {{ "button_a" "{binding}" }} }} "preset" {{ "id" "0" "group_source_bindings" {{ "0" "button_diamond active" }} }} }}"#), "x");
        assert!(only("xinput_button A").is_err_and(|e| e.contains("own buttons")));
        assert!(only("game_action Menu open").is_err_and(|e| e.contains("own actions")));
        assert!(only("key_press A").is_ok());
    }

    #[test]
    fn older_layouts_are_read_too() {
        let old = r#""controller_mappings" { "version" "2" "title" "Desktop Configuration"
            "group" { "id" "0" "mode" "four_buttons" "bindings" { "button_a" "key_press ENTER" "button_B" "key_press SPACE" } }
            "preset" { "id" "0" "name" "Default" "group_source_bindings" { "0" "button_diamond active" } "switch_bindings" { "bindings" { "left_bumper" "mouse_button LEFT" "right_trigger" "key_press TAB" } } } }"#;
        let p = import(old, "Old").unwrap().profile;
        assert_eq!((keys(&p.sets[0].buttons[&Btn::A]), keys(&p.sets[0].buttons[&Btn::B])), (vec![0x0D], vec![0x20]));
        assert_eq!((keys(&p.sets[0].buttons[&Btn::LB]), keys(&p.sets[0].triggers[1].binding)), (vec![1], vec![9]));
        assert_eq!((p.shown_sets(), p.sets[0].name.as_str()), (1, ""));
        assert_eq!(name_for(old, Path::new("C:/x/config/controller_ps5.vdf")).as_deref(), Some("Desktop Configuration"));
        assert_eq!(name_for(SAMPLE, Path::new("C:/x/config/rocket league/controller_ps5.vdf")).as_deref(), Some("Rocket League"));
        assert_eq!(name_for(SAMPLE, Path::new("C:/x/config/252950/controller_ps5.vdf")).as_deref(), Some("Say \"hi\""));
    }

    #[test]
    fn the_layouts_in_use_are_found() {
        let root = std::env::temp_dir().join(format!("padloom-steam-{}", std::process::id()));
        let write = |at: &str, text: &str| {
            let p = root.join(at);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let configs = "steamapps/common/Steam Controller Configs/1/config";
        write(&format!("{configs}/configset_controller_ps5.vdf"), r#""controller_config" { "10" { "autosave" "1" } "20" { "workshop" "555" } "rocket league" { "autosave" "1" } "30" { "autosave" "1" } "..\\.." { "autosave" "1" } }"#);
        write(&format!("{configs}/10/controller_ps5.vdf"), SAMPLE);
        write(&format!("{configs}/rocket league/controller_ps5.vdf"), SAMPLE);
        write("steamapps/workshop/content/241100/555/1_legacy.bin", SAMPLE);
        let mut found = found_in(&root, |id| (id == "10").then(|| "Rust".to_string()));
        found.sort_by_key(|l| l.game.clone());
        assert_eq!(found.iter().map(|l| (l.game.as_str(), l.controller)).collect::<Vec<_>>(), [("Rocket League", "PS5"), ("Rust", "PS5"), ("Say \"hi\" (Steam game 20)", "PS5")]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Every layout that comes with Steam, and every one on this PC, reads without trouble.
    #[test]
    #[ignore = "reads this PC's Steam folder"]
    fn steams_own_layouts_all_read() {
        let root = games::steam_root().unwrap();
        let mut files: Vec<PathBuf> = std::fs::read_dir(root.join("controller_base/templates")).unwrap().flatten().map(|e| e.path()).collect();
        for d in std::fs::read_dir(root.join("steamapps/workshop/content/241100")).into_iter().flatten().flatten() {
            files.extend(std::fs::read_dir(d.path()).into_iter().flatten().flatten().map(|e| e.path()));
        }
        files.extend(found().into_iter().map(|l| l.path));
        let mut read = 0;
        for f in files {
            let Ok(text) = std::fs::read(&f).map(|b| String::from_utf8_lossy(&b).into_owned()) else { continue };
            // One old template says nothing about which part of the controller its groups are on.
            if !looks_like(&text) || !text.contains("\"preset\"") {
                continue;
            }
            read += 1;
            let r = match import(&text, "x") {
                Ok(r) => r,
                Err(e) if e.starts_with("Nothing to bring in") => continue,
                Err(e) => panic!("{e}: {}", f.display()),
            };
            println!("{:<52} sets {} buttons {} sticks {:?} | {}", f.file_name().unwrap().to_string_lossy(), r.profile.shown_sets(), r.profile.sets[0].buttons.len(), r.profile.sets[0].sticks.each_ref().map(|s| s.mode), r.warnings.join("; "));
        }
        println!("{read} read; {:?}", found().iter().map(|l| (l.game.clone(), l.controller)).collect::<Vec<_>>());
        assert!(read > 40);
    }
}
