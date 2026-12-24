//! The on-screen keyboard: typing with the controller, for a chat box, a launcher or a login.
//!
//! It shows the keys of the keyboard layout Windows is using and presses real keys, so what comes
//! out is what that keyboard would type, in any language. While it is up the controller belongs to
//! it: nothing the controller is bound to fires, and games see it at rest. The window never takes
//! the keyboard or the mouse, so the box being typed in stays the one in front.

use crate::mapping::PadSnapshot;
use crate::model::{Btn, ControllerKind, Side};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// What a key on the screen does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Does {
    /// The key at this place on a real keyboard (its scan code).
    Key(u16),
    Backspace,
    Tab,
    Caps,
    Enter,
    Shift,
    /// The layout's third characters, which AltGr gives on a real keyboard.
    Third,
    Escape,
    Paste,
    Space,
    Left,
    Right,
    Close,
}

#[derive(Clone, PartialEq, Debug)]
struct Cap {
    does: Does,
    /// Its left edge and width, in keys.
    x: f32,
    w: f32,
    /// What it types plain, with Shift, and with AltGr; empty for nothing.
    says: [String; 3],
}

impl Cap {
    /// A letter: Caps Lock changes it.
    fn letter(&self) -> bool {
        !self.says[0].is_empty() && self.says[1] != self.says[0] && self.says[0].to_uppercase() == self.says[1]
    }
}

/// How wide the whole keyboard is, in keys.
const ACROSS: f32 = 15.0;

/// What the US layout has at each place, for when Windows doesn't say.
const US: [(u16, &str); 47] = [
    (0x29, "`~"), (0x02, "1!"), (0x03, "2@"), (0x04, "3#"), (0x05, "4$"), (0x06, "5%"), (0x07, "6^"), (0x08, "7&"), (0x09, "8*"), (0x0A, "9("), (0x0B, "0)"), (0x0C, "-_"), (0x0D, "=+"),
    (0x10, "qQ"), (0x11, "wW"), (0x12, "eE"), (0x13, "rR"), (0x14, "tT"), (0x15, "yY"), (0x16, "uU"), (0x17, "iI"), (0x18, "oO"), (0x19, "pP"), (0x1A, "[{"), (0x1B, "]}"), (0x2B, "\\|"),
    (0x1E, "aA"), (0x1F, "sS"), (0x20, "dD"), (0x21, "fF"), (0x22, "gG"), (0x23, "hH"), (0x24, "jJ"), (0x25, "kK"), (0x26, "lL"), (0x27, ";:"), (0x28, "'\""),
    (0x2C, "zZ"), (0x2D, "xX"), (0x2E, "cC"), (0x2F, "vV"), (0x30, "bB"), (0x31, "nN"), (0x32, "mM"), (0x33, ",<"), (0x34, ".>"), (0x35, "/?"),
];

fn us(scan: u16) -> [String; 3] {
    let mut c = US.iter().find(|k| k.0 == scan).map_or("", |k| k.1).chars();
    let mut next = || c.next().map(String::from).unwrap_or_default();
    [next(), next(), String::new()]
}

/// The rows of keys, with what each types asked of `says`.
fn rows(says: impl Fn(u16) -> [String; 3]) -> Vec<Vec<Cap>> {
    let mut out: Vec<Vec<Cap>> = Vec::new();
    let mut row = |keys: Vec<(Does, f32)>| {
        let mut x = 0.0;
        out.push(
            keys.into_iter()
                .map(|(does, w)| {
                    let cap = Cap { does, x, w, says: if let Does::Key(s) = does { says(s) } else { Default::default() } };
                    x += w;
                    cap
                })
                .collect(),
        );
    };
    let run = |a: u16, b: u16| (a..=b).map(|s| (Does::Key(s), 1.0)).collect::<Vec<_>>();
    // European keyboards have one more key, beside the left Shift. It is shown when it types
    // something no other key does.
    let extra = says(0x56);
    let extra = !extra[0].is_empty() && (0x02..=0x35u16).chain([0x29, 0x2B]).all(|s| says(s)[0] != extra[0]);
    let third = (0x02..=0x35u16).any(|s| !says(s)[2].is_empty());
    row([vec![(Does::Key(0x29), 1.0)], run(0x02, 0x0D), vec![(Does::Backspace, 2.0)]].concat());
    row([vec![(Does::Tab, 1.5)], run(0x10, 0x1B), vec![(Does::Key(0x2B), 1.5)]].concat());
    row([vec![(Does::Caps, 1.75)], run(0x1E, 0x28), vec![(Does::Enter, 2.25)]].concat());
    let shift = if extra { vec![(Does::Shift, 1.75), (Does::Key(0x56), 1.0)] } else { vec![(Does::Shift, 2.75)] };
    row([shift, run(0x2C, 0x35), vec![(Does::Paste, 2.25)]].concat());
    let (space, third) = if third { (5.0, vec![(Does::Third, 2.0)]) } else { (7.0, vec![]) };
    row([vec![(Does::Escape, 2.0)], third, vec![(Does::Space, space), (Does::Left, 1.5), (Does::Right, 1.5), (Does::Close, 3.0)]].concat());
    out
}

