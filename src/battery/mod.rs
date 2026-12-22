// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Core/Model.cs, Known.cs, ProviderRegistry.cs, ReadingCache.cs and ReadingService.cs.
// Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! Battery levels of wireless mice, keyboards, headsets and controllers.
//!
//! A reading happens when Padloom starts, when a device is plugged in or turned on, and when
//! Refresh is pressed: never in a loop. Between readings only what doesn't touch a device
//! stays live: devices being listened to, and the level Windows already keeps for Bluetooth.
//! A number is only ever shown if it was read; no data is "no data", never 0%.

pub mod hid;
pub mod known;
pub mod providers;

use hid::Collection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Read just now.
    Ok,
    /// On its cable or charging, with no level to show.
    Charging,
    /// Nothing came back this time; the last known value is shown with its age.
    NoData,
    /// Padloom knows the device, but it isn't there now.
    Disconnected,
    /// Cable only: the device has no battery at all.
    Wired,
    /// Nothing in Padloom knows how to read this device.
    Unsupported,
    Error,
}

/// The result of one try at reading a battery.
#[derive(Clone, PartialEq, Debug)]
pub struct Reading {
    pub status: Status,
    pub percent: Option<u8>,
    /// A rough level ("EMPTY", "LOW", "MEDIUM", "FULL") from devices that give no percentage.
    pub level: Option<String>,
    /// A short explanation: why there is no data, the kind of battery.
    pub detail: Option<String>,
    /// "charging" or "fully charged", when the device says so alongside its level.
    pub charge_text: Option<String>,
    /// When the value was really seen; None is now. A listener may have heard it minutes ago.
    pub observed: Option<SystemTime>,
}

impl Reading {
    fn of(status: Status) -> Reading {
        Reading { status, percent: None, level: None, detail: None, charge_text: None, observed: None }
    }

    /// A percentage. Anything outside 0 to 100 is "no data", never 0% or 100%.
    pub fn percentage(percent: i32) -> Reading {
        if !(0..=100).contains(&percent) {
            return Reading::no_data(&format!("level out of range ({percent})"));
        }
        Reading { percent: Some(percent as u8), ..Reading::of(Status::Ok) }
    }

    pub fn coarse(level: &str) -> Reading {
        Reading { level: Some(level.to_string()), ..Reading::of(Status::Ok) }
    }

    pub fn charging() -> Reading {
        Reading::of(Status::Charging)
    }

    pub fn wired() -> Reading {
        Reading::of(Status::Wired).detail("Cable only: no battery")
    }

    pub fn no_data(detail: &str) -> Reading {
        Reading::of(Status::NoData).detail(detail)
    }

    pub fn disconnected() -> Reading {
        Reading::of(Status::Disconnected)
    }

    pub fn error(detail: &str) -> Reading {
        Reading::of(Status::Error).detail(detail)
    }

    pub fn unsupported() -> Reading {
        Reading::of(Status::Unsupported).detail("Padloom can't read this device's battery yet")
    }

    pub fn detail(mut self, detail: &str) -> Reading {
        self.detail = (!detail.is_empty()).then(|| detail.to_string());
        self
    }

    pub fn charge(mut self, text: &str) -> Reading {
        self.charge_text = (!text.is_empty()).then(|| text.to_string());
        self
    }

    pub fn seen(mut self, when: SystemTime) -> Reading {
        self.observed = Some(when);
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Generic,
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Microphone,
}

/// How the value reaches the PC.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Origin {
    #[default]
    Unknown,
    Dongle,
    Cable,
    Bluetooth,
    Adapter,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Origin::Unknown => "",
            Origin::Dongle => "Dongle",
            Origin::Cable => "Wired",
            Origin::Bluetooth => "Bluetooth",
            Origin::Adapter => "Adapter",
        }
    }
}

/// The last value known for a device, kept on disk.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Cached {
    pub name: String,
    pub hardware_id: String,
    pub percent: Option<u8>,
    pub level: Option<String>,
    pub charging: bool,
    /// Seconds since 1970.
    pub at: u64,
}

impl Cached {
    pub fn age(&self) -> Duration {
        SystemTime::now().duration_since(UNIX_EPOCH + Duration::from_secs(self.at)).unwrap_or_default()
    }
}

/// One device as shown, with the result of the last try.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub key: String,
    pub name: String,
    pub hardware_id: String,
    pub provider: &'static str,
    pub reading: Reading,
    pub kind: Kind,
    pub origin: Origin,
    /// The value updates by itself, without touching the device.
    pub live: bool,
    /// Present on the PC right now.
    pub connected: bool,
    pub cache: Option<Cached>,
}

