//! Knows recent Logitech and Razer mice and works out which one is plugged in, so the keyboard &
//! mouse picture can show a drawing of that mouse with the buttons it really has.
//! Buttons Windows never reports (DPI buttons and the like) are read from the mouse itself:
//! Logitech mice over HID++ notifications, Razer mice from their special-key report.

use crate::lighting::hid_paths;
use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

const LOGITECH: u16 = 0x046D;
const RAZER: u16 = 0x1532;

/// A button Windows has no key code for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Extra {
    /// One button that steps through the DPI levels.
    Dpi,
    DpiUp,
    DpiDown,
    /// Thumb button that drops the DPI while held.
    Sniper,
    /// Button behind the wheel that isn't for DPI (wheel mode, profile).
    Top,
    /// Button under the thumb (gestures).
    Thumb,
}
const EXTRAS: usize = 6;

/// The parts of a mouse picture that can light. Each picture's map marks its pixels with these.
pub mod part {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    /// The wheel is two halves: both light for a middle click, one for a scroll.
    pub const WHEEL_UP: u8 = 3;
    pub const WHEEL_DOWN: u8 = 4;
    pub const FORWARD: u8 = 5;
    pub const BACK: u8 = 6;
    /// Thumb button in front of the side buttons (sniper, DPI shift).
    pub const CLUTCH: u8 = 7;
    /// The two buttons on the outer edge of the left button, front one first.
    pub const EDGE_1: u8 = 8;
    pub const EDGE_2: u8 = 9;
    /// Buttons behind the wheel, front one first.
    pub const TOP_1: u8 = 10;
    pub const TOP_2: u8 = 11;
    pub const TOP_3: u8 = 12;
    /// The first of up to twelve thumb-grid buttons; the rest follow in order.
    pub const THUMB_1: u8 = 13;
    pub const GESTURE: u8 = 26;
}

/// A drawing of one mouse from above: the picture, and a map the same size that says for every
/// pixel which part it belongs to (grey level, a `part` number) and how much of it (alpha).
pub struct Pic {
    pub slug: &'static str,
    pub base: &'static [u8],
    pub map: &'static [u8],
    /// The same mouse with its own colours and markings, any size, without transparency: the
    /// picture's outline is used to cut it out.
    pub skin: &'static [u8],
    /// Thumb-grid buttons in the picture: none, 6 or 12.
    pub thumbs: u8,
}

macro_rules! pic {
    ($slug:literal, $thumbs:literal) => {
        Pic { slug: $slug, base: include_bytes!(concat!("../assets/mice/", $slug, ".png")), map: include_bytes!(concat!("../assets/mice/", $slug, ".map.png")), skin: include_bytes!(concat!("../assets/mice/", $slug, ".skin.png")), thumbs: $thumbs }
    };
}

impl Model {
    /// The picture to draw: the one made for this model while design is on and it has one.
    pub fn shown(&self, design: bool) -> &'static Pic {
        self.designed.filter(|_| design).unwrap_or(self.pic)
    }
}

pub struct Model {
    pub name: &'static str,
    vendor: u16,
    /// Words the mouse's own name contains, lower case.
    names: &'static [&'static str],
    /// USB product IDs, where the name alone isn't enough.
    pids: &'static [u16],
    pub pic: &'static Pic,
    /// A drawing made for this very model, with its own button shapes. Shown instead of `pic`
    /// while mouse design is on.
    pub designed: Option<&'static Pic>,
    /// Buttons Windows has no key for, and the part of the picture each one lights.
    pub extras: &'static [(Extra, u8)],
}

/// The plain mouse drawn when no known mouse is connected.
pub static GENERIC: Model = Model { name: "Mouse", vendor: 0, names: &[], pids: &[], pic: &VIPER_V3, designed: None, extras: &[] };

// One picture per shell; several models share one.
static SUPERSTRIKE: Pic = pic!("superstrike", 0);
// Drawn for the X3 itself. It is its own design, so its picture is also its skin.
static PRO_X3: Pic = Pic { slug: "pro-x3", base: include_bytes!("../assets/mice/pro-x3.png"), map: include_bytes!("../assets/mice/pro-x3.map.png"), skin: include_bytes!("../assets/mice/pro-x3.png"), thumbs: 0 };
static G305: Pic = pic!("g305", 0);
static DEX: Pic = pic!("superlight-2-dex", 0);
static G502X: Pic = pic!("g502-x", 0);
static G502: Pic = pic!("g502", 0);
static MX_MASTER: Pic = pic!("mx-master", 0);
static G403: Pic = pic!("g403", 0);
static G604: Pic = pic!("g604", 6);
static G705: Pic = pic!("g705", 0);
static G903: Pic = pic!("g903", 0);
static G309: Pic = pic!("g309", 0);
static MX_ANYWHERE: Pic = pic!("mx-anywhere", 0);
static VIPER_V2: Pic = pic!("viper-v2-pro", 0);
static VIPER_V3: Pic = pic!("viper-v3-pro", 0);
static VIPER_MINI: Pic = pic!("viper-mini", 0);
static VIPER_MINI_SE: Pic = pic!("viper-mini-signature", 0);
static DEATHADDER_V2: Pic = pic!("deathadder-v2", 0);
static DEATHADDER_V2_MINI: Pic = pic!("deathadder-v2-mini", 0);
static DEATHADDER_V3: Pic = pic!("deathadder-v3-pro", 0);
static BASILISK: Pic = pic!("basilisk-v3", 0);
static COBRA: Pic = pic!("cobra-pro", 0);
static NAGA: Pic = pic!("naga-v2-pro", 12);
static OROCHI: Pic = pic!("orochi", 0);
static PRO_CLICK_MINI: Pic = pic!("proclick-mini", 0);
static PRO_CLICK: Pic = pic!("razer-proclick", 0);