/// What to send to Windows.
#[derive(Clone, PartialEq, Debug)]
enum Out {
    /// A key by its place, with Shift or not.
    Tap { scan: u16, extended: bool, shift: bool, letter: bool },
    /// Characters as they are, for what AltGr would give.
    Text(String),
    Paste,
}

/// Something held down: when it next repeats.
#[derive(Clone, Copy, Default)]
struct Held {
    down: bool,
    next: f64,
}

impl Held {
    /// Whether it counts as pressed now: when it goes down, then again and again while held.
    fn step(&mut self, down: bool, now: f64, wait: f64, every: f64) -> bool {
        if !down {
            self.down = false;
            return false;
        }
        if !self.down {
            *self = Held { down: true, next: now + wait };
            return true;
        }
        if now >= self.next {
            self.next = now + every;
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Phase {
    #[default]
    Shut,
    /// Just opened: waits for the button that opened it to be let go.
    Opening,
    Open,
    /// Just shut: keeps the controller until everything is let go, so the button that shut it
    /// doesn't fire what it is bound to.
    Closing,
}

#[derive(Default)]
struct Keyboard {
    phase: Phase,
    rows: Vec<Vec<Cap>>,
    row: usize,
    col: usize,
    /// Where moving up and down aims for, so passing a wide key doesn't lose the column.
    aim: f32,
    caps: bool,
    /// Shift and AltGr from the triggers, and pressed on the screen for the next key only.
    shift: bool,
    third: bool,
    shift_once: bool,
    third_once: bool,
    /// Up at the top of the screen instead of the bottom.
    top: bool,
    kind: Option<ControllerKind>,
    accent: [u8; 3],
    held: [Held; 9],
    was: PadSnapshot,
    /// Counts up whenever it looks different, so it is drawn again.
    drawn: u64,
    fed: Option<Instant>,
}

/// A text in the language Padloom shows.
fn ts(text: &str) -> String {
    crate::lang::tr(text).to_string()
}

/// Padloom's own colour, until the engine says which one is chosen.
const OWN: [u8; 3] = [0x7C, 0x6C, 0xFF];

fn at_rest(s: &PadSnapshot) -> bool {
    !s.buttons.iter().any(|b| *b) && s.triggers.iter().all(|t| *t < 0.3) && s.sticks.iter().flatten().all(|v| v.abs() < 0.4)
}

impl Keyboard {
    fn open(&mut self, rows: Vec<Vec<Cap>>) {
        *self = Keyboard { phase: Phase::Opening, rows, row: 2, col: 5, kind: self.kind, accent: self.accent, top: self.top, caps: false, drawn: self.drawn + 1, ..Default::default() };
        self.aim = self.centre();
    }

    fn close(&mut self) {
        if matches!(self.phase, Phase::Open | Phase::Opening) {
            self.phase = Phase::Closing;
            self.drawn += 1;
        }
    }

    fn cap(&self) -> &Cap {
        &self.rows[self.row][self.col]
    }

    fn centre(&self) -> f32 {
        self.cap().x + self.cap().w / 2.0
    }

    fn shifted(&self) -> bool {
        self.shift || self.shift_once
    }

    fn thirds(&self) -> bool {
        self.third || self.third_once
    }

    /// What a key would type as things stand.
    fn shows<'a>(&self, c: &'a Cap) -> &'a str {
        if self.thirds() {
            return &c.says[2];
        }
        &c.says[(self.shifted() != (self.caps && c.letter())) as usize]
    }

    fn step(&mut self, side: i32, down: i32) {
        if side != 0 {
            let n = self.rows[self.row].len() as i32;
            self.col = (self.col as i32 + side).rem_euclid(n) as usize;
            self.aim = self.centre();
        }
        if down != 0 {
            self.row = (self.row as i32 + down).rem_euclid(self.rows.len() as i32) as usize;
            let off = |c: &Cap| (c.x + c.w / 2.0 - self.aim).abs() - c.w / 2.0;
            self.col = (0..self.rows[self.row].len()).min_by(|a, b| off(&self.rows[self.row][*a]).total_cmp(&off(&self.rows[self.row][*b]))).unwrap_or(0);
        }
    }

    fn press(&mut self, does: Does, out: &mut Vec<Out>) {
        let tap = |scan, extended| Out::Tap { scan, extended, shift: false, letter: false };
        match does {
            Does::Key(scan) => {
                let cap = self.rows.iter().flatten().find(|c| c.does == does).cloned();
                let Some(cap) = cap else { return };
                if self.thirds() {
                    if !cap.says[2].is_empty() {
                        out.push(Out::Text(cap.says[2].clone()));
                    }
                } else {
                    out.push(Out::Tap { scan, extended: false, shift: self.shifted() != (self.caps && cap.letter()), letter: cap.letter() });
                }
                (self.shift_once, self.third_once) = (false, false);
            }
            Does::Backspace => out.push(tap(0x0E, false)),
            Does::Tab => out.push(Out::Tap { scan: 0x0F, extended: false, shift: self.shifted(), letter: false }),
            Does::Enter => out.push(tap(0x1C, false)),
            Does::Escape => out.push(tap(0x01, false)),
            Does::Space => out.push(tap(0x39, false)),
            Does::Left => out.push(Out::Tap { scan: 0x4B, extended: true, shift: self.shift, letter: false }),
            Does::Right => out.push(Out::Tap { scan: 0x4D, extended: true, shift: self.shift, letter: false }),
            Does::Paste => out.push(Out::Paste),
            Does::Caps => self.caps = !self.caps,
            Does::Shift => self.shift_once = !self.shift_once,
            Does::Third => self.third_once = !self.third_once,
            Does::Close => self.close(),
        }
    }

    /// One look at the controller. Says whether the keyboard has it, and what to type.
    fn feed(&mut self, s: &PadSnapshot, now: f64) -> (bool, Vec<Out>) {
        let mut out = Vec::new();
        match self.phase {
            Phase::Shut => return (false, out),
            Phase::Opening => {
                if at_rest(s) {
                    self.phase = Phase::Open;
                    self.was = *s;
                }
                return (true, out);
            }
            Phase::Closing => {
                if at_rest(s) {
                    self.phase = Phase::Shut;
                }
                // The very look it is let go in still counts as the keyboard's.
                return (true, out);
            }
            Phase::Open => {}
        }
        let before = (self.row, self.col, self.caps, self.shifted(), self.thirds(), self.top);
        let on = |b: Btn| s.buttons[b.index()];
        let fresh = |b: Btn| s.buttons[b.index()] && !self.was.buttons[b.index()];
        let (caps, side, enter, close) = (fresh(Btn::LStick), fresh(Btn::RStick), fresh(Btn::Start), fresh(Btn::B));
        let [x, y] = s.sticks[0];
        let (flat, tall) = (x.abs() > 0.55 && x.abs() >= y.abs(), y.abs() > 0.55 && y.abs() > x.abs());
        self.shift = s.triggers[0] > 0.4;
        self.third = s.triggers[1] > 0.4 && self.rows.iter().flatten().any(|c| c.does == Does::Third);
        let moves = [
            (on(Btn::DLeft) || (flat && x < 0.0), (-1, 0)),
            (on(Btn::DRight) || (flat && x > 0.0), (1, 0)),
            (on(Btn::DUp) || (tall && y > 0.0), (0, -1)),
            (on(Btn::DDown) || (tall && y < 0.0), (0, 1)),
        ];
        for (n, (down, (side, dy))) in moves.into_iter().enumerate() {
            if self.held[n].step(down, now, 0.32, 0.085) {
                self.step(side, dy);
            }
        }
        for (n, (b, does)) in [(Btn::X, Does::Backspace), (Btn::Y, Does::Space), (Btn::LB, Does::Left), (Btn::RB, Does::Right)].into_iter().enumerate() {
            if self.held[4 + n].step(on(b), now, 0.42, 0.045) {
                self.press(does, &mut out);
            }
        }
        // The chosen key repeats too, when it is one that types; the rest act once.
        let does = self.cap().does;
        let first = !self.held[8].down;
        if self.held[8].step(on(Btn::A), now, 0.42, 0.06) && (first || matches!(does, Does::Key(_) | Does::Backspace | Does::Space | Does::Left | Does::Right)) {
            self.press(does, &mut out);
        }
        if caps {
            self.press(Does::Caps, &mut out);
        }
        if side {
            self.top = !self.top;
        }
        if enter {
            self.press(Does::Enter, &mut out);
        }
        if close {
            self.close();
        }
        self.was = *s;
        if before != (self.row, self.col, self.caps, self.shifted(), self.thirds(), self.top) {
            self.drawn += 1;
        }
        (true, out)
    }
}

// ---- Windows ----

static BOARD: Mutex<Option<Keyboard>> = Mutex::new(None);
static DRAWING: AtomicBool = AtomicBool::new(false);

fn board<T>(f: impl FnOnce(&mut Keyboard) -> T) -> T {
    f(BOARD.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| Keyboard { accent: OWN, ..Default::default() }))
}

