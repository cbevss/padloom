//! Reports: something went wrong, a device isn't recognised, a battery can't be read, or a
//! translation is off. Each opens a form on padloom.app in the browser, already filled in with
//! what helps to look into it. Reports are private, and the form only opens from here: Padloom
//! asks the site for a ticket first, and the page is shut without one.
//!
//! Nothing about the PC is sent until the person presses Send there. What Padloom filled in is
//! put after the `#` in the link, the part browsers keep to themselves, and the page shows it.

use std::collections::BTreeMap;

const SITE: &str = "https://padloom.app";
/// Longer links than this don't always survive the trip to the browser.
const MAX_URL: usize = 1900;

/// What a report starts with.
#[derive(Clone, PartialEq, Debug, Default)]
struct Filled {
    /// "bug", "keyboard", "mouse", "controller", "battery" or "translation".
    kind: &'static str,
    /// What to call the device: "mouse", "headset".
    word: String,
    /// The device's own name, when it says what it is.
    name: String,
    details: String,
}

/// Bytes as text that can go in a link as it is.
pub(crate) fn packed(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..=c.len() {
            out.push(SET[(n >> (18 - 6 * k)) as usize & 63] as char);
        }
    }
    out
}

/// The link that opens the form. Without a ticket the page says to try again in a minute.
fn link(site: &str, ticket: Option<&str>, f: &Filled) -> String {
    let Some(ticket) = ticket else { return format!("{site}/report?why=busy") };
    let filled = serde_json::json!({ "kind": f.kind, "word": f.word, "name": f.name, "details": f.details }).to_string();
    format!("{site}/report?t={ticket}#{}", packed(filled.as_bytes()))
}

/// The same with as many rows of details as fit in a link. `make` writes the report with a
/// given number of them.
fn fitted(site: &str, ticket: Option<&str>, rows: usize, make: impl Fn(usize) -> Filled) -> String {
    (0..=rows).rev().map(|n| link(site, ticket, &make(n))).find(|l| l.len() <= MAX_URL).unwrap_or_else(|| link(site, ticket, &Filled { details: String::new(), ..make(0) }))
}

/// Where the form is. Dev aid: PADLOOM_REPORT_SITE names another place, such as one on this PC.
fn site() -> String {
    std::env::var("PADLOOM_REPORT_SITE").unwrap_or_else(|_| SITE.to_string())
}

/// Asks the site for a ticket. It is told which Padloom is asking and nothing else.
fn ticket(site: &str) -> Option<String> {
    let got: serde_json::Value = crate::tracker::site_agent().ok()?.post(&format!("{site}/api/report/ticket")).call().ok()?.into_json().ok()?;
    got["ticket"].as_str().filter(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_string)
}

/// Opens a report in the browser. Reading devices and asking for the ticket take a moment, so
/// it happens off to the side.
fn send(rows_and_make: impl FnOnce() -> (usize, Box<dyn Fn(usize) -> Filled>) + Send + 'static) {
    let _ = std::thread::Builder::new().name("padloom-report".into()).spawn(move || {
        let (rows, make) = rows_and_make();
        let site = site();
        crate::platform::open_url(&fitted(&site, ticket(&site).as_deref(), rows, make));
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keyboard,
    Mouse,
    Controller,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Keyboard => "keyboard",
            Kind::Mouse => "mouse",
            Kind::Controller => "controller",
        }
    }
}

/// One thing plugged in: its maker and product IDs, what it says it is, and what it calls itself.
/// No serial numbers or anything else that tells one person's device from another's.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Device {
    pub vid: u16,
    pub pid: u16,
    pub kinds: Vec<&'static str>,
    pub names: Vec<String>,
}

fn kind_of(usage_page: u16, usage: u16) -> Option<&'static str> {
    match (usage_page, usage) {
        (1, 2) => Some("mouse"),
        (1, 6) | (1, 7) => Some("keyboard"),
        (1, 4) | (1, 5) => Some("controller"),
        _ => None,
    }
}

/// Puts what was read off each connection together, one entry for each device. Devices that are
/// not a keyboard, mouse or controller (headsets, lights, sensors) are left out.
pub fn gather(seen: impl IntoIterator<Item = (u16, u16, u16, u16, String)>) -> Vec<Device> {
    let mut by_id: BTreeMap<(u16, u16), Device> = BTreeMap::new();
    for (vid, pid, usage_page, usage, name) in seen {
        let d = by_id.entry((vid, pid)).or_insert_with(|| Device { vid, pid, kinds: Vec::new(), names: Vec::new() });
        if let Some(k) = kind_of(usage_page, usage).filter(|k| !d.kinds.contains(k)) {
            d.kinds.push(k);
        }
        let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        let name = name.trim().to_string();
        if !name.is_empty() && !d.names.contains(&name) && d.names.len() < 3 {
            d.names.push(name);
        }
    }
    let mut out: Vec<Device> = by_id.into_values().filter(|d| !d.kinds.is_empty()).collect();
    for d in &mut out {
        d.kinds.sort_unstable();
    }
    out
}