/// Every picture, for checking them.
#[cfg(test)]
pub static PICS: &[&Pic] = &[&PRO_X3, &SUPERSTRIKE, &G305, &DEX, &G502X, &G502, &MX_MASTER, &G403, &G604, &G705, &G903, &G309, &MX_ANYWHERE, &VIPER_V2, &VIPER_V3, &VIPER_MINI, &VIPER_MINI_SE, &DEATHADDER_V2, &DEATHADDER_V2_MINI, &DEATHADDER_V3, &BASILISK, &COBRA, &NAGA, &OROCHI, &PRO_CLICK_MINI, &PRO_CLICK];

include!("mice_more.rs");

use Extra::*;
use part::*;
const ONE_DPI: &[(Extra, u8)] = &[(Dpi, TOP_1)];
const TWO_DPI: &[(Extra, u8)] = &[(DpiUp, TOP_1), (DpiDown, TOP_2)];
// G502: DPI up and down on the edge of the left button, the DPI-shift thumb button, and the
// profile button behind the wheel-mode switch (which is mechanical and never reports).
const G502_EXTRAS: &[(Extra, u8)] = &[(DpiUp, EDGE_1), (DpiDown, EDGE_2), (Sniper, CLUTCH), (Top, TOP_2)];
const BASILISK_EXTRAS: &[(Extra, u8)] = &[(DpiUp, TOP_1), (DpiDown, TOP_2), (Sniper, CLUTCH)];
const BASILISK_V3_EXTRAS: &[(Extra, u8)] = &[(Top, TOP_1), (Dpi, TOP_2), (Sniper, CLUTCH)];