impl Entry {
    pub fn new(key: &str, name: &str, reading: Reading) -> Entry {
        Entry { key: key.to_string(), name: name.to_string(), hardware_id: String::new(), provider: "", reading, kind: Kind::Generic, origin: Origin::Unknown, live: false, connected: true, cache: None }
    }

    fn stale(&self) -> bool {
        matches!(self.reading.status, Status::NoData | Status::Disconnected)
    }

    /// The percentage to show: the one just read, or the remembered one if nothing came back.
    pub fn percent(&self) -> Option<u8> {
        self.reading.percent.or_else(|| self.cache.as_ref().filter(|_| self.stale()).and_then(|c| c.percent))
    }

    pub fn level(&self) -> Option<&str> {
        self.reading.level.as_deref().or_else(|| self.cache.as_ref().filter(|_| self.stale()).and_then(|c| c.level.as_deref()))
    }

    /// Whether the value shown is a remembered one, and not from this reading.
    pub fn from_cache(&self) -> bool {
        self.reading.percent.is_none() && self.reading.level.is_none() && self.stale() && self.cache.as_ref().is_some_and(|c| c.percent.is_some() || c.level.is_some())
    }

    pub fn has_value(&self) -> bool {
        matches!(self.reading.status, Status::Charging | Status::Wired) || self.percent().is_some() || self.level().is_some_and(|l| !l.is_empty())
    }

    /// Connected and with a battery value to show: the main list.
    pub fn shows_battery(&self) -> bool {
        self.connected && self.has_value()
    }

    /// Connected but with nothing to show: the "other devices" list.
    pub fn shows_as_other(&self) -> bool {
        self.connected && !self.has_value()
    }

    /// A number for sorting and colouring only.
    pub fn sort_percent(&self) -> Option<u8> {
        self.percent().or_else(|| self.level().filter(|l| !l.is_empty()).map(known::approx_percent))
    }

    pub fn charging(&self) -> bool {
        self.reading.status == Status::Charging || self.reading.charge_text.is_some()
    }
}

/// What a provider is given when asked to read.
pub struct Ctx<'a> {
    pub all: &'a [Collection],
    /// The collections whose IDs this provider claimed.
    #[allow(dead_code)]
    pub claimed: Vec<&'a Collection>,
}

impl<'a> Ctx<'a> {
    pub fn find(&self, vid: u16, pid: u16) -> impl Iterator<Item = &'a Collection> + '_ {
        self.all.iter().filter(move |c| c.vid == vid && c.pid == pid)
    }

    pub fn is_present(&self, vid: u16, pid: u16) -> bool {
        self.all.iter().any(|c| c.vid == vid && c.pid == pid)
    }
}

/// Reads the battery of one family of hardware, found by its USB IDs.
///
/// A provider never writes to a device on its own. The only write is the battery question,
/// and it goes through `hid::Request` / `hid::feature`.
pub trait Provider: Send {
    fn name(&self) -> &'static str;
    /// The vendor and product IDs this provider answers for.
    fn ids(&self) -> Vec<(u16, u16)>;
    /// A stable key for the device. A dongle and the cable of the same mouse share one.
    fn logical_key(&self, vid: u16, pid: u16) -> String;
    fn display_name(&self, ctx: &Ctx) -> String;
    /// Only called inside a reading, never in a background loop.
    fn read(&mut self, ctx: &Ctx) -> Reading;
    /// The listener this provider keeps open, if it listens.
    fn listener(&mut self) -> Option<&mut hid::Listener> {
        None
    }
}

/// A provider that finds its own devices (XInput slots, Bluetooth, brands that are asked).
pub trait Standalone: Send {
    fn name(&self) -> &'static str;
    fn discover(&mut self, all: &[Collection]) -> Vec<Entry>;
    /// This provider already lists this device, so it gets no "unsupported" row.
    fn handles(&self, _vid: u16, _pid: u16) -> bool {
        false
    }
    /// Reads only what Windows already stored, so it can be repeated between readings.
    fn is_bluetooth(&self) -> bool {
        false
    }
}

// ---- Settings, shared state ----

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Settings {
    pub enabled: bool,
    /// Never send a question to any device.
    pub listen_only: bool,
    /// Brands (vendor IDs) that may be asked for their battery.
    pub allowed: Vec<u16>,
    /// At or under this percentage a battery counts as low.
    pub low_at: u8,
    /// Padloom is making a virtual PS4 controller, which looks just like a real DualShock 4.
    pub own_ds4: bool,
}

/// What the Battery page and the dock show.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub devices: Vec<Entry>,
    /// When the last full reading finished.
    pub when: Option<SystemTime>,
    pub reading: bool,
    /// Brands waiting for permission to be asked: vendor ID and a device's name.
    pub waiting: Vec<(u16, String)>,
}