/// Everything plugged in right now that is a keyboard, mouse or controller.
pub fn devices() -> Vec<Device> {
    let paths = crate::lighting::hid_paths();
    gather(paths.iter().filter_map(|p| {
        let (vid, pid) = crate::mice::ids(p)?;
        let info = crate::mice::probe(p)?;
        Some((vid, pid, info.usage_page, info.usage, info.product))
    }))
}

/// What Padloom itself made of the keyboard and mouse.
fn recognised() -> Vec<String> {
    let mut out = Vec::new();
    match crate::keyboards::detected() {
        Some((name, known, _)) => out.push(format!("keyboard: {name} ({})", if known { "known" } else { "not known" })),
        None => out.push("keyboard: none found".into()),
    }
    match crate::mice::detected() {
        Some((name, known)) => out.push(format!("mouse: {name} ({})", if known { "known" } else { "not known" })),
        None => out.push("mouse: none found".into()),
    }
    out
}

/// What a report about an unknown device says. `rows` is how many devices to list.
fn unknown(kind: Kind, devices: &[Device], recognised: &[String], rows: usize) -> Filled {
    let mut s = format!("Padloom {}\n", crate::updater::current_version());
    for r in recognised {
        s += &format!("Padloom sees {r}\n");
    }
    s += "\nConnected:\n";
    // The kind being reported first: it is what the report is about.
    let mut list: Vec<&Device> = devices.iter().collect();
    list.sort_by_key(|d| !d.kinds.contains(&kind.word()));
    for d in list.iter().take(rows) {
        let names = if d.names.is_empty() { "(no name)".to_string() } else { format!("\"{}\"", d.names.join("\" \"")) };
        s += &format!("{:04X}:{:04X} {} {names}\n", d.vid, d.pid, d.kinds.join("+"));
    }
    if list.len() > rows {
        s += &format!("and {} more\n", list.len() - rows);
    }
    if list.is_empty() {
        s += "nothing found\n";
    }
    Filled { kind: kind.word(), word: kind.word().to_string(), name: String::new(), details: s.trim_end().to_string() }
}

/// Reports a keyboard, mouse or controller Padloom doesn't know.
pub fn open(kind: Kind) {
    send(move || {
        let (devices, seen) = (devices(), recognised());
        (devices.len(), Box::new(move |rows| unknown(kind, &devices, &seen, rows)))
    });
}

/// A device whose battery Padloom can't read: what a report says about it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NoBattery {
    pub name: String,
    /// "046D:C547".
    pub hardware_id: String,
    /// "mouse", "headset"... or "device".
    pub kind: String,
    /// Each connection the device has: usage page, usage, and the sizes of what it sends,
    /// takes and keeps. This is what tells how a battery could be read.
    pub parts: Vec<(u16, u16, usize, usize, usize)>,
}

/// What a report about a battery that isn't shown says. `rows` is how many connections to list.
fn unread(d: &NoBattery, rows: usize) -> Filled {
    let clean: String = d.name.chars().filter(|c| !c.is_control()).take(60).collect();
    let clean = clean.trim();
    let mut s = format!("Padloom {}\nCan't read the battery of {} \"{clean}\"\n\nConnections (usage page:usage in/out/feature):\n", crate::updater::current_version(), d.hardware_id);
    for (page, usage, input, output, feature) in d.parts.iter().take(rows) {
        s += &format!("{page:04X}:{usage:04X} {input}/{output}/{feature}\n");
    }
    if d.parts.len() > rows {
        s += &format!("and {} more\n", d.parts.len() - rows);
    }
    // A name that says what the device is saves the person typing it.
    Filled { kind: "battery", word: d.kind.clone(), name: if named(clean) { clean.to_string() } else { String::new() }, details: s.trim_end().to_string() }
}

/// Whether a device's own name says what it is. "HID device", "USB Receiver" and the like don't.
fn named(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    !n.is_empty() && !["hid device", "usb device", "receiver", "dongle", "usb input", "wireless device", "2.4g"].iter().any(|w| n.contains(w)) && !n.ends_with(" device")
}