/// Most specific names first: the first model whose name or product ID matches wins.
pub static MODELS: &[Model] = &[
    // Logitech
    Model { name: "Logitech G502 X", vendor: LOGITECH, names: &["g502 x"], pids: &[], pic: &G502X, designed: None, extras: G502_EXTRAS },
    Model { name: "Logitech G502", vendor: LOGITECH, names: &["g502"], pids: &[], pic: &G502, designed: None, extras: G502_EXTRAS },
    Model { name: "Logitech G305", vendor: LOGITECH, names: &["g305", "g304"], pids: &[], pic: &G305, designed: None, extras: ONE_DPI },
    Model { name: "Logitech G309", vendor: LOGITECH, names: &["g309"], pids: &[], pic: &G309, designed: None, extras: ONE_DPI },
    Model { name: "Logitech G203", vendor: LOGITECH, names: &["g203", "g102"], pids: &[], pic: &G305, designed: None, extras: ONE_DPI },
    Model { name: "Logitech G403", vendor: LOGITECH, names: &["g403"], pids: &[], pic: &G403, designed: None, extras: ONE_DPI },
    Model { name: "Logitech G703", vendor: LOGITECH, names: &["g703"], pids: &[], pic: &G403, designed: None, extras: ONE_DPI },
    Model { name: "Logitech G603", vendor: LOGITECH, names: &["g603"], pids: &[], pic: &G403, designed: None, extras: ONE_DPI },
    Model { name: "Logitech G604", vendor: LOGITECH, names: &["g604"], pids: &[], pic: &G604, designed: None, extras: &[(DpiUp, EDGE_1), (DpiDown, EDGE_2), (Top, TOP_2)] },
    Model { name: "Logitech G903", vendor: LOGITECH, names: &["g903", "g900"], pids: &[], pic: &G903, designed: None, extras: &[(Top, TOP_1), (DpiUp, TOP_2), (DpiDown, TOP_3)] },
    Model { name: "Logitech G705", vendor: LOGITECH, names: &["g705"], pids: &[], pic: &G705, designed: None, extras: ONE_DPI },
    Model { name: "Logitech PRO X3 Superstrike", vendor: LOGITECH, names: &["x3 superstrike"], pids: &[], pic: &SUPERSTRIKE, designed: Some(&PRO_X3), extras: &[] },
    Model { name: "Logitech PRO X Superstrike", vendor: LOGITECH, names: &["superstrike"], pids: &[], pic: &SUPERSTRIKE, designed: None, extras: &[] },
    Model { name: "Logitech PRO X Superlight 2 DEX", vendor: LOGITECH, names: &["superlight 2 dex", "pro x 2 dex"], pids: &[], pic: &DEX, designed: None, extras: &[] },
    Model { name: "Logitech PRO X Superlight 2", vendor: LOGITECH, names: &["superlight 2", "pro x 2"], pids: &[], pic: &SUPERSTRIKE, designed: None, extras: &[] },
    Model { name: "Logitech PRO X Superlight", vendor: LOGITECH, names: &["superlight", "pro x wireless"], pids: &[], pic: &SUPERSTRIKE, designed: None, extras: &[] },
    Model { name: "Logitech PRO 2 Lightspeed", vendor: LOGITECH, names: &["pro 2"], pids: &[], pic: &SUPERSTRIKE, designed: None, extras: &[] },
    Model { name: "Logitech G PRO Wireless", vendor: LOGITECH, names: &["pro wireless", "g pro"], pids: &[], pic: &SUPERSTRIKE, designed: None, extras: &[] },
    Model { name: "Logitech MX Master 3", vendor: LOGITECH, names: &["mx master"], pids: &[], pic: &MX_MASTER, designed: None, extras: &[(Top, TOP_1), (Thumb, GESTURE)] },
    Model { name: "Logitech MX Anywhere 3", vendor: LOGITECH, names: &["mx anywhere"], pids: &[], pic: &MX_ANYWHERE, designed: None, extras: &[(Top, TOP_1)] },
    // Razer
    Model { name: "Razer Viper V3 Pro", vendor: RAZER, names: &["viper v3 pro"], pids: &[0x00C0, 0x00C1], pic: &VIPER_V3, designed: None, extras: &[] },
    Model { name: "Razer Viper V3 HyperSpeed", vendor: RAZER, names: &["viper v3 hyperspeed"], pids: &[0x00B8], pic: &VIPER_V3, designed: None, extras: &[] },
    Model { name: "Razer Viper V2 Pro", vendor: RAZER, names: &["viper v2 pro"], pids: &[0x00A5, 0x00A6], pic: &VIPER_V2, designed: None, extras: &[] },
    Model { name: "Razer Viper Ultimate", vendor: RAZER, names: &["viper ultimate"], pids: &[0x007A, 0x007B], pic: &VIPER_V2, designed: None, extras: &[] },
    Model { name: "Razer Viper Mini Signature Edition", vendor: RAZER, names: &["viper mini signature", "viper mini se"], pids: &[0x009E, 0x009F], pic: &VIPER_MINI_SE, designed: None, extras: &[] },
    Model { name: "Razer Viper Mini", vendor: RAZER, names: &["viper mini"], pids: &[0x008A], pic: &VIPER_MINI, designed: None, extras: ONE_DPI },
    Model { name: "Razer Viper 8KHz", vendor: RAZER, names: &["viper 8khz", "viper 8k"], pids: &[0x0091], pic: &VIPER_V2, designed: None, extras: &[] },
    Model { name: "Razer Viper", vendor: RAZER, names: &["viper"], pids: &[0x0078], pic: &VIPER_V2, designed: None, extras: &[] },
    Model { name: "Razer DeathAdder V3 Pro", vendor: RAZER, names: &["deathadder v3 pro"], pids: &[0x00B6, 0x00B7], pic: &DEATHADDER_V3, designed: None, extras: &[] },
    Model { name: "Razer DeathAdder V3 HyperSpeed", vendor: RAZER, names: &["deathadder v3 hyperspeed"], pids: &[0x00C4, 0x00C5], pic: &DEATHADDER_V3, designed: None, extras: &[] },
    Model { name: "Razer DeathAdder V3", vendor: RAZER, names: &["deathadder v3"], pids: &[0x00B2], pic: &DEATHADDER_V3, designed: None, extras: &[] },
    Model { name: "Razer DeathAdder V2 Pro", vendor: RAZER, names: &["deathadder v2 pro"], pids: &[0x007C, 0x007D], pic: &DEATHADDER_V2, designed: None, extras: TWO_DPI },
    Model { name: "Razer DeathAdder V2 Mini", vendor: RAZER, names: &["deathadder v2 mini"], pids: &[0x008C], pic: &DEATHADDER_V2_MINI, designed: None, extras: ONE_DPI },
    Model { name: "Razer DeathAdder V2 X HyperSpeed", vendor: RAZER, names: &["deathadder v2 x"], pids: &[0x009C], pic: &DEATHADDER_V2, designed: None, extras: TWO_DPI },
    Model { name: "Razer DeathAdder V2", vendor: RAZER, names: &["deathadder v2"], pids: &[0x0084], pic: &DEATHADDER_V2, designed: None, extras: TWO_DPI },
    Model { name: "Razer DeathAdder Essential", vendor: RAZER, names: &["deathadder essential"], pids: &[0x006E, 0x0098], pic: &DEATHADDER_V2, designed: None, extras: &[] },
    Model { name: "Razer Basilisk V3 Pro", vendor: RAZER, names: &["basilisk v3 pro"], pids: &[0x00AA, 0x00AB], pic: &BASILISK, designed: None, extras: BASILISK_V3_EXTRAS },
    Model { name: "Razer Basilisk V3 X HyperSpeed", vendor: RAZER, names: &["basilisk v3 x"], pids: &[0x00B9], pic: &BASILISK, designed: None, extras: &[(Dpi, TOP_1), (Sniper, CLUTCH)] },
    Model { name: "Razer Basilisk V3", vendor: RAZER, names: &["basilisk v3"], pids: &[0x0099, 0x00CB], pic: &BASILISK, designed: None, extras: BASILISK_V3_EXTRAS },
    Model { name: "Razer Basilisk Ultimate", vendor: RAZER, names: &["basilisk ultimate"], pids: &[0x0086, 0x0088], pic: &BASILISK, designed: None, extras: BASILISK_EXTRAS },
    Model { name: "Razer Basilisk X HyperSpeed", vendor: RAZER, names: &["basilisk x"], pids: &[0x0083], pic: &BASILISK, designed: None, extras: ONE_DPI },
    Model { name: "Razer Basilisk V2", vendor: RAZER, names: &["basilisk v2", "basilisk"], pids: &[0x0085], pic: &BASILISK, designed: None, extras: BASILISK_EXTRAS },
    Model { name: "Razer Cobra Pro", vendor: RAZER, names: &["cobra pro"], pids: &[0x00AF, 0x00B0], pic: &COBRA, designed: None, extras: TWO_DPI },
    Model { name: "Razer Cobra", vendor: RAZER, names: &["cobra"], pids: &[0x00A3], pic: &COBRA, designed: None, extras: ONE_DPI },
    Model { name: "Razer Naga V2 Pro", vendor: RAZER, names: &["naga v2 pro"], pids: &[0x00A7, 0x00A8], pic: &NAGA, designed: None, extras: &[(Top, TOP_1), (Dpi, TOP_2)] },
    Model { name: "Razer Naga V2 HyperSpeed", vendor: RAZER, names: &["naga v2 hyperspeed"], pids: &[0x00B4], pic: &NAGA, designed: None, extras: &[(Top, TOP_1)] },
    Model { name: "Razer Naga Pro", vendor: RAZER, names: &["naga pro"], pids: &[0x008F, 0x0090], pic: &NAGA, designed: None, extras: TWO_DPI },
    Model { name: "Razer Naga X", vendor: RAZER, names: &["naga x"], pids: &[0x0096], pic: &NAGA, designed: None, extras: ONE_DPI },
    Model { name: "Razer Orochi V2", vendor: RAZER, names: &["orochi"], pids: &[0x0094, 0x0095], pic: &OROCHI, designed: None, extras: ONE_DPI },
    Model { name: "Razer Pro Click Mini", vendor: RAZER, names: &["pro click mini"], pids: &[0x009A], pic: &PRO_CLICK_MINI, designed: None, extras: &[(Top, TOP_1)] },
    Model { name: "Razer Pro Click", vendor: RAZER, names: &["pro click"], pids: &[0x0077, 0x0080], pic: &PRO_CLICK, designed: None, extras: ONE_DPI },
];