/// The keyboard layout of the window in front.
fn layout() -> HKL {
    unsafe {
        let hkl = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()));
        if hkl.is_null() { GetKeyboardLayout(0) } else { hkl }
    }
}

/// What the key at a place types in a layout: plain, with Shift, and with AltGr.
fn typed(hkl: HKL, scan: u16) -> [String; 3] {
    let one = |held: &[VIRTUAL_KEY]| unsafe {
        let vk = MapVirtualKeyExW(scan as u32, MAPVK_VSC_TO_VK_EX, hkl);
        let mut keys = [0u8; 256];
        held.iter().for_each(|k| keys[*k as usize] = 0x80);
        let mut buf = [0u16; 8];
        // 4: leave alone any accent that is waiting for its letter.
        let n = ToUnicodeEx(vk, scan as u32, keys.as_ptr(), buf.as_mut_ptr(), buf.len() as i32, 4, hkl);
        // Below zero is an accent that waits for the next letter: it is shown as it looks alone.
        let text = String::from_utf16_lossy(&buf[..(n.unsigned_abs() as usize).min(buf.len())]);
        if text.chars().any(|c| c.is_control() || c == ' ') { String::new() } else { text }
    };
    let plain = one(&[]);
    let third = one(&[VK_CONTROL, VK_MENU]);
    [plain.clone(), one(&[VK_SHIFT]), if third == plain { String::new() } else { third }]
}