static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);
static REFRESH: AtomicBool = AtomicBool::new(false);
static LIVE_CHANGED: AtomicBool = AtomicBool::new(false);
static OWN_DS4: AtomicBool = AtomicBool::new(false);

/// A controller Padloom makes itself: it is no device of yours and has no battery.
pub fn is_own(vid: u16, pid: u16) -> bool {
    (vid, pid) == (0x1209, 0x504C) || ((vid, pid) == (0x054C, 0x05C4) && OWN_DS4.load(Ordering::Relaxed))
}

/// What the last reading found connected: each device's kind and name. For the parts of Padloom
/// that draw the mouse, keyboard or controller in use, which ask every frame, so the list is
/// made at most once a second.
pub fn connected_names() -> Arc<Vec<(Kind, String)>> {
    static KEPT: Mutex<Option<(Instant, Arc<Vec<(Kind, String)>>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, names)) = kept.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(1)) {
        return names.clone();
    }
    let names = Arc::new(snapshot().devices.iter().filter(|e| e.connected).map(|e| (e.kind, e.name.clone())).collect::<Vec<_>>());
    *kept = Some((Instant::now(), names.clone()));
    names
}

pub fn snapshot() -> Snapshot {
    SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

fn settings() -> Settings {
    SETTINGS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Applies the battery settings; a change in what may be asked triggers a reading.
pub fn set_settings(new: Settings) {
    let mut s = SETTINGS.lock().unwrap_or_else(|e| e.into_inner());
    if s.as_ref() != Some(&new) {
        *s = Some(new);
        REFRESH.store(true, Ordering::Relaxed);
    }
}

/// Asks for a full reading now (the Refresh button).
pub fn refresh() {
    REFRESH.store(true, Ordering::Relaxed);
}

/// The file the dock leaves to ask for a reading. The dock is a program of its own, and the
/// reading is done by Padloom itself, which looks for this file whether or not its window is
/// showing.
fn ask_path() -> std::path::PathBuf {
    dock_path().with_file_name("battery-refresh")
}

/// Asks Padloom, from the dock, for a full reading now.
pub fn ask_refresh() {
    let _ = std::fs::write(ask_path(), b"1");
}

/// True once if the dock has asked for a reading.
fn asked_by_dock() -> bool {
    std::fs::remove_file(ask_path()).is_ok()
}

/// A listener heard a new value.
pub(crate) fn live_changed() {
    LIVE_CHANGED.store(true, Ordering::Relaxed);
}

pub(crate) fn log(line: &str) {
    if cfg!(debug_assertions) {
        eprintln!("battery: {line}");
    }
}

/// Dev aid: PADLOOM_SNAPSHOT_BATTERY=1 shows a made-up set of devices.
fn demo() -> Option<Snapshot> {
    std::env::var_os("PADLOOM_SNAPSHOT_BATTERY")?;
    let e = |key: &str, name: &str, kind, origin, reading| Entry { kind, origin, ..Entry::new(key, name, reading) };
    Some(Snapshot {
        devices: vec![
            e("demo:1", "Logitech G Pro X Superlight 2", Kind::Mouse, Origin::Dongle, Reading::percentage(14)),
            e("demo:2", "DualSense (PS5)", Kind::Gamepad, Origin::Cable, Reading::percentage(45).charge("charging")),
            e("demo:3", "SteelSeries Arctis Nova 7", Kind::Headset, Origin::Dongle, Reading::percentage(72)),
            e("demo:4", "Xbox Wireless Controller", Kind::Gamepad, Origin::Adapter, Reading::coarse("FULL")),
            e("demo:5", "Keychron K2", Kind::Keyboard, Origin::Bluetooth, Reading::percentage(100).charge("fully charged")),
            e("demo:7", "Wooting 60HE+", Kind::Keyboard, Origin::Cable, Reading::wired()),
            e("demo:8", "HyperX QuadCast S", Kind::Microphone, Origin::Cable, Reading::wired()),
            e("demo:6", "Gaming KB", Kind::Keyboard, Origin::Unknown, Reading::unsupported()),
        ],
        when: Some(SystemTime::now()),
        reading: false,
        waiting: vec![(0x1532, "Razer Viper V3 Pro".into())],
    })
}

// ---- What the dock shows ----

/// One battery as the dock (its own process) is told about it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Shown {
    pub key: String,
    pub name: String,
    /// "Mouse", "Keyboard", "Headset", "Controller" or "".
    pub kind: String,
    pub origin: String,
    pub percent: Option<u8>,
    pub level: Option<String>,
    pub charging: bool,
    /// The value is a remembered one, from the last time the device answered.
    pub cached: bool,
    pub low: bool,
    /// Cable only, with no battery: a full ring with a USB plug in it.
    pub wired: bool,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Generic => "",
            Kind::Mouse => "Mouse",
            Kind::Keyboard => "Keyboard",
            Kind::Headset => "Headset",
            Kind::Gamepad => "Controller",
            Kind::Microphone => "Microphone",
        }
    }
}