/// Lower case, with everything but letters and digits turned into single spaces, and a space at each end.
pub(crate) fn normalise(name: &str) -> String {
    let mut out = String::from(" ");
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// A name as it is compared: without a "(Wireless)" after it, and with "+" spelt out so an
/// "Air +" is never taken for the "Air".
fn key(name: &str) -> String {
    normalise(&name.split(" (").next().unwrap_or(name).replace('+', " plus "))
}

/// One of the mice known only by name: the one called exactly this, else (unless `exact`) the
/// one with the longest name that is all there.
fn more(name: &str, exact: bool) -> Option<&'static Model> {
    let have = key(name);
    if let Some(m) = MORE.iter().find(|m| key(m.name) == have) {
        return Some(m);
    }
    let whole = normalise(&name.replace('+', " plus "));
    MORE.iter().filter(|m| !exact && whole.contains(&key(m.name))).max_by_key(|m| m.name.len())
}

/// A mouse with a picture of its own that is also one of the mice whose extra buttons are read:
/// its own picture, with those buttons.
fn with_extras(own: &'static Model, family: Option<&'static Model>) -> &'static Model {
    let Some(family) = family.filter(|f| !f.extras.is_empty()) else { return own };
    static MADE: Mutex<Vec<&'static Model>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = made.iter().find(|m| m.name == own.name && std::ptr::eq(m.extras, family.extras)) {
        return m;
    }
    let m: &'static Model = Box::leak(Box::new(Model { name: own.name, vendor: family.vendor, names: &[], pids: &[], pic: own.pic, designed: None, extras: family.extras }));
    made.push(m);
    m
}

/// The model of a mouse, from its maker, product ID and the name it gives itself. A mouse with
/// a picture of its own gets that one rather than a near relative's.
pub fn find(vendor: u16, pid: u16, name: &str) -> Option<&'static Model> {
    let family = family(vendor, pid, name);
    match more(name, true) {
        Some(own) => Some(with_extras(own, family)),
        None => family.or_else(|| more(name, false)),
    }
}

/// One of the Logitech and Razer mice Padloom knows the buttons of.
fn family(vendor: u16, pid: u16, name: &str) -> Option<&'static Model> {
    let of_vendor = || MODELS.iter().filter(move |m| m.vendor == vendor);
    if let Some(m) = of_vendor().find(|m| m.pids.contains(&pid)) {
        return Some(m);
    }
    let name = normalise(name);
    of_vendor().find(|m| m.names.iter().any(|n| name.contains(&format!(" {n} "))))
}

// ---- What is connected ----

struct Found {
    /// The device path it was found on.
    key: String,
    name: String,
    model: Option<&'static Model>,
}

static FOUND: Mutex<Vec<Found>> = Mutex::new(Vec::new());
static HELD: [AtomicBool; EXTRAS] = [const { AtomicBool::new(false) }; EXTRAS];
/// When each extra button last fired without a press and release of its own (ms on `clock`).
static FLASH: [AtomicU64; EXTRAS] = [const { AtomicU64::new(0) }; EXTRAS];
const FLASH_MS: u64 = 220;

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn found() -> std::sync::MutexGuard<'static, Vec<Found>> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner())
}

fn publish(key: &str, name: String, model: Option<&'static Model>) {
    let mut f = found();
    f.retain(|x| x.key != key);
    f.push(Found { key: key.to_string(), name, model });
}

static DESIGN: AtomicBool = AtomicBool::new(true);
/// Standard is on: Padloom's own mouse is drawn, whatever is connected.
static PLAIN: AtomicBool = AtomicBool::new(false);

/// The mouse follows the keyboard's look: Realistic is the connected mouse with its own colours
/// and markings, Basic is its shape in plain grey, Standard is Padloom's own mouse.
pub fn set_look(look: crate::keyboards::KeyboardLook) {
    use crate::keyboards::KeyboardLook as Look;
    DESIGN.store(look == Look::Realistic, Ordering::Relaxed);
    PLAIN.store(look == Look::Standard, Ordering::Relaxed);
}

/// Whether mice are drawn with their own colours and markings (the setting on the Keyboard & mouse page).
/// See [`Model::shown`].
pub fn design() -> bool {
    DESIGN.load(Ordering::Relaxed)
}


/// Dev aid: PADLOOM_SNAPSHOT_MOUSE=<name> draws that mouse whatever is plugged in.
fn forced() -> Option<&'static Model> {
    static FORCED: OnceLock<Option<&'static Model>> = OnceLock::new();
    *FORCED.get_or_init(|| {
        let name = std::env::var("PADLOOM_SNAPSHOT_MOUSE").ok()?;
        MODELS.iter().chain(MORE).find(|m| normalise(m.name).contains(&normalise(&name)))
    })
}

/// A mouse of another maker, which only the battery reading can name: the first connected
/// device it found that is a mouse Padloom has a picture of.
fn from_battery() -> Option<&'static Model> {
    crate::battery::connected_names().iter().filter(|(kind, _)| matches!(kind, crate::battery::Kind::Mouse | crate::battery::Kind::Generic)).find_map(|(_, name)| more(name, false))
}

/// The connected mouse's model, or the plain mouse when it isn't a known one.
pub fn current() -> &'static Model {
    if PLAIN.load(Ordering::Relaxed) {
        return &GENERIC;
    }
    if let Some(m) = forced() {
        return m;
    }
    let f = found();
    let known = in_use(&f).or_else(|| f.iter().rev().find(|x| x.model.is_some())).and_then(|x| x.model);
    drop(f);
    known.or_else(from_battery).unwrap_or(&GENERIC)
}

/// The found mouse that moved or clicked last, when more than one is connected.
fn in_use(f: &[Found]) -> Option<&Found> {
    let last = LAST_USED.load(Ordering::Relaxed);
    if last == 0 {
        return None;
    }
    f.iter().find(|x| x.model.is_some() && ids(&x.key).is_some_and(|(v, p)| (v as u32) << 16 | p as u32 == last))
}

