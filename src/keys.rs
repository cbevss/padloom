//! Windows virtual-key names. Values are the documented VK_* constants.

pub struct KeyInfo {
    pub vk: u16,
    pub name: &'static str,
}

macro_rules! k {
    ($vk:expr, $name:expr, $group:expr) => {
        KeyInfo { vk: $vk, name: $name }
    };
}

pub static KEYS: &[KeyInfo] = &[
    k!(0x01, "Left click", "Mouse"),
    k!(0x02, "Right click", "Mouse"),
    k!(0x04, "Middle click", "Mouse"),
    k!(0x05, "Mouse back", "Mouse"),
    k!(0x06, "Mouse forward", "Mouse"),
    k!(0x41, "A", "Letters"),
    k!(0x42, "B", "Letters"),
    k!(0x43, "C", "Letters"),
    k!(0x44, "D", "Letters"),
    k!(0x45, "E", "Letters"),
    k!(0x46, "F", "Letters"),
    k!(0x47, "G", "Letters"),
    k!(0x48, "H", "Letters"),
    k!(0x49, "I", "Letters"),
    k!(0x4A, "J", "Letters"),
    k!(0x4B, "K", "Letters"),
    k!(0x4C, "L", "Letters"),
    k!(0x4D, "M", "Letters"),
    k!(0x4E, "N", "Letters"),
    k!(0x4F, "O", "Letters"),
    k!(0x50, "P", "Letters"),
    k!(0x51, "Q", "Letters"),
    k!(0x52, "R", "Letters"),
    k!(0x53, "S", "Letters"),
    k!(0x54, "T", "Letters"),
    k!(0x55, "U", "Letters"),
    k!(0x56, "V", "Letters"),
    k!(0x57, "W", "Letters"),
    k!(0x58, "X", "Letters"),
    k!(0x59, "Y", "Letters"),
    k!(0x5A, "Z", "Letters"),
    k!(0x30, "0", "Numbers"),
    k!(0x31, "1", "Numbers"),
    k!(0x32, "2", "Numbers"),
    k!(0x33, "3", "Numbers"),
    k!(0x34, "4", "Numbers"),
    k!(0x35, "5", "Numbers"),
    k!(0x36, "6", "Numbers"),
    k!(0x37, "7", "Numbers"),
    k!(0x38, "8", "Numbers"),
    k!(0x39, "9", "Numbers"),
    k!(0x20, "Space", "Editing"),
    k!(0x0D, "Enter", "Editing"),
    k!(0x08, "Backspace", "Editing"),
    k!(0x09, "Tab", "Editing"),
    k!(0x1B, "Esc", "Editing"),
    k!(0x2D, "Insert", "Editing"),
    k!(0x2E, "Delete", "Editing"),
    k!(0x24, "Home", "Navigation"),
    k!(0x23, "End", "Navigation"),
    k!(0x21, "Page up", "Navigation"),
    k!(0x22, "Page down", "Navigation"),
    k!(0x26, "Up", "Navigation"),
    k!(0x28, "Down", "Navigation"),
    k!(0x25, "Left", "Navigation"),
    k!(0x27, "Right", "Navigation"),
    k!(0x10, "Shift", "Modifiers"),
    k!(0xA0, "Left Shift", "Modifiers"),
    k!(0xA1, "Right Shift", "Modifiers"),
    k!(0x11, "Ctrl", "Modifiers"),
    k!(0xA2, "Left Ctrl", "Modifiers"),
    k!(0xA3, "Right Ctrl", "Modifiers"),
    k!(0x12, "Alt", "Modifiers"),
    k!(0xA4, "Left Alt", "Modifiers"),
    k!(0xA5, "Right Alt", "Modifiers"),
    k!(0x5B, "Win", "Modifiers"),
    k!(0x5C, "Right Win", "Modifiers"),
    k!(0x5D, "Menu", "Modifiers"),
    k!(0x14, "Caps Lock", "Modifiers"),
    k!(0x70, "F1", "Function"),
    k!(0x71, "F2", "Function"),
    k!(0x72, "F3", "Function"),
    k!(0x73, "F4", "Function"),
    k!(0x74, "F5", "Function"),
    k!(0x75, "F6", "Function"),
    k!(0x76, "F7", "Function"),
    k!(0x77, "F8", "Function"),
    k!(0x78, "F9", "Function"),
    k!(0x79, "F10", "Function"),
    k!(0x7A, "F11", "Function"),
    k!(0x7B, "F12", "Function"),
    k!(0x7C, "F13", "Function"),
    k!(0x7D, "F14", "Function"),
    k!(0x7E, "F15", "Function"),
    k!(0x7F, "F16", "Function"),
    k!(0x80, "F17", "Function"),
    k!(0x81, "F18", "Function"),
    k!(0x82, "F19", "Function"),
    k!(0x83, "F20", "Function"),
    k!(0x84, "F21", "Function"),
    k!(0x85, "F22", "Function"),
    k!(0x86, "F23", "Function"),
    k!(0x87, "F24", "Function"),
    k!(0xBA, ";", "Symbols"),
    k!(0xBB, "=", "Symbols"),
    k!(0xBC, ",", "Symbols"),
    k!(0xBD, "-", "Symbols"),
    k!(0xBE, ".", "Symbols"),
    k!(0xBF, "/", "Symbols"),
    k!(0xC0, "`", "Symbols"),
    k!(0xDB, "[", "Symbols"),
    k!(0xDC, "\\", "Symbols"),
    k!(0xDD, "]", "Symbols"),
    k!(0xDE, "'", "Symbols"),
    k!(0x60, "Num 0", "Numpad"),
    k!(0x61, "Num 1", "Numpad"),
    k!(0x62, "Num 2", "Numpad"),
    k!(0x63, "Num 3", "Numpad"),
    k!(0x64, "Num 4", "Numpad"),
    k!(0x65, "Num 5", "Numpad"),
    k!(0x66, "Num 6", "Numpad"),
    k!(0x67, "Num 7", "Numpad"),
    k!(0x68, "Num 8", "Numpad"),
    k!(0x69, "Num 9", "Numpad"),
    k!(0x6A, "Num *", "Numpad"),
    k!(0x6B, "Num +", "Numpad"),
    k!(0x6D, "Num -", "Numpad"),
    k!(0x6E, "Num .", "Numpad"),
    k!(0x6F, "Num /", "Numpad"),
    k!(0x90, "Num Lock", "Numpad"),
    k!(0x2C, "Print Screen", "System"),
    k!(0x91, "Scroll Lock", "System"),
    k!(0x13, "Pause", "System"),
    k!(0xAD, "Mute", "Media"),
    k!(0xAE, "Volume down", "Media"),
    k!(0xAF, "Volume up", "Media"),
    k!(0xB3, "Play / Pause", "Media"),
    k!(0xB0, "Next track", "Media"),
    k!(0xB1, "Previous track", "Media"),
    k!(0xB2, "Stop media", "Media"),
    k!(0xA6, "Browser back", "Media"),
    k!(0xA7, "Browser forward", "Media"),
];

pub fn name(vk: u16) -> String {
    KEYS.iter()
        .find(|k| k.vk == vk)
        .map(|k| k.name.to_string())
        .unwrap_or_else(|| format!("VK 0x{vk:02X}"))
}

pub fn is_mouse(vk: u16) -> bool {
    matches!(vk, 0x01 | 0x02 | 0x04 | 0x05 | 0x06)
}

/// A program and what it is started with, of one line as Windows takes it.
pub fn split_command(command: &str) -> (String, String) {
    let (program, rest) = match command.strip_prefix('"') {
        Some(c) => c.split_once('"').unwrap_or((c, "")),
        None => command.split_once(' ').map_or((command, ""), |(p, a)| (p, a)),
    };
    let rest = if command.starts_with('"') { rest.strip_prefix(' ').unwrap_or(rest) } else { rest };
    (program.to_string(), rest.to_string())
}

pub fn join_command(program: &str, with: &str) -> String {
    let program = program.replace('"', "");
    let program = if program.contains(' ') || program.is_empty() && !with.is_empty() { format!("\"{program}\"") } else { program };
    if with.is_empty() { program } else { format!("{program} {with}") }
}