/// What a battery report for this device would hold. `hardware_id` may list several IDs.
pub fn no_battery(name: &str, hardware_id: &str, kind: &str) -> NoBattery {
    let mut parts: Vec<(u16, u16, usize, usize, usize)> = crate::battery::hid::scan().iter().filter(|c| hardware_id.split(", ").any(|id| id.eq_ignore_ascii_case(&c.hardware_id()))).map(|c| (c.usage_page, c.usage, c.input_len, c.output_len, c.feature_len)).collect();
    parts.sort_unstable();
    parts.dedup();
    NoBattery { name: name.to_string(), hardware_id: hardware_id.to_string(), kind: if kind.is_empty() { "device".to_string() } else { kind.to_lowercase() }, parts }
}

/// Reports a device whose battery isn't shown.
pub fn open_battery(name: String, hardware_id: String, kind: String) {
    send(move || {
        let d = no_battery(&name, &hardware_id, &kind);
        (d.parts.len(), Box::new(move |rows| unread(&d, rows)))
    });
}

/// Reports something going wrong. `around` is what was going on in Padloom, a line for each.
pub fn open_bug(around: Vec<String>) {
    send(move || (around.len(), Box::new(move |rows| bug(&around, rows))));
}

fn bug(around: &[String], rows: usize) -> Filled {
    let lines: Vec<String> = [format!("Padloom {}", crate::updater::current_version()), crate::platform::windows_name()].into_iter().chain(around.iter().take(rows).cloned()).collect();
    Filled { kind: "bug", details: lines.join("\n"), ..Default::default() }
}

/// Suggests a better translation in the language being shown.
pub fn open_translation(lang: crate::lang::Lang) {
    use crate::lang::Lang;
    let lang = if lang == Lang::System { Lang::of_windows() } else { lang };
    let details = format!("Language: {} ({})\nPadloom {}", lang.name(), lang.code(), crate::updater::current_version());
    send(move || (0, Box::new(move |_| Filled { kind: "translation", details: details.clone(), ..Default::default() })));
}