/// The name of the connected Logitech or Razer mouse and whether its shape is known.
pub fn detected() -> Option<(String, bool)> {
    if let Some(m) = forced() {
        return Some((m.name.to_string(), true));
    }
    let f = found();
    let pick = in_use(&f).or_else(|| f.iter().rev().find(|x| x.model.is_some())).or(f.last());
    if let Some(m) = pick.and_then(|x| x.model) {
        return Some((m.name.to_string(), true));
    }
    let unknown = pick.map(|x| x.name.clone());
    drop(f);
    from_battery().map(|m| (m.name.to_string(), true)).or(unknown.map(|n| (n, false)))
}

/// Is this extra button held (or did it just fire)?
pub fn extra_down(e: Extra) -> bool {
    let i = e as usize;
    let at = FLASH[i].load(Ordering::Relaxed);
    HELD[i].load(Ordering::Relaxed) || (at != 0 && clock().saturating_sub(at) < FLASH_MS)
}

/// Dev aid for snapshots: shows every one of the mouse's own buttons as held.
pub fn show_extras() {
    for h in &HELD {
        h.store(true, Ordering::Relaxed);
    }
}

fn flash(e: Extra) {
    FLASH[e as usize].store(clock(), Ordering::Relaxed);
}

/// Starts looking for mice in the background. Safe to call every frame.
pub fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-mice".into()).spawn(scan);
        let _ = std::thread::Builder::new().name("padloom-mouse-used".into()).spawn(watch_use);
    });
}

/// Maker and product ID (as one number) of the Logitech or Razer mouse that last moved or clicked.
static LAST_USED: AtomicU32 = AtomicU32::new(0);

