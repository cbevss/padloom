//! "My keyboard, mouse or controller isn't recognised": opens a new issue on Padloom's GitHub
//! page in the browser, already filled in with what the device says about itself, so all that is
//! left to type is what the device is. Nothing is sent until the person presses Submit there.

use std::collections::BTreeMap;

const ISSUES: &str = "https://github.com/cbevss/padloom/issues/new";
/// Longer links than this don't always survive the trip to the browser.
const MAX_URL: usize = 1900;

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

/// The text of the report. `rows` is how many devices to list.
fn body(kind: Kind, devices: &[Device], recognised: &[String], rows: usize) -> String {
    let mut s = format!("**What is the {}?** Brand and model, as on the box:\n\n\n\n---\nFilled in by Padloom {}. Please leave the rest as it is.\n\n", kind.word(), crate::updater::current_version());
    for r in recognised {
        s += &format!("Padloom sees {r}\n");
    }
    s += "\nConnected:\n";
    // The kind being reported first: it is what the report is about.
    let mut list: Vec<&Device> = devices.iter().collect();
    list.sort_by_key(|d| !d.kinds.contains(&kind.word()));
    for d in list.iter().take(rows) {
        let names = if d.names.is_empty() { "(no name)".to_string() } else { format!("\"{}\"", d.names.join("\" \"")) };
        s += &format!("- {:04X}:{:04X} {} {names}\n", d.vid, d.pid, d.kinds.join("+"));
    }
    if list.len() > rows {
        s += &format!("- and {} more\n", list.len() - rows);
    }
    if list.is_empty() {
        s += "- nothing found\n";
    }
    s
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// The link that opens the filled-in report, listing as many devices as fit in a link.
pub fn url(kind: Kind, devices: &[Device], recognised: &[String]) -> String {
    let title = encode(&format!("{} not recognised: ", match kind {
        Kind::Keyboard => "Keyboard",
        Kind::Mouse => "Mouse",
        Kind::Controller => "Controller",
    }));
    let make = |rows: usize| format!("{ISSUES}?title={title}&body={}", encode(&body(kind, devices, recognised, rows)));
    let mut rows = devices.len();
    let mut link = make(rows);
    while link.len() > MAX_URL && rows > 0 {
        rows -= 1;
        link = make(rows);
    }
    link
}

/// Opens the report in the browser. Reading the devices takes a moment, so it happens off to
/// the side.
pub fn open(kind: Kind) {
    let _ = std::thread::Builder::new().name("padloom-report".into()).spawn(move || {
        let link = url(kind, &devices(), &recognised());
        let (verb, link) = (crate::platform::wide("open"), crate::platform::wide(&link));
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), link.as_ptr(), std::ptr::null(), std::ptr::null(), windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
        }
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

fn battery_body(d: &NoBattery, rows: usize) -> String {
    let clean: String = d.name.chars().filter(|c| !c.is_control()).take(60).collect();
    // Padloom only asks for what it doesn't have: the name, when the device gave none worth having.
    let ask = if named(&clean) { "**How does it connect?** Dongle, Bluetooth or cable:".to_string() } else { format!("**What is the {}?** Brand and model, as on the box, and how it connects (dongle, Bluetooth, cable):", d.kind) };
    let mut s = format!(
        "{}\n\n\n\n---\nFilled in by Padloom {}. Please leave the rest as it is.\n\nPadloom can't read the battery of {} \"{}\"\n\nConnections (usage page:usage in/out/feature):\n",
        ask,
        crate::updater::current_version(),
        d.hardware_id,
        clean.trim()
    );
    for (page, usage, input, output, feature) in d.parts.iter().take(rows) {
        s += &format!("- {page:04X}:{usage:04X} {input}/{output}/{feature}\n");
    }
    if d.parts.len() > rows {
        s += &format!("- and {} more\n", d.parts.len() - rows);
    }
    s
}

/// Whether a device's own name says what it is. "HID device", "USB Receiver" and the like don't.
fn named(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    !n.is_empty() && !["hid device", "usb device", "receiver", "dongle", "usb input", "wireless device", "2.4g"].iter().any(|w| n.contains(w)) && !n.ends_with(" device")
}

/// The link that opens a filled-in "battery not shown" report.
pub fn battery_url(d: &NoBattery) -> String {
    let clean: String = d.name.chars().filter(|c| !c.is_control()).take(60).collect();
    let title = encode(&format!("Battery not shown: {}", if named(&clean) { clean.trim() } else { "" }));
    let make = |rows: usize| format!("{ISSUES}?title={title}&body={}", encode(&battery_body(d, rows)));
    let mut rows = d.parts.len();
    let mut link = make(rows);
    while link.len() > MAX_URL && rows > 0 {
        rows -= 1;
        link = make(rows);
    }
    link
}

/// What a battery report for this device would hold. `hardware_id` may list several IDs.
pub fn no_battery(name: &str, hardware_id: &str, kind: &str) -> NoBattery {
    let mut parts: Vec<(u16, u16, usize, usize, usize)> = crate::battery::hid::scan().iter().filter(|c| hardware_id.split(", ").any(|id| id.eq_ignore_ascii_case(&c.hardware_id()))).map(|c| (c.usage_page, c.usage, c.input_len, c.output_len, c.feature_len)).collect();
    parts.sort_unstable();
    parts.dedup();
    NoBattery { name: name.to_string(), hardware_id: hardware_id.to_string(), kind: if kind.is_empty() { "device".to_string() } else { kind.to_lowercase() }, parts }
}

/// Opens the battery report for one device in the browser.
pub fn open_battery(name: String, hardware_id: String, kind: String) {
    let _ = std::thread::Builder::new().name("padloom-report".into()).spawn(move || {
        let link = battery_url(&no_battery(&name, &hardware_id, &kind));
        let (verb, link) = (crate::platform::wide("open"), crate::platform::wide(&link));
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), link.as_ptr(), std::ptr::null(), std::ptr::null(), windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
        }
    });
}