/// For `--hardware-report`: the report as text and its link, without opening anything.
pub fn preview(kind: Kind) -> String {
    let (devices, seen) = (devices(), recognised());
    let site = site();
    let link = fitted(&site, ticket(&site).as_deref(), devices.len(), |rows| unknown(kind, &devices, &seen, rows));
    format!("{}\n({} devices, link is {} characters)\n{link}", unknown(kind, &devices, &seen, devices.len()).details, devices.len(), link.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen() -> Vec<(u16, u16, u16, u16, String)> {
        vec![
            (0x31E3, 0x1312, 1, 6, "Wooting 60HE+".into()),
            (0x31E3, 0x1312, 0xFF54, 0, "Wooting 60HE+".into()),
            (0x046D, 0xC547, 1, 2, "USB Receiver".into()),
            (0x046D, 0xC547, 1, 6, "USB Receiver".into()),
            (0x046D, 0xC547, 0xFF00, 1, "USB Receiver".into()),
            (0x054C, 0x0CE6, 1, 5, "DualSense Wireless Controller\u{7}".into()),
            (0x1234, 0x0001, 0x0C, 1, "Some headset".into()),
        ]
    }

    /// What a link carries after its `#`.
    fn carried(link: &str) -> serde_json::Value {
        let text = link.split_once('#').unwrap().1;
        let mut bits = (0u32, 0);
        let mut bytes = Vec::new();
        for c in text.bytes() {
            let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".iter().position(|x| *x == c).expect("a letter that is safe in a link") as u32;
            bits = (bits.0 << 6 | v, bits.1 + 6);
            if bits.1 >= 8 {
                bits.1 -= 8;
                bytes.push((bits.0 >> bits.1) as u8);
                bits.0 &= (1 << bits.1) - 1;
            }
        }
        serde_json::from_slice(&bytes).unwrap()
    }

    const TICKET: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn a_bug_report_opens_the_form_with_what_was_going_on() {
        let around = ["Page: Tracker".to_string(), "Controller: Größe 5".to_string()];
        let l = fitted(SITE, Some(TICKET), 2, |n| bug(&around, n));
        // Only the ticket is in the part of the link that is sent; the rest follows the #.
        assert!(l.starts_with(&format!("https://padloom.app/report?t={TICKET}#")), "{l}");
        let c = carried(&l);
        assert_eq!(c["kind"], "bug");
        let details = c["details"].as_str().unwrap();
        assert!(details.starts_with(&format!("Padloom {}\nWindows", env!("CARGO_PKG_VERSION"))) && details.ends_with("\nPage: Tracker\nController: Größe 5"), "{details}");
    }

    #[test]
    fn without_a_ticket_nothing_about_the_pc_is_in_the_link() {
        assert_eq!(link(SITE, None, &bug(&["Page: Tracker".into()], 1)), "https://padloom.app/report?why=busy");
    }

    #[test]
    fn packing_agrees_with_what_browsers_read() {
        assert_eq!([packed(b""), packed(b"f"), packed(b"fo"), packed(b"foo"), packed(b"foob"), packed(&[0xFB, 0xFF, 0xFE])], ["", "Zg", "Zm8", "Zm9v", "Zm9vYg", "-__-"]);
    }

    #[test]
    fn devices_are_put_together_without_anything_personal() {
        let d = gather(seen());
        // The headset is no keyboard, mouse or controller.
        assert_eq!(d.len(), 3);
        assert_eq!(d[0], Device { vid: 0x046D, pid: 0xC547, kinds: vec!["keyboard", "mouse"], names: vec!["USB Receiver".into()] });
        assert_eq!(d[2].names, ["Wooting 60HE+"]);
        // Stray control characters in a name can't upset the report.
        assert_eq!(d[1].names, ["DualSense Wireless Controller"]);
    }

    #[test]
    fn a_battery_report_says_how_the_device_connects() {
        let d = NoBattery { name: "Gaming Headset\u{7}".into(), hardware_id: "1234:0001".into(), kind: "headset".into(), parts: vec![(0x000C, 1, 5, 0, 0), (0xFF00, 1, 64, 64, 0)] };
        let f = unread(&d, 10);
        // The device gave its name, so the form starts with it.
        assert_eq!((f.kind, f.word.as_str(), f.name.as_str()), ("battery", "headset", "Gaming Headset"));
        assert!(f.details.contains("Can't read the battery of 1234:0001 \"Gaming Headset\""));
        assert!(f.details.ends_with("000C:0001 5/0/0\nFF00:0001 64/64/0"));
        // A name that says nothing is still asked for.
        assert_eq!(unread(&NoBattery { name: "HID device".into(), ..d.clone() }, 10).name, "");
        assert!(!named("USB Receiver") && !named("GIGABYTE Device") && !named("") && named("Wooting 60HE+"));
        assert!(unread(&d, 1).details.ends_with("and 1 more"));
        // The link stays short however many connections there are.
        let many = NoBattery { parts: (0..400).map(|i| (0xFF00, i, 64, 64, 64)).collect(), ..d.clone() };
        let l = fitted(SITE, Some(TICKET), 400, |n| unread(&many, n));
        assert!(l.len() <= MAX_URL && l.len() > MAX_URL - 60 && carried(&l)["details"].as_str().unwrap().contains(" more"), "{}", l.len());
    }

    #[test]
    fn the_report_only_needs_the_device_named() {
        let d = gather(seen());
        let f = unknown(Kind::Keyboard, &d, &["keyboard: USB Keyboard (not known)".into()], 10);
        assert_eq!((f.kind, f.name.as_str()), ("keyboard", ""));
        assert!(f.details.contains("Padloom sees keyboard: USB Keyboard (not known)"));
        // Keyboards first, and each line has the IDs a model is told by.
        let lines: Vec<&str> = f.details.split_once("Connected:\n").unwrap().1.lines().collect();
        assert_eq!(lines, ["046D:C547 keyboard+mouse \"USB Receiver\"", "31E3:1312 keyboard \"Wooting 60HE+\"", "054C:0CE6 controller \"DualSense Wireless Controller\""]);
        let one = unknown(Kind::Controller, &d, &[], 1).details;
        assert!(one.contains("054C:0CE6") && one.ends_with("and 2 more"));
        assert!(unknown(Kind::Mouse, &[], &[], 5).details.ends_with("nothing found"));
    }

    #[test]
    fn the_link_is_safe_and_never_too_long() {
        // A desk full of devices: the list is cut short, the link still works.
        let many = gather((0..200u16).map(|i| (0x1000 + i, i, 1, 6, format!("Keyboard \"number\" {i} with a very long name & more"))));
        let l = fitted(SITE, Some(TICKET), many.len(), |n| unknown(Kind::Keyboard, &many, &[], n));
        assert!(l.len() <= MAX_URL && carried(&l)["details"].as_str().unwrap().contains(" more"));
        assert!(l.chars().all(|c| c.is_ascii_alphanumeric() || "-_:/.?=#".contains(c)), "{l}");
    }
}