/// Windows says which mouse each movement came from; that is how two connected mice are told apart.
fn watch_use() {
    use windows_sys::Win32::UI::Input::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_INPUT {
            let mut header: RAWINPUTHEADER = unsafe { std::mem::zeroed() };
            let mut size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
            let got = unsafe { GetRawInputData(l as _, RID_HEADER, &mut header as *mut _ as _, &mut size, size) };
            if got == size && !header.hDevice.is_null() {
                // Looking a mouse up by name is slow; each one is only looked up once.
                thread_local!(static SEEN: std::cell::RefCell<Vec<(isize, u32)>> = const { std::cell::RefCell::new(Vec::new()) });
                let device = header.hDevice as isize;
                let id = SEEN.with(|seen| {
                    let mut seen = seen.borrow_mut();
                    if let Some((_, id)) = seen.iter().find(|(d, _)| *d == device) {
                        return *id;
                    }
                    let mut name = [0u16; 512];
                    let mut len = name.len() as u32;
                    let n = unsafe { GetRawInputDeviceInfoW(header.hDevice, RIDI_DEVICENAME, name.as_mut_ptr() as _, &mut len) };
                    let path = if n > 0 && (n as usize) <= name.len() { String::from_utf16_lossy(&name[..n as usize]) } else { String::new() };
                    let id = ids(&path).filter(|(v, _)| *v == LOGITECH || *v == RAZER).map_or(0, |(v, p)| (v as u32) << 16 | p as u32);
                    if seen.len() > 64 {
                        seen.clear();
                    }
                    seen.push((device, id));
                    id
                });
                if id != 0 {
                    LAST_USED.store(id, Ordering::Relaxed);
                }
            }
        }
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
    unsafe {
        // A hidden message-only window of a ready-made class, with our own message handler.
        let class = crate::platform::wide("STATIC");
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
        if hwnd.is_null() {
            return;
        }
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc as *const () as usize as isize);
        // Mice (usage page 1, usage 2), also while another window is in front.
        let want = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
        if RegisterRawInputDevices(&want, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) == 0 {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

/// Maker and product ID from a device path, USB or Bluetooth.
pub(crate) fn ids(path: &str) -> Option<(u16, u16)> {
    let p = path.to_ascii_lowercase();
    let hex_after = |tag: &str, skip: usize| -> Option<u16> {
        let at = p.find(tag)? + tag.len() + skip;
        u16::from_str_radix(p.get(at..at + 4)?, 16).ok()
    };
    // USB paths say vid_046d&pid_c54f; Bluetooth ones say vid&0002046d_pid&b023 or vid&02046d_pid&b023.
    let vid = hex_after("vid_", 0).or_else(|| hex_after("vid&0002", 0)).or_else(|| hex_after("vid&02", 0))?;
    let pid = hex_after("pid_", 0).or_else(|| hex_after("pid&", 0))?;
    Some((vid, pid))
}

struct Handle(HANDLE);
// A device handle can be used from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn open(path: &str, access: u32) -> Option<Handle> {
    let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let h = unsafe { CreateFileW(wide.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

/// What kind of HID collection a path is, and the name the device gives itself.
pub(crate) struct Probe {
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: u16,
    pub output_len: u16,
    pub product: String,
}

pub(crate) fn probe(path: &str) -> Option<Probe> {
    // No access asked for: enough to ask what the device is, and it works on mice and keyboards too.
    let h = open(path, 0)?;
    unsafe {
        let mut pp: PHIDP_PREPARSED_DATA = std::mem::zeroed();
        if HidD_GetPreparsedData(h.0, &mut pp) == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let ok = HidP_GetCaps(pp, &mut caps) == HIDP_STATUS_SUCCESS;
        HidD_FreePreparsedData(pp);
        if !ok {
            return None;
        }
        let mut buf = [0u16; 127];
        let product = if HidD_GetProductString(h.0, buf.as_mut_ptr() as _, (buf.len() * 2) as u32) != 0 {
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..n])
        } else {
            String::new()
        };
        Some(Probe { usage_page: caps.UsagePage, usage: caps.Usage, input_len: caps.InputReportByteLength, output_len: caps.OutputReportByteLength, product })
    }
}

fn scan() {
    let mut known: HashSet<String> = HashSet::new();
    loop {
        let paths: Vec<String> = hid_paths().into_iter().filter(|p| ids(p).is_some_and(|(v, _)| v == LOGITECH || v == RAZER)).collect();
        known.retain(|k| paths.contains(k));
        found().retain(|f| paths.contains(&f.key));
        for path in &paths {
            if known.contains(path) {
                continue;
            }
            let (Some((vid, pid)), Some(info)) = (ids(path), probe(path)) else { continue };
            known.insert(path.clone());
            let is_mouse = info.usage_page == 1 && info.usage == 2;
            let vendor_defined = info.usage_page >= 0xFF00;
            if vid == LOGITECH && vendor_defined && info.input_len == 20 && info.output_len == 20 {
                // The HID++ channel: ask the mouse itself what it is, and listen for its buttons.
                let path = path.clone();
                let _ = std::thread::Builder::new().name("padloom-hidpp".into()).spawn(move || hidpp(path));
            } else if is_mouse {
                // A receiver calls itself "USB Receiver"; what's paired with it comes over HID++.
                let model = find(vid, pid, &info.product);
                if model.is_some() || (vid == RAZER && !info.product.is_empty()) {
                    publish(path, info.product, model);
                }
            } else if vid == RAZER {
                let path = path.clone();
                let _ = std::thread::Builder::new().name("padloom-razer".into()).spawn(move || razer(path));
            }
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

/// Reads reports on its own thread and hands them over, so the caller can wait with a timeout.
fn reader(h: Handle) -> Receiver<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().name("padloom-mouse-read".into()).spawn(move || {
        let h = h;
        let mut buf = [0u8; 256];
        loop {
            let mut n = 0u32;
            let ok = unsafe { ReadFile(h.0, buf.as_mut_ptr(), buf.len() as u32, &mut n, std::ptr::null_mut()) } != 0;
            if !ok || tx.send(buf[..n as usize].to_vec()).is_err() {
                return;
            }
        }
    });
    rx
}

// ---- Logitech HID++ 2.0 ----

/// Marks our own questions, so answers to other software's (G HUB) aren't taken for ours.
const SW: u8 = 0x0B;
const FEATURE_NAME: u16 = 0x0005;
const FEATURE_ONBOARD_PROFILES: u16 = 0x8100;
const FEATURE_REPROG_CONTROLS: u16 = 0x1B04;
/// Control IDs of buttons the mouse reports when software has taken them over.
const CID_DPI_CHANGE: u16 = 0x00ED;
const CID_DPI_SWITCH: u16 = 0x00FD;
const CID_SMART_SHIFT: u16 = 0x00C4;
const CID_GESTURE: u16 = 0x00C3;

struct HidppDevice {
    index: u8,
    onboard: u8,
    controls: u8,
    model: Option<&'static Model>,
}

/// Sends one question and waits for its answer. None on an error answer or no answer.
fn ask(w: &Handle, rx: &Receiver<Vec<u8>>, device: u8, feature: u8, function: u8, params: &[u8]) -> Option<Vec<u8>> {
    while rx.try_recv().is_ok() {}
    let mut out = [0u8; 20];
    let call = (function << 4) | SW;
    out[..4].copy_from_slice(&[0x11, device, feature, call]);
    out[4..4 + params.len()].copy_from_slice(params);
    let mut n = 0u32;
    if unsafe { WriteFile(w.0, out.as_ptr(), out.len() as u32, &mut n, std::ptr::null_mut()) } == 0 {
        return None;
    }
    let until = Instant::now() + Duration::from_millis(250);
    loop {
        let r = rx.recv_timeout(until.checked_duration_since(Instant::now())?).ok()?;
        if r.len() < 7 || r[1] != device {
            continue;
        }
        if r[2] == feature && r[3] == call {
            return Some(r);
        }
        if r[2] == 0xFF && r[3] == feature && r[4] == call {
            return None;
        }
    }
}

/// Where a feature lives on this device (0 = it doesn't have it).
fn feature_index(w: &Handle, rx: &Receiver<Vec<u8>>, device: u8, feature: u16) -> u8 {
    ask(w, rx, device, 0x00, 0, &feature.to_be_bytes()).map_or(0, |r| r[4])
}

/// Finds the mouse on this channel: plugged in directly (index 0xFF) or paired to a receiver (1 up).
fn identify(w: &Handle, rx: &Receiver<Vec<u8>>, keyboards: &mut Vec<String>) -> Option<(HidppDevice, String)> {
    for index in [0xFF, 1, 2, 3] {
        let name_at = feature_index(w, rx, index, FEATURE_NAME);
        if name_at == 0 {
            continue;
        }
        // Device type 3 is a mouse and 5 a trackball; keyboards and the rest are left alone.
        // Type 0 is a keyboard: its name is passed on to the keyboard module.
        let kind = ask(w, rx, index, name_at, 2, &[]).map(|r| r[4]);
        if !matches!(kind, Some(0) | Some(3) | Some(5)) {
            continue;
        }
        let Some(len) = ask(w, rx, index, name_at, 0, &[]).map(|r| r[4] as usize) else { continue };
        let mut name = Vec::new();
        while name.len() < len {
            let Some(r) = ask(w, rx, index, name_at, 1, &[name.len() as u8]) else { break };
            let chunk: Vec<u8> = r[4..].iter().copied().take(len - name.len()).take_while(|c| *c != 0).collect();
            if chunk.is_empty() {
                break;
            }
            name.extend(chunk);
        }
        let name = String::from_utf8_lossy(&name).trim().to_string();
        if kind == Some(0) {
            if !name.is_empty() {
                keyboards.push(name);
            }
            continue;
        }
        let device = HidppDevice { index, onboard: feature_index(w, rx, index, FEATURE_ONBOARD_PROFILES), controls: feature_index(w, rx, index, FEATURE_REPROG_CONTROLS), model: find(LOGITECH, 0, &name) };
        return Some((device, name));
    }
    None
}

/// What a report from the mouse says about its extra buttons. `dpi` is the last DPI level seen.
fn hidpp_notification(d: &HidppDevice, r: &[u8], dpi: &mut Option<u8>) {
    if r.len() < 12 || r[1] != d.index {
        return;
    }
    let (feature, event) = (r[2], r[3]);
    if d.onboard != 0 && feature == d.onboard && event == 0x10 {
        // The DPI level changed, which only a DPI button does. Up or down shows which of two it was.
        let level = r[4];
        let has = |e: Extra| d.model.is_some_and(|m| m.extras.iter().any(|(x, _)| *x == e));
        if has(DpiUp) || has(DpiDown) {
            match dpi.map(|was| level.cmp(&was)) {
                Some(std::cmp::Ordering::Less) => flash(DpiDown),
                Some(_) => flash(DpiUp),
                None => {
                    flash(DpiUp);
                    flash(DpiDown);
                }
            }
        }
        flash(Dpi);
        *dpi = Some(level);
    } else if d.controls != 0 && feature == d.controls && event == 0x00 {
        // Buttons taken over by software (G HUB): the report lists every one held right now.
        let held: Vec<u16> = r[4..12].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        for (e, cid) in [(Dpi, CID_DPI_CHANGE), (Sniper, CID_DPI_SWITCH), (Top, CID_SMART_SHIFT), (Thumb, CID_GESTURE)] {
            HELD[e as usize].store(held.contains(&cid), Ordering::Relaxed);
        }
    }
}

fn hidpp(path: String) {
    let (Some(r), Some(w)) = (open(&path, GENERIC_READ), open(&path, GENERIC_WRITE)) else { return };
    let rx = reader(r);
    let mut device: Option<HidppDevice> = None;
    let mut asked: Option<Instant> = None;
    let mut dpi = None;
    loop {
        // A wireless mouse that is off or asleep doesn't answer: keep asking now and then.
        if device.is_none() && asked.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            asked = Some(Instant::now());
            let mut keyboards = Vec::new();
            if let Some((d, name)) = identify(&w, &rx, &mut keyboards) {
                publish(&path, format!("Logitech {name}"), d.model);
                device = Some(d);
            }
            if let Some(name) = keyboards.first() {
                crate::keyboards::offer(&path, LOGITECH, &format!("Logitech {name}"));
            }
        }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(report) => {
                if let Some(d) = &device {
                    hidpp_notification(d, &report, &mut dpi);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    found().retain(|f| f.key != path);
    crate::keyboards::forget(&path);
}

// ---- Razer ----

/// A Razer special-key report: 0x04, then the codes of the special buttons held right now.
fn razer_report(r: &[u8]) -> Option<[bool; 3]> {
    if r.len() < 2 || r[0] != 0x04 {
        return None;
    }
    let held = |code: u8| r[1..].contains(&code);
    // DPI up, DPI down, DPI cycle.
    Some([held(0x20), held(0x21), held(0x52)])
}

fn razer(path: String) {
    // Windows keeps keyboards and mice to itself; the collection the special keys come on opens fine.
    let Some(h) = open(&path, GENERIC_READ) else { return };
    let rx = reader(h);
    while let Ok(report) = rx.recv() {
        if let Some([up, down, cycle]) = razer_report(&report) {
            HELD[DpiUp as usize].store(up, Ordering::Relaxed);
            HELD[DpiDown as usize].store(down, Ordering::Relaxed);
            HELD[Dpi as usize].store(cycle, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_pick_the_most_specific_model() {
        let name = |v, pid, n| find(v, pid, n).map(|m| m.name);
        assert_eq!(name(LOGITECH, 0, "G305 Lightspeed Wireless Gaming Mouse"), Some("Logitech G305"));
        assert_eq!(name(LOGITECH, 0, "G502 X PLUS"), Some("Logitech G502 X"));
        assert_eq!(name(LOGITECH, 0, "G502 HERO Gaming Mouse"), Some("Logitech G502"));
        assert_eq!(name(LOGITECH, 0, "PRO X SUPERLIGHT 2 DEX"), Some("Logitech PRO X Superlight 2 DEX"));
        assert_eq!(name(LOGITECH, 0, "PRO X Wireless"), Some("Logitech PRO X Superlight"));
        assert_eq!(name(LOGITECH, 0, "PRO X3 SUPERSTRIKE"), Some("Logitech PRO X3 Superstrike"));
        assert_eq!(name(LOGITECH, 0, "PRO X2 SUPERSTRIKE"), Some("Logitech PRO X Superstrike"));
        assert_eq!(name(LOGITECH, 0, "USB Receiver"), None);
        // A G5020 is not a G502: whole words only.
        assert_eq!(name(LOGITECH, 0, "G5020"), None);
        assert_eq!(name(RAZER, 0x00A6, ""), Some("Razer Viper V2 Pro"));
        assert_eq!(name(RAZER, 0, "Razer Basilisk V3 Pro"), Some("Razer Basilisk V3 Pro"));
        assert_eq!(name(RAZER, 0, "Razer DeathAdder V2"), Some("Razer DeathAdder V2"));
        // Another maker's mouse with a matching name is not ours.
        assert_eq!(name(0x1234, 0x00A6, "Viper"), None);
    }

    #[test]
    fn every_model_is_reachable_and_drawable() {
        for (i, m) in MODELS.iter().enumerate() {
            // Its own name finds it, not an earlier, vaguer entry.
            assert_eq!(find(m.vendor, 0, m.name).map(|x| x.name), Some(m.name), "{} is shadowed", m.name);
            for pid in m.pids {
                assert_eq!(MODELS.iter().position(|x| x.vendor == m.vendor && x.pids.contains(pid)), Some(i), "product ID {pid:04X} is listed twice");
            }
        }
    }

    #[test]
    fn a_mouse_with_its_own_picture_gets_it() {
        let got = |v, n| find(v, 0, n).map(|m| (m.name, m.pic.slug));
        // Every one of them is found by the name the battery reading gives it, and by no other's.
        for m in MORE {
            assert_eq!(find(0, 0, m.name).map(|x| (x.name, x.pic.slug)), Some((m.name, m.pic.slug)), "{}", m.name);
        }
        // A "+" is part of the name, and what follows the name in brackets is not.
        assert_eq!(got(0, "ATK A9 Air +").map(|x| x.0), Some("ATK A9 Air +"));
        assert_eq!(got(0, "ATK A9 Air").map(|x| x.0), Some("ATK A9 Air"));
        assert_eq!(got(RAZER, "Razer Viper V4 Pro (Wireless)").map(|x| x.0), Some("Razer Viper V4 Pro"));
        assert_eq!(got(0, "Corsair Dark Core RGB Pro Wireless Gaming Mouse").map(|x| x.0), Some("Corsair Dark Core RGB Pro"));
        // Its own picture rather than a near relative's, with the relative's extra buttons kept.
        let own = find(RAZER, 0, "Razer Basilisk V3 Pro 35K").unwrap();
        let relative = find(RAZER, 0, "Razer Basilisk V3 Pro").unwrap();
        assert_eq!((own.name, relative.name), ("Razer Basilisk V3 Pro 35K", "Razer Basilisk V3 Pro"));
        assert_ne!(own.pic.slug, relative.pic.slug);
        assert_eq!(own.extras, relative.extras);
        assert!(std::ptr::eq(own, find(RAZER, 0, "Razer Basilisk V3 Pro 35K").unwrap()), "made once");
        // The Viper Mini SE is the Signature Edition, which already had its picture.
        assert_eq!(got(RAZER, "Razer Viper Mini SE (Wireless)").map(|x| x.1), Some("viper-mini-signature"));
        // Nothing else is taken for one of them.
        assert_eq!(got(0, "USB Receiver"), None);
        assert_eq!(got(0x1234, "Gaming Mouse"), None);
    }

    #[test]
    fn viper_mini_signature_is_its_own_mouse() {
        assert_eq!(find(RAZER, 0, "Razer Viper Mini Signature Edition").map(|m| m.pic.slug), Some("viper-mini-signature"));
        assert_eq!(find(RAZER, 0, "Razer Viper Mini").map(|m| m.pic.slug), Some("viper-mini"));
        assert_eq!(GENERIC.pic.slug, "viper-v3-pro");
        // The X3 has a drawing of its own, shown only while design is on; other Superstrikes don't.
        let x3 = find(LOGITECH, 0, "PRO X3 SUPERSTRIKE").unwrap();
        assert_eq!((x3.shown(true).slug, x3.shown(false).slug), ("pro-x3", "superstrike"));
        let x2 = find(LOGITECH, 0, "PRO X2 SUPERSTRIKE").unwrap();
        assert_eq!(x2.shown(true).slug, "superstrike");
    }

    #[test]
    fn device_paths_give_maker_and_product() {
        assert_eq!(ids(r"\\?\hid#vid_046d&pid_c54f&mi_02&col01#8&1f056881&0&0000#{4d1e55b2}"), Some((0x046D, 0xC54F)));
        assert_eq!(ids(r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002046d_PID&b023#9&1#{4d1e55b2}"), Some((0x046D, 0xB023)));
        assert_eq!(ids(r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&021532_pid&0095#9"), Some((0x1532, 0x0095)));
        assert_eq!(ids(r"\\?\hid#something_else"), None);
    }

    fn g502() -> HidppDevice {
        HidppDevice { index: 1, onboard: 9, controls: 7, model: find(LOGITECH, 0, "G502") }
    }

    fn lit() -> Vec<Extra> {
        [Dpi, DpiUp, DpiDown, Sniper, Top, Thumb].into_iter().filter(|e| extra_down(*e)).collect()
    }

    fn clear() {
        for i in 0..EXTRAS {
            HELD[i].store(false, Ordering::Relaxed);
            FLASH[i].store(0, Ordering::Relaxed);
        }
    }

    #[test]
    fn extra_buttons_light_from_the_mouse_reports() {
        // One test for everything that touches the shared lights, so tests can't trip each other.
        clear();
        let d = g502();
        let mut dpi = Some(2);
        let report = |feature: u8, event: u8, data: &[u8], dpi: &mut Option<u8>| {
            let mut r = vec![0x11, 1, feature, event];
            r.extend_from_slice(data);
            r.resize(20, 0);
            hidpp_notification(&d, &r, dpi);
        };
        // DPI level 2 to 3: the DPI up button.
        report(9, 0x10, &[3], &mut dpi);
        assert!(extra_down(DpiUp) && !extra_down(DpiDown));
        clear();
        report(9, 0x10, &[1], &mut dpi);
        assert!(extra_down(DpiDown) && !extra_down(DpiUp));
        assert_eq!(dpi, Some(1));
        clear();
        // A profile change (event 0) and another device's reports are not DPI presses.
        report(9, 0x00, &[0, 2], &mut dpi);
        hidpp_notification(&d, &[0x11, 2, 9, 0x10, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], &mut dpi);
        assert_eq!(lit(), vec![]);
        // Taken-over buttons: held while listed, released when the list is empty.
        report(7, 0x00, &[0x00, 0xFD, 0x00, 0x50], &mut dpi);
        assert_eq!(lit(), vec![Sniper]);
        report(7, 0x00, &[], &mut dpi);
        assert_eq!(lit(), vec![]);

        // Razer: 0x04, then the special buttons held.
        assert_eq!(razer_report(&[0x04, 0x20, 0, 0]), Some([true, false, false]));
        assert_eq!(razer_report(&[0x04, 0x52, 0x21]), Some([false, true, true]));
        assert_eq!(razer_report(&[0x04, 0, 0]), Some([false, false, false]));
        assert_eq!(razer_report(&[0x01, 0x20]), None);
    }

    /// Run by hand with a Logitech or Razer mouse connected: cargo test finds_real_mouse -- --ignored --nocapture
    #[test]
    #[ignore]
    fn finds_real_mouse() {
        start();
        std::thread::sleep(Duration::from_secs(4));
        for f in found().iter() {
            println!("{} -> {:?}", f.name, f.model.map(|m| m.name));
        }
        println!("detected: {:?}, drawing: {}", detected(), current().name);
        println!("move or click one mouse now...");
        for _ in 0..6 {
            std::thread::sleep(Duration::from_secs(1));
            println!("  last used {:08X} -> drawing {}", LAST_USED.load(Ordering::Relaxed), current().name);
        }
        assert!(detected().is_some());
    }
}