/// The devices with a battery value to show, weakest first, as the dock and the page list them.
pub fn shown(devices: &[Entry], low_at: u8) -> Vec<Shown> {
    devices
        .iter()
        .filter(|e| e.shows_battery())
        .map(|e| Shown {
            key: e.key.clone(),
            name: e.name.clone(),
            kind: e.kind.label().to_string(),
            origin: e.origin.label().to_string(),
            percent: e.percent(),
            level: e.level().map(str::to_string),
            charging: e.charging(),
            cached: e.from_cache(),
            // On charge it is being dealt with; a rough level is low at "LOW" and under.
            low: !e.charging() && e.sort_percent().is_some_and(|p| p <= low_at),
            wired: e.reading.status == Status::Wired,
        })
        .collect()
}

pub fn dock_path() -> std::path::PathBuf {
    crate::storage::root().join("battery-now.json")
}

/// A connected device with no battery to show, as the dock's panel lists it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Other {
    pub name: String,
    pub hardware_id: String,
    pub kind: String,
    pub why: String,
    /// Padloom has no reader for it, so a report is worth sending.
    pub can_report: bool,
}

/// Everything the dock process shows.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct DockData {
    pub devices: Vec<Shown>,
    pub others: Vec<Other>,
    /// When the last full reading finished, in seconds since 1970.
    pub when: Option<u64>,
    /// A reading is running right now.
    pub reading: bool,
}

pub fn dock_data(devices: &[Entry], low_at: u8, when: Option<SystemTime>, reading: bool) -> DockData {
    let others = devices
        .iter()
        .filter(|e| e.shows_as_other())
        .map(|e| Other {
            name: e.name.clone(),
            hardware_id: e.hardware_id.clone(),
            kind: e.kind.label().to_string(),
            why: match e.reading.status {
                Status::Error => tf!("Couldn't be read: {}", e.reading.detail.clone().unwrap_or_default()),
                _ => e.reading.detail.clone().unwrap_or_else(|| "Nothing came back this time".to_string()),
            },
            can_report: e.reading.status == Status::Unsupported,
        })
        .collect();
    let when = when.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    DockData { devices: shown(devices, low_at), others, when, reading }
}

fn write_dock(devices: &[Entry], low_at: u8, when: Option<SystemTime>, reading: bool) {
    if let Ok(json) = serde_json::to_string(&dock_data(devices, low_at, when, reading)) {
        if std::fs::read_to_string(dock_path()).ok().as_deref() != Some(&json) {
            let _ = std::fs::write(dock_path(), json);
        }
    }
}