/// The address of a new issue for a bug, with the questions that help to answer it and which
/// Padloom it is. Nothing is sent until the person presses Submit there.
pub fn bug_url() -> String {
    let body = format!("What happened:\n\n\nWhat I expected:\n\n\nHow to make it happen again:\n\n\nPadloom {}", env!("CARGO_PKG_VERSION"));
    format!("{ISSUES}?title={}&body={}", encode("Bug: "), encode(&body))
}

/// For `--hardware-report`: the report as text, without opening anything.
pub fn preview(kind: Kind) -> String {
    let (devices, seen) = (devices(), recognised());
    format!("{}\n({} devices, link is {} characters)", body(kind, &devices, &seen, devices.len()), devices.len(), url(kind, &devices, &seen).len())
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

    #[test]
    fn a_bug_report_opens_a_new_issue_with_the_version() {
        let link = bug_url();
        assert!(link.starts_with("https://github.com/cbevss/padloom/issues/new?title=Bug%3A%20&body=What%20happened"), "{link}");
        assert!(link.ends_with(env!("CARGO_PKG_VERSION")) && link.len() < MAX_URL);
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
        let text = battery_body(&d, 10);
        // The device gave its name, so only the connection is asked for, and the title has the name.
        assert!(text.starts_with("**How does it connect?**") && !text.contains("Brand and model"));
        assert!(battery_url(&d).contains("title=Battery%20not%20shown%3A%20Gaming%20Headset&body="));
        // A name that says nothing is still asked for.
        let vague = NoBattery { name: "HID device".into(), ..d.clone() };
        assert!(battery_body(&vague, 10).starts_with("**What is the headset?** Brand and model") && battery_url(&vague).contains("title=Battery%20not%20shown%3A%20&body="));
        assert!(!named("USB Receiver") && !named("GIGABYTE Device") && !named("") && named("Wooting 60HE+"));
        assert!(text.contains("can't read the battery of 1234:0001 \"Gaming Headset\""));
        assert!(text.contains("- 000C:0001 5/0/0\n- FF00:0001 64/64/0\n"));
        assert!(battery_body(&d, 1).contains("- and 1 more"));
        // The link is safe to open and stays short however many connections there are.
        let many = NoBattery { parts: (0..400).map(|i| (0xFF00, i, 64, 64, 64)).collect(), ..d.clone() };
        let link = battery_url(&many);
        assert!(link.starts_with("https://github.com/cbevss/padloom/issues/new?title=Battery%20not%20shown") && link.len() <= MAX_URL);
        assert!(!link.contains(' ') && !link.contains('"') && !link.contains('\n'));
    }

    #[test]
    fn the_report_only_needs_the_device_named() {
        let d = gather(seen());
        let text = body(Kind::Keyboard, &d, &["keyboard: USB Keyboard (not known)".into()], 10);
        assert!(text.starts_with("**What is the keyboard?**"));
        assert!(text.contains("Padloom sees keyboard: USB Keyboard (not known)"));
        // Keyboards first, and each line has the IDs a model is told by.
        let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("- ")).collect();
        assert_eq!(lines, ["- 046D:C547 keyboard+mouse \"USB Receiver\"", "- 31E3:1312 keyboard \"Wooting 60HE+\"", "- 054C:0CE6 controller \"DualSense Wireless Controller\""]);
        assert!(body(Kind::Controller, &d, &[], 1).contains("- 054C:0CE6") && body(Kind::Controller, &d, &[], 1).contains("- and 2 more"));
        assert!(body(Kind::Mouse, &[], &[], 5).contains("- nothing found"));
    }

    #[test]
    fn the_link_is_safe_and_never_too_long() {
        let d = gather(seen());
        let link = url(Kind::Mouse, &d, &["mouse: none found".into()]);
        assert!(link.starts_with("https://github.com/cbevss/padloom/issues/new?title=Mouse%20not%20recognised%3A%20&body="));
        // Nothing in it can be taken for another part of the link.
        let query = link.split_once('?').unwrap().1;
        assert!(query.chars().all(|c| c.is_ascii_alphanumeric() || "-_.~%=&".contains(c)) && query.matches('&').count() == 1);
        assert!(link.contains("31E3%3A1312"));
        // A desk full of devices: the list is cut short, the link still works.
        let many = gather((0..200u16).map(|i| (0x1000 + i, i, 1, 6, format!("Keyboard number {i} with a very long name indeed"))));
        let link = url(Kind::Keyboard, &many, &[]);
        assert!(link.len() <= MAX_URL && link.contains("more"));
    }
}