/// Opens the keyboard, or shuts it when it is up.
pub fn toggle() {
    let hkl = layout();
    let read = rows(|s| typed(hkl, s));
    let read = if read[1].iter().all(|c| c.says[0].is_empty()) { rows(us) } else { read };
    let opened = board(|b| {
        b.fed = Some(Instant::now());
        match b.phase {
            Phase::Open | Phase::Opening => {
                b.close();
                false
            }
            _ => {
                b.open(read);
                true
            }
        }
    });
    if opened && !DRAWING.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("padloom-keyboard".into()).spawn(show);
    }
}

/// Whether an input is one the keyboard itself uses while it is up, so it can't also shut it.
pub fn takes(input: &crate::scripts::HotInput) -> bool {
    use crate::scripts::HotInput::*;
    let used = match input {
        Key(_) => false,
        Trigger(_) => true,
        Pad(b) => !matches!(b, Btn::Back | Btn::Guide | Btn::Touchpad | Btn::Misc1),
    };
    used && DRAWING.load(Ordering::Acquire) && board(|b| b.phase != Phase::Shut)
}

/// Shuts it if it is up: mapping was turned off, say.
pub fn shut() {
    if DRAWING.load(Ordering::Acquire) {
        board(|b| b.phase = Phase::Shut);
    }
}

/// Gives it the controller's state. Says whether the keyboard has the controller, in which case
/// nothing else should see what is pressed.
pub fn feed(s: &PadSnapshot, kind: ControllerKind, accent: [u8; 3], now: f64) -> bool {
    if !DRAWING.load(Ordering::Acquire) {
        return false;
    }
    let (has, out) = board(|b| {
        b.fed = Some(Instant::now());
        if (b.kind, b.accent) != (Some(kind), accent) {
            (b.kind, b.accent, b.drawn) = (Some(kind), accent, b.drawn + 1);
        }
        b.feed(s, now)
    });
    for o in out {
        match o {
            // With the real Caps Lock on, Windows turns letters round; turned round first, they
            // come out as the screen shows them.
            Out::Tap { scan, extended, shift, letter } => crate::output::tap_scan(scan, extended, shift != (letter && unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0)),
            Out::Text(text) => crate::output::type_text(&text),
            Out::Paste => {
                let v = unsafe { MapVirtualKeyExW(b'V' as u32, MAPVK_VK_TO_VSC, layout()) } as u16;
                crate::output::paste(if v == 0 { 0x2F } else { v });
            }
        }
    }
    has
}

type Dots = Vec<u8>;