/// What the dock process reads.
pub fn read_dock() -> DockData {
    std::fs::read_to_string(dock_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

// ---- The cache on disk ----

fn cache_path() -> std::path::PathBuf {
    crate::storage::root().join("battery.json")
}

#[derive(Default)]
struct Cache {
    items: BTreeMap<String, Cached>,
    dirty: bool,
}

impl Cache {
    fn load() -> Cache {
        let items = std::fs::read_to_string(cache_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Cache { items, dirty: false }
    }

    fn get(&self, key: &str) -> Option<Cached> {
        self.items.get(&key.to_ascii_lowercase()).cloned()
    }

    /// Only a real value is remembered: a reading with nothing in it keeps the old one.
    fn update(&mut self, e: &Entry) {
        if !matches!(e.reading.status, Status::Ok | Status::Charging) {
            return;
        }
        let at = e.reading.observed.unwrap_or_else(SystemTime::now).duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let new = Cached { name: e.name.clone(), hardware_id: e.hardware_id.clone(), percent: e.reading.percent, level: e.reading.level.clone(), charging: e.reading.status == Status::Charging, at };
        let key = e.key.to_ascii_lowercase();
        if self.items.get(&key) != Some(&new) {
            self.items.insert(key, new);
            self.dirty = true;
        }
    }

    fn save(&mut self) {
        if std::mem::take(&mut self.dirty) {
            if let Ok(json) = serde_json::to_string_pretty(&self.items) {
                let _ = std::fs::write(cache_path(), json);
            }
        }
    }
}

// ---- Reading ----

/// How long a listened-to value counts as live.
const STALE_AFTER: Duration = Duration::from_secs(3600);
/// A device that just connected is given this long to settle before it is read.
const SETTLE: Duration = Duration::from_millis(1500);
/// Devices connecting trigger a reading at most this often.
const GAP: Duration = Duration::from_secs(10);
/// How often the level Windows keeps for Bluetooth devices is looked at again.
const BLUETOOTH_EVERY: Duration = Duration::from_secs(60);

struct Service {
    hid: Vec<Box<dyn Provider>>,
    standalone: Vec<Box<dyn Standalone>>,
    cache: Cache,
    last: Vec<Collection>,
}

fn rank(e: &Entry) -> u8 {
    match e.reading.status {
        Status::Ok => 0,
        Status::Charging => 1,
        Status::Wired => 2,
        Status::NoData => 3,
        Status::Error => 4,
        Status::Disconnected => 5,
        Status::Unsupported => 6,
    }
}

/// Readable first, weakest battery first, then by name.
pub(crate) fn sort(devices: &mut [Entry]) {
    devices.sort_by(|a, b| (rank(a), a.sort_percent().map_or(1000, |p| p as u32), a.name.to_lowercase()).cmp(&(rank(b), b.sort_percent().map_or(1000, |p| p as u32), b.name.to_lowercase())));
}

impl Service {
    fn new() -> Service {
        let (hid, standalone) = providers::all();
        Service { hid, standalone, cache: Cache::load(), last: Vec::new() }
    }

    /// Which provider answers for a device: the first that claims its IDs.
    fn resolve(&self, vid: u16, pid: u16) -> Option<usize> {
        self.hid.iter().position(|p| p.ids().contains(&(vid, pid)))
    }

    fn read_hid(&mut self, index: usize, all: &[Collection]) -> Option<Entry> {
        let ids = self.hid[index].ids();
        let claimed: Vec<&Collection> = all.iter().filter(|c| ids.contains(&(c.vid, c.pid)) && self.resolve(c.vid, c.pid) == Some(index)).collect();
        let first = *claimed.first()?;
        let mut hardware: Vec<String> = Vec::new();
        for c in &claimed {
            if !hardware.contains(&c.hardware_id()) {
                hardware.push(c.hardware_id());
            }
        }
        let ctx = Ctx { all, claimed };
        let p = &mut self.hid[index];
        let key = p.logical_key(first.vid, first.pid);
        // A fault in one reader must not take the others down with it.
        let reading = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.read(&ctx))).unwrap_or_else(|_| {
            log(&format!("{} failed while reading", p.name()));
            Reading::error("the reader for this device failed")
        });
        let name = p.display_name(&ctx);
        let listening = p.listener().is_some_and(|l| l.is_listening());
        let fresh = reading.observed.is_none_or(|t| t.elapsed().is_ok_and(|age| age < STALE_AFTER));
        let mut e = Entry {
            hardware_id: hardware.join(", "),
            provider: p.name(),
            kind: known::kind(first.vid, first.pid),
            origin: if reading.status == Status::Charging { Origin::Cable } else { known::origin(first.vid, first.pid) },
            live: listening && reading.status == Status::Ok && fresh,
            ..Entry::new(&key, &name, reading)
        };
        self.cache.update(&e);
        e.cache = self.cache.get(&e.key);
        Some(e)
    }

    /// One standalone provider's devices. A fault in it gives no devices, not a crash.
    fn discover(&mut self, index: usize, all: &[Collection]) -> Vec<Entry> {
        let p = &mut self.standalone[index];
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.discover(all))).unwrap_or_else(|_| {
            log(&format!("{} failed while looking for devices", p.name()));
            Vec::new()
        })
    }

    fn unsupported(&self, group: &[&Collection]) -> Option<Entry> {
        let first = group[0];
        if self.standalone.iter().any(|p| p.handles(first.vid, first.pid)) {
            return None;
        }
        let pick = |f: fn(&Collection) -> &String| group.iter().map(|c| f(c)).find(|s| !s.trim().is_empty()).cloned();
        let name = known::name(first.vid, first.pid).map(str::to_string).or_else(|| pick(|c| &c.product)).or_else(|| pick(|c| &c.manufacturer)).unwrap_or_else(|| "HID device".to_string());
        if known::microphone_extra(&name) {
            return None;
        }
        // A USB microphone runs off its cable: none of them has a battery to read.
        let wired = known::wired_only(first.vid, first.pid) || known::is_microphone(&name);
        let reading = match known::dead_end(first.vid, first.pid) {
            _ if wired => Reading::wired(),
            Some(why) => Reading::of(Status::Unsupported).detail(why),
            None => Reading::unsupported(),
        };
        let kind = match known::kind(first.vid, first.pid) {
            // A microphone says so in its name; its media keys would pass it off as a keyboard.
            Kind::Generic if known::is_microphone(&name) => Kind::Microphone,
            // Many keyboards also have a mouse part; one Padloom knows by name is a keyboard.
            Kind::Generic if crate::keyboards::find(first.vid, first.pid, &name).is_some() => Kind::Keyboard,
            Kind::Generic => known::kind_from_usages(group.iter().map(|c| (c.usage_page, c.usage))),
            k => k,
        };
        Some(Entry { hardware_id: first.hardware_id(), kind, origin: if wired { Origin::Cable } else { Origin::Unknown }, ..Entry::new(&format!("hid:{}", first.hardware_id()), &name, reading) })
    }

    /// A full reading of everything connected.
    fn refresh(&mut self, s: &Settings) -> Vec<Entry> {
        hid::new_reading(s.listen_only, &s.allowed);
        OWN_DS4.store(s.own_ds4, Ordering::Relaxed);
        let mut all = hid::scan();
        all.retain(|c| !is_own(c.vid, c.pid));
        for p in &mut self.hid {
            if let Some(l) = p.listener() {
                l.ensure(&all);
            }
        }
        let mut entries: Vec<Entry> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut used: Vec<usize> = Vec::new();
        let mut orphans: Vec<(String, Vec<&Collection>)> = Vec::new();
        for c in &all {
            match self.resolve(c.vid, c.pid) {
                Some(i) if !used.contains(&i) => used.push(i),
                Some(_) => {}
                None => match orphans.iter_mut().find(|(id, _)| *id == c.hardware_id()) {
                    Some((_, group)) => group.push(c),
                    None => orphans.push((c.hardware_id(), vec![c])),
                },
            }
        }
        for i in used {
            if let Some(e) = self.read_hid(i, &all) {
                log(&format!("{}: {:?} {:?}", e.name, e.reading.status, e.reading.percent));
                seen.insert(e.key.to_lowercase());
                entries.push(e);
            }
        }
        for i in 0..self.standalone.len() {
            for mut e in self.discover(i, &all) {
                self.cache.update(&e);
                e.cache = self.cache.get(&e.key);
                log(&format!("{}: {:?} {:?}", e.name, e.reading.status, e.reading.percent));
                seen.insert(e.key.to_lowercase());
                entries.push(e);
            }
        }
        for (_, group) in &orphans {
            if let Some(e) = self.unsupported(group).filter(|e| seen.insert(e.key.to_lowercase())) {
                entries.push(e);
            }
        }
        // A provider that doesn't say what the device is: Padloom may know the model by name.
        for e in entries.iter_mut().filter(|e| e.kind == Kind::Generic) {
            let vid = u16::from_str_radix(e.hardware_id.get(..4).unwrap_or(""), 16).unwrap_or(0);
            if crate::mice::find(vid, 0, &e.name).is_some() {
                e.kind = Kind::Mouse;
            } else if crate::keyboards::find(vid, 0, &e.name).is_some() {
                e.kind = Kind::Keyboard;
            }
        }
        // A brand nobody has allowed yet wasn't asked: say that, not that it didn't answer.
        let waiting: Vec<String> = hid::waiting_consent().iter().map(|(vid, _)| format!("{vid:04X}:")).collect();
        for e in entries.iter_mut().filter(|e| e.reading.status == Status::NoData) {
            if e.hardware_id.split(", ").any(|id| waiting.iter().any(|w| id.starts_with(w.as_str()))) {
                e.reading.detail = Some("Waiting for your permission to ask this brand".to_string());
            }
        }
        self.cache.save();
        self.last = all;
        sort(&mut entries);
        entries
    }

    /// Between readings: what is being listened to, and what Windows keeps for Bluetooth.
    /// Nothing is asked of any device.
    fn refresh_live(&mut self, previous: &[Entry], bluetooth: bool) -> Vec<Entry> {
        hid::set_live(true);
        let all = std::mem::take(&mut self.last);
        let mut fresh: Vec<Entry> = Vec::new();
        for i in 0..self.hid.len() {
            if self.hid[i].listener().is_some_and(|l| l.is_listening()) {
                fresh.extend(self.read_hid(i, &all));
            }
        }
        let mut bt: Vec<Entry> = Vec::new();
        if bluetooth {
            for i in 0..self.standalone.len() {
                if self.standalone[i].is_bluetooth() {
                    for mut e in self.discover(i, &all) {
                        self.cache.update(&e);
                        e.cache = self.cache.get(&e.key);
                        bt.push(e);
                    }
                }
            }
        }
        self.last = all;
        hid::set_live(false);
        self.cache.save();
        let is_bt = |e: &Entry| e.key.to_ascii_lowercase().starts_with("bt:");
        let mut devices: Vec<Entry> = previous.iter().filter(|d| !(bluetooth && is_bt(d))).map(|d| fresh.iter().find(|f| f.key.eq_ignore_ascii_case(&d.key)).unwrap_or(d).clone()).collect();
        devices.extend(bt);
        sort(&mut devices);
        devices
    }

    fn stop(&mut self) {
        for p in &mut self.hid {
            if let Some(l) = p.listener() {
                l.stop();
            }
        }
        self.last.clear();
    }
}