/// The keyboard as a picture: width, height, and dots as blue, green, red and how solid.
fn paint(b: &Keyboard, scale: f32) -> (i32, i32, Dots) {
    const PANEL: [u8; 3] = [0x17, 0x18, 0x1C];
    const KEY: [u8; 3] = [0x2A, 0x2C, 0x32];
    const DARK: [u8; 3] = [0x20, 0x21, 0x26];
    const TEXT: [u8; 3] = [0xF2, 0xF3, 0xF6];
    const MUTED: [u8; 3] = [0xA2, 0xA6, 0xB0];
    let px = |v: f32| (v * scale).round();
    let (unit, gap, pad, foot) = (px(56.0), px(6.0), px(16.0), px(40.0));
    let w = (unit * ACROSS + pad * 2.0 - gap) as i32;
    let h = (unit * b.rows.len() as f32 + pad * 2.0 - gap + foot) as i32;
    let mix = |a: [u8; 3], b: [u8; 3], t: f32| [0, 1, 2].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t).round() as u8);
    let mut out = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            let old_bmp = SelectObject(dc, bmp);
            let dots = std::slice::from_raw_parts_mut(bits as *mut u8, out.len());
            for d in dots.chunks_exact_mut(4) {
                d[..3].copy_from_slice(&[PANEL[2], PANEL[1], PANEL[0]]);
            }
            // How far inside a rounded box a dot is; under nothing is outside.
            let inside = |x: f32, y: f32, r: [f32; 4], round: f32| {
                let dx = (r[0] + round - x).max(x - (r[2] - round)).max(0.0);
                let dy = (r[1] + round - y).max(y - (r[3] - round)).max(0.0);
                round - (dx * dx + dy * dy).sqrt()
            };
            let mut fill = |r: [f32; 4], round: f32, c: [u8; 3]| {
                for y in r[1].max(0.0) as i32..(r[3].ceil() as i32).min(h) {
                    for x in r[0].max(0.0) as i32..(r[2].ceil() as i32).min(w) {
                        let a = (inside(x as f32 + 0.5, y as f32 + 0.5, r, round) + 0.5).clamp(0.0, 1.0);
                        let i = ((y * w + x) * 4) as usize;
                        for k in 0..3 {
                            dots[i + k] = (dots[i + k] as f32 + (c[2 - k] as f32 - dots[i + k] as f32) * a).round() as u8;
                        }
                    }
                }
            };
            // The keys go down first, then every word on top of them.
            let mut words: Vec<(String, f32, bool, [u8; 3], [f32; 4], u32)> = Vec::new();
            for (r, row) in b.rows.iter().enumerate() {
                for (n, c) in row.iter().enumerate() {
                    let (left, top) = (pad + c.x * unit, pad + r as f32 * unit);
                    let at = [left.round(), top.round(), (left + c.w * unit - gap).round(), (top + unit - gap).round()];
                    let here = (r, n) == (b.row, b.col);
                    let lit = match c.does {
                        Does::Shift => b.shifted(),
                        Does::Third => b.thirds(),
                        Does::Caps => b.caps,
                        _ => false,
                    };
                    let types = matches!(c.does, Does::Key(_) | Does::Space);
                    let base = if types { KEY } else { DARK };
                    fill([at[0], at[1] + px(2.0), at[2], at[3] + px(2.0)], px(8.0), mix(PANEL, [0, 0, 0], 0.55));
                    fill(at, px(8.0), if here { b.accent } else if lit { mix(base, b.accent, 0.45) } else { base });
                    let ink = if here { [255; 3] } else { TEXT };
                    let label = match c.does {
                        Does::Key(_) => {
                            let now = b.shows(c).to_string();
                            // The other character sits small in the corner, as printed on a key.
                            if !b.thirds() && !c.letter() && c.says[1] != c.says[0] {
                                let other = if now == c.says[0] { &c.says[1] } else { &c.says[0] };
                                words.push((other.clone(), 12.0, false, if here { [255; 3] } else { MUTED }, [at[0], at[1] + px(3.0), at[2] - px(8.0), at[1] + px(20.0)], DT_RIGHT));
                            }
                            words.push((now, 21.0, true, ink, at, DT_CENTER));
                            continue;
                        }
                        Does::Space => ts("Space"),
                        Does::Backspace => ts("Backspace"),
                        Does::Tab => "Tab".into(),
                        Does::Caps => "Caps".into(),
                        Does::Enter => "Enter".into(),
                        Does::Shift => "Shift".into(),
                        Does::Third => "AltGr".into(),
                        Does::Escape => "Esc".into(),
                        Does::Paste => ts("Paste"),
                        Does::Left => "\u{2190}".into(),
                        Does::Right => "\u{2192}".into(),
                        Does::Close => ts("Close"),
                    };
                    words.push((label, 14.0, true, if here { ink } else { MUTED }, at, DT_CENTER));
                }
            }
            SetBkMode(dc, 1);
            let write = |text: &str, size: f32, strong: bool, colour: [u8; 3], at: [f32; 4], how: u32| -> f32 {
                let wide: Vec<u16> = text.encode_utf16().collect();
                let face: Vec<u16> = if strong { "Segoe UI Semibold\0" } else { "Segoe UI\0" }.encode_utf16().collect();
                let font = CreateFontW(-(px(size) as i32), 0, 0, 0, if strong { 600 } else { 400 }, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr());
                let old = SelectObject(dc, font);
                let mut room = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut room, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                if at[2] > at[0] {
                    SetTextColor(dc, colour[0] as u32 | (colour[1] as u32) << 8 | (colour[2] as u32) << 16);
                    let mut r = RECT { left: at[0] as i32, top: at[1] as i32, right: at[2] as i32, bottom: at[3] as i32 };
                    DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut r, how | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                }
                SelectObject(dc, old);
                DeleteObject(font);
                room.right as f32
            };
            // Along the foot: what each button does, in the names printed on this controller.
            let kind = b.kind.unwrap_or(ControllerKind::Xbox);
            let sign = |b: Btn| match (kind.is_playstation(), b) {
                (true, Btn::A) => "\u{2715}".to_string(),
                (true, Btn::B) => "\u{25CB}".to_string(),
                (true, Btn::X) => "\u{2610}".to_string(),
                (true, Btn::Y) => "\u{25B3}".to_string(),
                (false, Btn::LB) if kind != ControllerKind::Nintendo => "LB".to_string(),
                (false, Btn::RB) if kind != ControllerKind::Nintendo => "RB".to_string(),
                (false, Btn::RStick) => "RS".to_string(),
                (false, Btn::Start) if kind != ControllerKind::Nintendo => "Menu".to_string(),
                _ => kind.label(b).to_string(),
            };
            let l2 = if kind == ControllerKind::Xbox { "LT" } else { kind.trigger_label(Side::Left) };
            let both = format!("{} {}", sign(Btn::LB), sign(Btn::RB));
            let foot_of = [
                (sign(Btn::A), "Type"), (sign(Btn::X), "Backspace"), (sign(Btn::Y), "Space"), (sign(Btn::Start), "Enter"), (l2.to_string(), "Shift"), (both, "Move the cursor"), (sign(Btn::RStick), "Move the keyboard"), (sign(Btn::B), "Close"),
            ];
            let mid = [h as f32 - foot - px(8.0) + px(6.0), h as f32 - px(8.0)];
            let texts: Vec<(String, String)> = foot_of.into_iter().map(|(s, t)| (s, if t == "Enter" || t == "Shift" { t.to_string() } else { ts(t) })).collect();
            // It is written as large as fits across.
            let none = [0.0; 4];
            let sizes = |k: f32| texts.iter().map(|(s, t)| (write(s, 12.5 * k, true, TEXT, none, 0) + px(14.0 * k), write(t, 12.5 * k, false, MUTED, none, 0))).collect::<Vec<_>>();
            let across = |v: &[(f32, f32)], k: f32| v.iter().map(|(a, b)| a + b).sum::<f32>() + px(6.0 * k) * v.len() as f32 + px(16.0 * k) * (v.len() - 1) as f32;
            let room = w as f32 - pad * 2.0;
            let mut k = 1.0;
            let mut wide = sizes(k);
            while across(&wide, k) > room && k > 0.6 {
                k -= 0.05;
                wide = sizes(k);
            }
            let mut x = ((w as f32 - across(&wide, k)) / 2.0).max(pad).round();
            let mut foot_words = Vec::new();
            for ((s, t), (a, c)) in texts.iter().zip(&wide) {
                let c_y = (mid[0] + mid[1]) / 2.0;
                fill([x, c_y - px(10.0), x + a, c_y + px(10.0)], px(6.0), KEY);
                foot_words.push((s, true, TEXT, [x, mid[0], x + a, mid[1]], DT_CENTER));
                x += a + px(6.0 * k);
                foot_words.push((t, false, MUTED, [x, mid[0], x + c + px(4.0), mid[1]], DT_LEFT));
                x += c + px(16.0 * k);
            }
            for (text, size, strong, colour, at, how) in &words {
                write(text, *size, *strong, *colour, *at, *how);
            }
            for (text, strong, colour, at, how) in foot_words {
                write(text, 12.5 * k, strong, colour, at, how);
            }
            GdiFlush();
            // Rounded corners and a hairline round the edge.
            let whole = [0.0, 0.0, w as f32, h as f32];
            for y in 0..h {
                for x in 0..w {
                    let far = inside(x as f32 + 0.5, y as f32 + 0.5, whole, px(16.0));
                    // Away from the corners the rounding alone doesn't say how near the edge is.
                    let far = far.min(x as f32 + 0.5).min(y as f32 + 0.5).min(w as f32 - x as f32 - 0.5).min(h as f32 - y as f32 - 0.5);
                    let a = (far + 0.5).clamp(0.0, 1.0);
                    let rim = (1.5 * scale.max(1.0) - far).clamp(0.0, 1.0);
                    let i = ((y * w + x) * 4) as usize;
                    for k in 0..3 {
                        out[i + k] = ((dots[i + k] as f32 + (0x44 as f32 - dots[i + k] as f32) * rim) * a) as u8;
                    }
                    out[i + 3] = (255.0 * a) as u8;
                }
            }
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    (w, h, out)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Keeps the window showing what the keyboard says until it is shut.
fn show() {
    unsafe {
        let class: Vec<u16> = "PadloomKeyboard\0".encode_utf16().collect();
        let module = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null());
        let mut shown = 0;
        while !hwnd.is_null() {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            let picture = board(|b| {
                // The controller was unplugged, or went to sleep.
                if b.fed.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                    b.phase = Phase::Shut;
                }
                match b.phase {
                    Phase::Shut => None,
                    Phase::Closing => Some(None),
                    _ if b.drawn == shown => Some(None),
                    _ => {
                        shown = b.drawn;
                        let (area, _) = crate::toast::screen();
                        let scale = ((area.bottom - area.top) as f32 / 1000.0).min((area.right - area.left) as f32 / 900.0).clamp(0.7, 3.0);
                        Some(Some((paint(b, scale), area, scale, b.top)))
                    }
                }
            });
            match picture {
                None => break,
                Some(None) => {
                    if board(|b| b.phase == Phase::Closing) {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                }
                Some(Some(((w, h, dots), area, scale, top))) => {
                    let gap = (28.0 * scale) as i32;
                    let at = POINT { x: (area.left + area.right - w) / 2, y: if top { area.top + gap } else { area.bottom - h - gap } };
                    crate::toast::put_picture(hwnd, at, w, h, &dots, 250);
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        if !hwnd.is_null() {
            DestroyWindow(hwnd);
        }
    }
    DRAWING.store(false, Ordering::Release);
}

/// Dev aid, for `--keyboard-picture`: the keyboard as it would look on this PC.
pub fn sample(shift: bool, kind: ControllerKind) -> (i32, i32, Dots) {
    let hkl = layout();
    let mut b = Keyboard { accent: OWN, kind: Some(kind), ..Default::default() };
    b.open(rows(|s| typed(hkl, s)));
    b.shift = shift;
    paint(&b, 1.4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up() -> Keyboard {
        let mut k = Keyboard::default();
        k.open(rows(us));
        assert_eq!(k.feed(&PadSnapshot::default(), 0.0), (true, vec![]));
        k
    }

    fn with(buttons: &[Btn]) -> PadSnapshot {
        let mut s = PadSnapshot::default();
        buttons.iter().for_each(|b| s.buttons[b.index()] = true);
        s
    }

    /// The window itself, on a screen that isn't the main one: it opens there, takes nothing from
    /// the window in front, moves with the controller and goes away. No key is pressed.
    #[test]
    #[ignore = "opens the keyboard on the second screen"]
    fn the_window_opens_and_shuts() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect, IsWindowVisible};
        unsafe { std::env::set_var("PADLOOM_NOTES_OTHER_SCREEN", "1") };
        let (area, _) = crate::toast::screen();
        assert!(area.left != 0 || area.top != 0, "there is no second screen");
        let class: Vec<u16> = "PadloomKeyboard\0".encode_utf16().collect();
        let front = unsafe { GetForegroundWindow() };
        let began = Instant::now();
        let hold = |s: &PadSnapshot, ms: u64| {
            let until = Instant::now() + Duration::from_millis(ms);
            let mut has = false;
            while Instant::now() < until {
                has = feed(s, ControllerKind::PlayStation, OWN, began.elapsed().as_secs_f64());
                std::thread::sleep(Duration::from_millis(4));
            }
            has
        };
        toggle();
        assert!(hold(&PadSnapshot::default(), 400), "it has the controller while it is up");
        let place = board(|b| (b.row, b.col));
        hold(&with(&[Btn::DRight]), 60);
        assert!(hold(&PadSnapshot::default(), 300));
        assert_ne!(place, board(|b| (b.row, b.col)), "the D-pad moves it");
        unsafe {
            let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
            assert!(!hwnd.is_null() && IsWindowVisible(hwnd) != 0);
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut r);
            assert!(r.left >= area.left && r.right <= area.right && r.top >= area.top && r.bottom <= area.bottom, "all of it is on that screen: {} {} {} {}", r.left, r.top, r.right, r.bottom);
            assert_eq!(front, GetForegroundWindow(), "the window in front stays in front");
            if let Ok(path) = std::env::var("PADLOOM_SHOT") {
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let screen = GetDC(std::ptr::null_mut());
                let dc = CreateCompatibleDC(screen);
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
                let old = SelectObject(dc, bmp);
                BitBlt(dc, 0, 0, w, h, screen, r.left, r.top, SRCCOPY);
                let dots = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let rgba = dots.chunks_exact(4).flat_map(|d| [d[2], d[1], d[0], 255]).collect();
                image::RgbaImage::from_raw(w as u32, h as u32, rgba).unwrap().save(path).unwrap();
                SelectObject(dc, old);
                DeleteObject(bmp);
                DeleteDC(dc);
                ReleaseDC(std::ptr::null_mut(), screen);
            }
        }
        toggle();
        assert!(!hold(&PadSnapshot::default(), 500), "it gives the controller back");
        assert!(unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) }.is_null());
    }

    /// Presses and lets go of a button.
    fn tap(k: &mut Keyboard, b: Btn, t: &mut f64) -> Vec<Out> {
        *t += 0.1;
        let out = k.feed(&with(&[b]), *t).1;
        *t += 0.05;
        assert!(k.feed(&PadSnapshot::default(), *t).1.is_empty());
        out
    }

    fn key(scan: u16, shift: bool) -> Vec<Out> {
        let letter = rows(us).iter().flatten().any(|c| c.does == Does::Key(scan) && c.letter());
        vec![Out::Tap { scan, extended: false, shift, letter }]
    }

    #[test]
    fn every_row_is_as_wide_as_the_keyboard() {
        for r in rows(us) {
            let last = r.last().unwrap();
            assert_eq!(last.x + last.w, ACROSS, "{r:?}");
        }
        // A layout with a third character on a key gets AltGr, and one more key where it has one.
        let german = |s: u16| match s {
            0x10 => ["q".into(), "Q".into(), "@".into()],
            0x56 => ["<".into(), ">".into(), "|".into()],
            s => us(s),
        };
        let r = rows(german);
        assert!(r[4].iter().any(|c| c.does == Does::Third) && r[3].iter().any(|c| c.does == Does::Key(0x56)));
        assert!(r.iter().all(|r| r.last().unwrap().x + r.last().unwrap().w == ACROSS));
        assert!(!rows(us)[4].iter().any(|c| c.does == Does::Third));
    }

    #[test]
    fn it_moves_and_types_with_the_controller() {
        let (mut k, mut t) = (up(), 0.0);
        // It starts on G.
        assert_eq!(tap(&mut k, Btn::A, &mut t), key(0x22, false));
        tap(&mut k, Btn::DRight, &mut t);
        assert_eq!(tap(&mut k, Btn::A, &mut t), key(0x23, false));
        // Down to the space bar and back up lands on the key it left.
        tap(&mut k, Btn::DDown, &mut t);
        tap(&mut k, Btn::DDown, &mut t);
        assert_eq!(k.cap().does, Does::Space);
        tap(&mut k, Btn::DUp, &mut t);
        tap(&mut k, Btn::DUp, &mut t);
        assert_eq!(k.cap().does, Does::Key(0x23));
        assert_eq!(tap(&mut k, Btn::X, &mut t), key(0x0E, false));
        assert_eq!(tap(&mut k, Btn::Y, &mut t), key(0x39, false));
        assert_eq!(tap(&mut k, Btn::Start, &mut t), key(0x1C, false));
        assert_eq!(tap(&mut k, Btn::LB, &mut t), vec![Out::Tap { scan: 0x4B, extended: true, shift: false, letter: false }]);
    }

    #[test]
    fn capitals_come_from_the_trigger_the_shift_key_or_caps() {
        let (mut k, mut t) = (up(), 0.0);
        let mut s = with(&[Btn::A]);
        s.triggers[0] = 1.0;
        t += 0.1;
        assert_eq!(k.feed(&s, t).1, key(0x22, true));
        k.feed(&PadSnapshot::default(), t + 0.05);
        // Caps: letters are capitals, and Shift with it gives small ones; digits are left alone.
        tap(&mut k, Btn::LStick, &mut t);
        assert_eq!(tap(&mut k, Btn::A, &mut t), key(0x22, true));
        (k.row, k.col) = (0, 1);
        assert_eq!(tap(&mut k, Btn::A, &mut t), key(0x02, false));
        tap(&mut k, Btn::LStick, &mut t);
        // Shift pressed on the screen counts for one key.
        (k.row, k.col) = (3, 0);
        assert!(tap(&mut k, Btn::A, &mut t).is_empty());
        (k.row, k.col) = (2, 5);
        assert_eq!(tap(&mut k, Btn::A, &mut t), key(0x22, true));
        assert_eq!(tap(&mut k, Btn::A, &mut t), key(0x22, false));
    }

    #[test]
    fn a_held_button_repeats_but_enter_does_not() {
        let mut k = up();
        let count = |k: &mut Keyboard, b: Btn, from: f64| (0..100).map(|n| k.feed(&with(&[b]), from + n as f64 * 0.01).1.len()).sum::<usize>();
        assert!((8..20).contains(&count(&mut k, Btn::X, 1.0)));
        k.feed(&PadSnapshot::default(), 2.5);
        assert_eq!(count(&mut k, Btn::Start, 3.0), 1);
        k.feed(&PadSnapshot::default(), 4.5);
        // On a key that types, holding the button repeats; on Enter it doesn't.
        assert!(count(&mut k, Btn::A, 5.0) > 5);
        k.feed(&PadSnapshot::default(), 6.5);
        k.col = k.rows[2].len() - 1;
        assert_eq!(k.cap().does, Does::Enter);
        assert_eq!(count(&mut k, Btn::A, 7.0), 1);
    }

    #[test]
    fn the_buttons_that_open_and_shut_it_do_nothing_else() {
        let mut k = Keyboard::default();
        assert_eq!(k.feed(&with(&[Btn::A]), 0.0), (false, vec![]));
        k.open(rows(us));
        // Still held from opening it: the keyboard has the controller, and nothing is typed.
        assert_eq!(k.feed(&with(&[Btn::A]), 0.1), (true, vec![]));
        k.feed(&PadSnapshot::default(), 0.2);
        assert_eq!(k.feed(&with(&[Btn::B]), 0.3), (true, vec![]));
        assert_eq!(k.phase, Phase::Closing);
        assert!(k.feed(&with(&[Btn::B]), 0.4).0 && k.feed(&PadSnapshot::default(), 0.5).0);
        assert_eq!(k.feed(&with(&[Btn::B]), 0.6), (false, vec![]));
    }

    #[test]
    fn third_characters_are_typed_as_they_are() {
        let mut k = Keyboard::default();
        k.open(rows(|s| if s == 0x10 { ["q".into(), "Q".into(), "@".into()] } else { us(s) }));
        k.feed(&PadSnapshot::default(), 0.0);
        (k.row, k.col) = (1, 1);
        let mut s = with(&[Btn::A]);
        s.triggers[1] = 1.0;
        assert_eq!(k.feed(&s, 0.1).1, vec![Out::Text("@".into())]);
    }

    #[test]
    fn windows_says_what_the_keys_type() {
        // Whatever layout this PC has, its letter rows type something and it draws.
        let hkl = layout();
        let r = rows(|s| typed(hkl, s));
        assert!(r[1].iter().filter(|c| !c.says[0].is_empty()).count() >= 10 && r[2].iter().any(Cap::letter));
        let (w, h, dots) = sample(false, ControllerKind::PlayStation);
        assert_eq!(dots.len(), (w * h * 4) as usize);
        assert_eq!((dots[3], dots[((h / 2 * w + w / 2) * 4 + 3) as usize]), (0, 255));
    }
}