/// For `--battery`: one reading, as text.
pub fn report(mut listen_only: bool, allowed: &[u16], low_at: u8) -> String {
    let cfg = crate::storage::load_config();
    let mut allowed = allowed.to_vec();
    // Dev aid, debug builds only: PADLOOM_BATTERY_ALLOW=046D,1038 allows brands for this one run.
    if cfg!(debug_assertions) {
        if let Ok(v) = std::env::var("PADLOOM_BATTERY_ALLOW") {
            allowed.extend(v.split(',').filter_map(|s| u16::from_str_radix(s.trim(), 16).ok()));
            // Naming brands to ask is asking: it overrides "Listen only" for this one run.
            listen_only = false;
        }
    }
    let s = Settings { enabled: true, listen_only, allowed, low_at, own_ds4: cfg.virtual_pad && cfg.virtual_ps4 };
    let devices = Service::new().refresh(&s);
    let mut out = String::new();
    for e in &devices {
        let value = match (e.percent(), e.level()) {
            (Some(p), _) => format!("{p}%"),
            (None, Some(l)) => known::level_label(l).to_string(),
            _ => format!("{:?}", e.reading.status).to_lowercase(),
        };
        let extra: Vec<String> = [e.kind.label().to_string(), e.origin.label().to_string(), e.reading.charge_text.clone().unwrap_or_default(), e.reading.detail.clone().unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect();
        out += &format!("{:<10} {} [{}] {}\n", value, e.name, e.hardware_id, extra.join(" · "));
    }
    for (vid, name) in hid::waiting_consent() {
        out += &format!("needs OK   brand {vid:04X} ({name})\n");
    }
    out + &format!("({} devices, {} questions sent, {})", devices.len(), hid::sent(), if listen_only { "listening only" } else { "asking allowed brands" })
}

/// Starts the battery service in the background. Safe to call every frame.
pub fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        if let Some(demo) = demo() {
            *SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(demo);
            return;
        }
        let _ = std::thread::Builder::new().name("padloom-battery".into()).spawn(run);
    });
}

fn run() {
    let mut service = Service::new();
    let mut paths: Vec<String> = Vec::new();
    let mut looked: Option<Instant> = None;
    let mut changed: Option<Instant> = None;
    let mut last_full: Option<Instant> = None;
    let mut last_bt = Instant::now();
    let mut was_on = false;
    let publish = |f: &mut dyn FnMut(&mut Snapshot)| {
        let mut s = SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner());
        f(s.get_or_insert_with(Snapshot::default));
    };
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let s = settings();
        if !s.enabled {
            if was_on {
                service.stop();
                publish(&mut |snap| *snap = Snapshot::default());
                write_dock(&[], s.low_at, None, false);
                was_on = false;
            }
            REFRESH.store(false, Ordering::Relaxed);
            asked_by_dock();
            continue;
        }
        // Has anything been plugged in, turned on or taken away?
        if looked.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
            looked = Some(Instant::now());
            let mut now = crate::lighting::hid_paths();
            now.sort();
            if now != paths {
                paths = now;
                changed = Some(Instant::now());
            }
        }
        let asked = REFRESH.swap(false, Ordering::Relaxed) | asked_by_dock();
        let settled = changed.is_some_and(|t| t.elapsed() >= SETTLE) && last_full.is_none_or(|t| t.elapsed() >= GAP);
        if asked || !was_on || settled {
            was_on = true;
            changed = None;
            publish(&mut |snap| snap.reading = true);
            // The dock turns its rings while this runs.
            let before = snapshot();
            write_dock(&before.devices, s.low_at, before.when, true);
            let devices = service.refresh(&s);
            let waiting = hid::waiting_consent();
            publish(&mut |snap| *snap = Snapshot { devices: devices.clone(), when: Some(SystemTime::now()), reading: false, waiting: waiting.clone() });
            write_dock(&devices, s.low_at, Some(SystemTime::now()), false);
            last_full = Some(Instant::now());
            last_bt = Instant::now();
            LIVE_CHANGED.store(false, Ordering::Relaxed);
            continue;
        }
        let bluetooth = last_bt.elapsed() >= BLUETOOTH_EVERY;
        if LIVE_CHANGED.swap(false, Ordering::Relaxed) || bluetooth {
            if bluetooth {
                last_bt = Instant::now();
            }
            let previous = snapshot().devices;
            let devices = service.refresh_live(&previous, bluetooth);
            if devices != previous {
                publish(&mut |snap| snap.devices = devices.clone());
                write_dock(&devices, s.low_at, snapshot().when, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_only_shown_if_it_was_read() {
        assert_eq!(Reading::percentage(57).percent, Some(57));
        // Out of range is no data, never 0% or 100%.
        for bad in [-1, 101, 255] {
            let r = Reading::percentage(bad);
            assert_eq!((r.status, r.percent), (Status::NoData, None), "{bad}");
        }
        assert_eq!(Reading::percentage(0).percent, Some(0));
        let mut e = Entry::new("k", "Mouse", Reading::no_data("asleep"));
        assert!(!e.has_value() && e.shows_as_other() && !e.shows_battery());
        // The remembered value fills in when nothing came back, and says so.
        e.cache = Some(Cached { percent: Some(40), ..Default::default() });
        assert_eq!(e.percent(), Some(40));
        assert!(e.from_cache() && e.shows_battery());
        // A device Padloom can't read never borrows a number.
        e.reading = Reading::unsupported();
        assert_eq!(e.percent(), None);
        // A fresh value wins over the remembered one.
        e.reading = Reading::percentage(38);
        assert_eq!(e.percent(), Some(38));
        assert!(!e.from_cache());
        // Gone from the PC: on neither list.
        e.connected = false;
        assert!(!e.shows_battery() && !e.shows_as_other());
    }

    #[test]
    fn the_dock_is_told_only_what_has_a_value() {
        let mut asleep = Entry::new("b", "Asleep mouse", Reading::no_data(""));
        asleep.cache = Some(Cached { percent: Some(9), ..Default::default() });
        let mut pad = Entry::new("d", "Pad", Reading::coarse("LOW"));
        pad.kind = Kind::Gamepad;
        let v = [Entry::new("a", "Headset", Reading::percentage(15).charge("charging")), asleep, Entry::new("c", "Unknown", Reading::unsupported()), pad, Entry::new("e", "Mouse", Reading::percentage(21))];
        let s = shown(&v, 20);
        assert_eq!(s.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), ["a", "b", "d", "e"]);
        // Charging is never "low"; a remembered value says so; a rough level counts by its rough number.
        assert_eq!(s.iter().map(|d| d.low).collect::<Vec<_>>(), [false, true, true, false]);
        assert!(s[0].charging && s[1].cached && s[2].kind == "Controller" && s[2].level.as_deref() == Some("LOW"));
    }

    #[test]
    fn devices_are_listed_weakest_first() {
        let mut v = vec![
            Entry::new("a", "Unknown thing", Reading::unsupported()),
            Entry::new("b", "Full pad", Reading::coarse("FULL")),
            Entry::new("c", "Mouse", Reading::percentage(80)),
            Entry::new("d", "Headset", Reading::percentage(12)),
            Entry::new("e", "On cable", Reading::charging()),
            Entry::new("f", "Asleep", Reading::no_data("")),
        ];
        sort(&mut v);
        assert_eq!(v.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["d", "c", "b", "e", "f", "a"]);
    }

    #[test]
    fn the_cache_remembers_real_values_only() {
        let mut cache = Cache::default();
        let mut e = Entry::new("Logi:1", "Mouse", Reading::percentage(66));
        cache.update(&e);
        assert_eq!(cache.get("logi:1").and_then(|c| c.percent), Some(66));
        // Nothing read: the old value stays.
        e.reading = Reading::no_data("asleep");
        cache.update(&e);
        assert_eq!(cache.get("LOGI:1").and_then(|c| c.percent), Some(66));
        e.reading = Reading::charging();
        cache.update(&e);
        assert!(cache.get("logi:1").is_some_and(|c| c.charging && c.percent.is_none()));
        assert!(cache.get("other").is_none());
    }

    #[test]
    fn every_provider_is_sound() {
        let (hid, standalone) = providers::all();
        // No two providers claim the same device.
        let mut seen: HashSet<(u16, u16)> = HashSet::new();
        for p in &hid {
            assert!(!p.name().is_empty());
            for id in p.ids() {
                assert!(seen.insert(id), "{:04X}:{:04X} is claimed twice ({})", id.0, id.1, p.name());
                assert!(!p.logical_key(id.0, id.1).is_empty());
            }
        }
        assert!(standalone.iter().all(|p| !p.name().is_empty()));
        // With nothing connected nobody invents a device.
        let (_, mut standalone) = providers::all();
        hid::new_reading(true, &[]);
        for p in standalone.iter_mut().filter(|p| !p.is_bluetooth() && p.name() != "XInput") {
            assert!(p.discover(&[]).is_empty(), "{} found a device with nothing connected", p.name());
        }
    }
}
