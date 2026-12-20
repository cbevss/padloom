// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Interop/HidInventory.cs, HidPassiveReader.cs, HidOneShot.cs, HidRequest.cs and
// Providers/PassiveReportListener.cs. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! Talking to HID devices for their battery: listing what is connected, listening to what a
//! device already sends, and the one place that ever writes to a device (the battery question).
//!
//! The rules are Joule's. Nothing here touches the system's own mouse or keyboard collections,
//! a question is only sent to a brand the person has allowed, one question at a time, and no
//! more than [`MAX_ASKS`] in one reading.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// One HID collection of a connected device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collection {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub version: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: usize,
    pub output_len: usize,
    pub feature_len: usize,
    pub product: String,
    pub manufacturer: String,
}

impl Collection {
    /// "046D:C547".
    pub fn hardware_id(&self) -> String {
        super::known::id(self.vid, self.pid)
    }
}

/// The system's own mouse and keyboard collections: Windows holds them, and nothing here may
/// read from or write to them.
pub fn is_system_reserved(usage_page: u16, usage: u16) -> bool {
    usage_page == 0x0001 && (usage == 0x0002 || usage == 0x0006)
}

struct Handle(HANDLE);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn open(path: &str, access: u32, flags: u32) -> Option<Handle> {
    let wide = crate::platform::wide(path);
    let h = unsafe { CreateFileW(wide.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, flags, std::ptr::null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

/// Every HID collection present. This asks devices for their names, so it only runs inside a
/// reading, never in a loop.
pub fn scan() -> Vec<Collection> {
    crate::lighting::hid_paths().iter().filter_map(|p| describe(p)).collect()
}

pub fn describe(path: &str) -> Option<Collection> {
    let h = open(path, 0, 0)?;
    unsafe {
        let mut attrs: HIDD_ATTRIBUTES = std::mem::zeroed();
        attrs.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
        if HidD_GetAttributes(h.0, &mut attrs) == 0 {
            return None;
        }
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
        let text = |get: unsafe extern "system" fn(HANDLE, *mut core::ffi::c_void, u32) -> BOOLEAN| {
            let mut buf = [0u16; 127];
            if get(h.0, buf.as_mut_ptr() as _, (buf.len() * 2) as u32) == 0 {
                return String::new();
            }
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..n]).trim().to_string()
        };
        Some(Collection {
            path: path.to_string(),
            vid: attrs.VendorID,
            pid: attrs.ProductID,
            version: attrs.VersionNumber,
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_len: caps.InputReportByteLength as usize,
            output_len: caps.OutputReportByteLength as usize,
            feature_len: caps.FeatureReportByteLength as usize,
            product: text(HidD_GetProductString),
            manufacturer: text(HidD_GetManufacturerString),
        })
    }
}

// ---- Listening ----

/// Listens to the reports a device already sends. Read-only: it never writes.
pub struct Reader {
    path: String,
    handle: Arc<Handle>,
    stopping: Arc<AtomicBool>,
    lost: Arc<AtomicBool>,
}

impl Reader {
    pub fn open(c: &Collection, on_report: impl Fn(&[u8]) + Send + 'static) -> Option<Reader> {
        if is_system_reserved(c.usage_page, c.usage) || c.input_len == 0 {
            return None;
        }
        let handle = Arc::new(open(&c.path, GENERIC_READ, 0)?);
        unsafe { HidD_SetNumInputBuffers(handle.0, 64) };
        let (stopping, lost) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (h, stop, gone, len) = (handle.clone(), stopping.clone(), lost.clone(), c.input_len);
        std::thread::Builder::new()
            .name("padloom-battery-listen".into())
            .spawn(move || {
                let mut buf = vec![0u8; len];
                while !stop.load(Ordering::Relaxed) {
                    let mut got = 0u32;
                    let ok = unsafe { ReadFile(h.0, buf.as_mut_ptr(), buf.len() as u32, &mut got, std::ptr::null_mut()) };
                    if ok == 0 || got == 0 {
                        // Stopped by us, or the device went away: either way, leave it alone.
                        let cancelled = ok == 0 && unsafe { GetLastError() } == ERROR_OPERATION_ABORTED;
                        gone.store(!cancelled, Ordering::Relaxed);
                        return;
                    }
                    on_report(&buf[..got as usize]);
                }
            })
            .ok()?;
        Some(Reader { path: c.path.clone(), handle, stopping, lost })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// The device went away while we were listening.
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        // Wakes the thread out of its read; the handle closes when the thread lets go of it.
        unsafe { CancelIoEx(self.handle.0, std::ptr::null()) };
    }
}

/// Opens a device that streams reports, takes the first one `is_valid` accepts, and closes it.
pub fn wait_for_report(c: &Collection, is_valid: impl Fn(&[u8]) -> bool + Send + 'static, timeout: Duration) -> Option<Vec<u8>> {
    let (tx, rx) = sync_channel::<Vec<u8>>(1);
    let _reader = Reader::open(c, move |r| {
        if is_valid(r) {
            let _ = tx.try_send(r.to_vec());
        }
    })?;
    rx.recv_timeout(timeout).ok()
}

// ---- Asking: the single write door ----

/// The most questions one reading may send, over every device together.
pub const MAX_ASKS: usize = 48;
const WRITE_TIMEOUT_MS: u32 = 1000;

struct Gate {
    listen_only: bool,
    /// Brands (vendor IDs) the person allowed questions to.
    allowed: HashSet<u16>,
    /// Brands that have a way to ask but no permission yet: vendor ID and a device's name.
    waiting: HashMap<u16, String>,
}

static GATE: Mutex<Option<Gate>> = Mutex::new(None);
/// Set during a live update, which only repeats what needs no question.
static LIVE: AtomicBool = AtomicBool::new(false);
static READING_ASKS: AtomicUsize = AtomicUsize::new(0);
static SENT: AtomicUsize = AtomicUsize::new(0);

fn gate<R>(f: impl FnOnce(&mut Gate) -> R) -> R {
    let mut g = GATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| Gate { listen_only: true, allowed: HashSet::new(), waiting: HashMap::new() }))
}

/// Starts a reading: what may be asked this time, and a fresh count of questions.
pub fn new_reading(listen_only: bool, allowed: &[u16]) {
    gate(|g| {
        g.listen_only = listen_only;
        g.allowed = allowed.iter().copied().collect();
        let allowed = g.allowed.clone();
        g.waiting.retain(|vid, _| !allowed.contains(vid));
    });
    READING_ASKS.store(0, Ordering::Relaxed);
}

pub fn set_live(live: bool) {
    LIVE.store(live, Ordering::Relaxed);
}

/// Brands waiting for permission: vendor ID and one device's name, in ID order.
pub fn waiting_consent() -> Vec<(u16, String)> {
    let mut v: Vec<(u16, String)> = gate(|g| g.waiting.iter().map(|(k, n)| (*k, n.clone())).collect());
    v.sort();
    v
}

/// How many questions have been sent since Padloom started.
pub fn sent() -> usize {
    SENT.load(Ordering::Relaxed)
}

fn permitted(c: &Collection) -> bool {
    if LIVE.load(Ordering::Relaxed) {
        return false;
    }
    gate(|g| {
        if g.listen_only {
            return false;
        }
        if g.allowed.contains(&c.vid) {
            return true;
        }
        g.waiting.entry(c.vid).or_insert_with(|| if c.product.is_empty() { c.manufacturer.clone() } else { c.product.clone() });
        false
    })
}

fn over_cap() -> bool {
    READING_ASKS.fetch_add(1, Ordering::Relaxed) + 1 > MAX_ASKS
}

/// A collection a question may be sent to at all.
pub fn can_ask(c: &Collection) -> bool {
    !is_system_reserved(c.usage_page, c.usage)
}

/// A vendor's own collection (usage page FF00 and up), where battery questions go.
pub fn is_vendor(c: &Collection) -> bool {
    c.usage_page >= 0xFF00 && can_ask(c)
}

/// One sitting of questions to a device: it listens on the given collections for the answers.
pub struct Request {
    _readers: Vec<Reader>,
    replies: Receiver<Vec<u8>>,
    writers: HashMap<String, Handle>,
    asks: usize,
}

impl Request {
    pub fn open(listen_on: &[&Collection]) -> Option<Request> {
        let (tx, replies): (SyncSender<Vec<u8>>, _) = sync_channel(256);
        let readers: Vec<Reader> = listen_on
            .iter()
            .filter(|c| can_ask(c))
            .filter_map(|c| {
                let tx = tx.clone();
                Reader::open(c, move |r| {
                    let _ = tx.try_send(r.to_vec());
                })
            })
            .collect();
        (!readers.is_empty()).then_some(Request { _readers: readers, replies, writers: HashMap::new(), asks: 0 })
    }

    /// How many questions this sitting has sent.
    pub fn asks(&self) -> usize {
        self.asks
    }

    /// Sends one output report and waits for the answer `is_reply` accepts.
    pub fn ask(&mut self, target: &Collection, request: &[u8], is_reply: &dyn Fn(&[u8]) -> bool, timeout: Duration) -> Option<Vec<u8>> {
        if !can_ask(target) || target.output_len < request.len() || !permitted(target) || over_cap() {
            return None;
        }
        self.asks += 1;
        // An old answer is no answer to this question.
        while self.replies.try_recv().is_ok() {}
        if !self.write(target, request) {
            return None;
        }
        self.wait(is_reply, timeout)
    }

    /// Sends one feature report and waits for the answer to arrive as an input report.
    pub fn ask_feature(&mut self, target: &Collection, request: &[u8], is_reply: &dyn Fn(&[u8]) -> bool, timeout: Duration) -> Option<Vec<u8>> {
        if !can_ask(target) || request.len() < 2 || target.feature_len != request.len() || !permitted(target) || over_cap() {
            return None;
        }
        self.asks += 1;
        while self.replies.try_recv().is_ok() {}
        SENT.fetch_add(1, Ordering::Relaxed);
        let h = open(&target.path, 0, 0)?;
        let mut buf = request.to_vec();
        if unsafe { HidD_SetFeature(h.0, buf.as_mut_ptr() as _, buf.len() as u32) } == 0 {
            return None;
        }
        self.wait(is_reply, timeout)
    }

    fn wait(&self, is_reply: &dyn Fn(&[u8]) -> bool, timeout: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            match self.replies.recv_timeout(left) {
                Ok(r) if is_reply(&r) => return Some(r),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn write(&mut self, target: &Collection, request: &[u8]) -> bool {
        SENT.fetch_add(1, Ordering::Relaxed);
        if !self.writers.contains_key(&target.path) {
            let Some(h) = open(&target.path, GENERIC_WRITE, FILE_FLAG_OVERLAPPED) else { return false };
            self.writers.insert(target.path.clone(), h);
        }
        let handle = self.writers[&target.path].0;
        // The whole report, zero-filled past the question. Both live on the heap and are leaked
        // if the driver never lets go of them, so it can't write into freed memory.
        let mut data = vec![0u8; target.output_len].into_boxed_slice();
        data[..request.len()].copy_from_slice(request);
        unsafe {
            let event = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
            if event.is_null() {
                return false;
            }
            let mut over: Box<OVERLAPPED> = Box::new(std::mem::zeroed());
            over.hEvent = event;
            let mut done = WriteFile(handle, data.as_ptr(), data.len() as u32, std::ptr::null_mut(), &mut *over) != 0;
            let mut stuck = false;
            if !done && GetLastError() == ERROR_IO_PENDING {
                let finished = WaitForSingleObject(event, WRITE_TIMEOUT_MS) == WAIT_OBJECT_0;
                if !finished {
                    CancelIoEx(handle, &*over);
                    stuck = WaitForSingleObject(event, WRITE_TIMEOUT_MS) != WAIT_OBJECT_0;
                }
                let mut n = 0u32;
                done = !stuck && finished && GetOverlappedResult(handle, &*over, &mut n, 1) != 0;
            }
            if stuck {
                std::mem::forget(over);
                std::mem::forget(data);
            }
            CloseHandle(event);
            done
        }
    }
}

/// Sets a feature report, then reads it back until the device stops saying it is busy.
///
/// The handle asks for no access, so Windows allows this even on a mouse's own collection
/// (where Razer mice keep their battery report), and nothing the device sends is ever read.
pub fn feature(target: &Collection, request: &[u8], wait: Duration, is_busy: &dyn Fn(&[u8]) -> bool, reads: usize) -> Option<Vec<u8>> {
    if request.is_empty() || target.feature_len != request.len() || !permitted(target) || over_cap() {
        return None;
    }
    SENT.fetch_add(1, Ordering::Relaxed);
    let mut h = open(&target.path, 0, 0)?;
    let mut buf = request.to_vec();
    if unsafe { HidD_SetFeature(h.0, buf.as_mut_ptr() as _, buf.len() as u32) } == 0 {
        // One receiver refuses a handle opened without access; it gets a second try with it.
        if !retries_feature(target) || over_cap() {
            return None;
        }
        h = open(&target.path, GENERIC_READ | GENERIC_WRITE, 0)?;
        let mut buf = request.to_vec();
        if unsafe { HidD_SetFeature(h.0, buf.as_mut_ptr() as _, buf.len() as u32) } == 0 {
            return None;
        }
    }
    for _ in 0..reads {
        std::thread::sleep(wait);
        let mut reply = vec![0u8; request.len()];
        reply[0] = request[0];
        if unsafe { HidD_GetFeature(h.0, reply.as_mut_ptr() as _, reply.len() as u32) } == 0 {
            return None;
        }
        if !is_busy(&reply) {
            return Some(reply);
        }
    }
    None
}

pub(crate) fn retries_feature(c: &Collection) -> bool {
    c.vid == 0x3151 && c.pid == 0x402D && can_ask(c)
}

/// Reads a feature report. Nothing is written, but it is still Padloom asking, so the same
/// permission applies.
pub fn read_feature(target: &Collection, report_id: u8) -> Option<Vec<u8>> {
    if target.feature_len <= 1 || !permitted(target) {
        return None;
    }
    let h = open(&target.path, 0, 0)?;
    let mut buf = vec![0u8; target.feature_len];
    buf[0] = report_id;
    (unsafe { HidD_GetFeature(h.0, buf.as_mut_ptr() as _, buf.len() as u32) } != 0).then_some(buf)
}

// ---- A listener that keeps the last battery value a device sent ----

#[derive(Default)]
struct Heard {
    percent: Option<u8>,
    seen: Option<SystemTime>,
    report: Option<Vec<u8>>,
    candidate: Option<u8>,
    candidate_count: usize,
    notified: Option<Instant>,
    serial: u64,
}

/// Keeps one device's collection open and remembers the last battery value it reported.
pub struct Listener {
    label: &'static str,
    matches: fn(&Collection) -> bool,
    parse: fn(&[u8]) -> Option<u8>,
    confirm: usize,
    heard: Arc<(Mutex<Heard>, Condvar)>,
    reader: Option<Reader>,
}

const STILL_ALIVE_EVERY: Duration = Duration::from_secs(300);

impl Listener {
    /// `confirm` is how many reports in a row must agree before a changed value is believed.
    pub fn new(label: &'static str, matches: fn(&Collection) -> bool, parse: fn(&[u8]) -> Option<u8>, confirm: usize) -> Listener {
        Listener { label, matches, parse, confirm: confirm.max(1), heard: Arc::new((Mutex::new(Heard::default()), Condvar::new())), reader: None }
    }

    pub fn is_listening(&self) -> bool {
        self.reader.as_ref().is_some_and(|r| !r.lost())
    }

    /// The last value heard and when.
    pub fn last(&self) -> Option<(u8, SystemTime)> {
        let h = self.heard.0.lock().unwrap_or_else(|e| e.into_inner());
        Some((h.percent?, h.seen?))
    }

    pub fn last_report(&self) -> Option<Vec<u8>> {
        self.heard.0.lock().unwrap_or_else(|e| e.into_inner()).report.clone()
    }

    /// Opens the matching collection if it isn't open, and closes it if the device has gone.
    pub fn ensure(&mut self, collections: &[Collection]) {
        let target = collections.iter().find(|c| !is_system_reserved(c.usage_page, c.usage) && c.input_len > 0 && (self.matches)(c));
        let Some(target) = target else {
            self.reader = None;
            return;
        };
        if self.reader.as_ref().is_some_and(|r| !r.lost() && r.path().eq_ignore_ascii_case(&target.path)) {
            return;
        }
        let (heard, parse, confirm) = (self.heard.clone(), self.parse, self.confirm);
        self.reader = Reader::open(target, move |r| Self::take(&heard, parse, confirm, r));
        if self.reader.is_none() {
            crate::battery::log(&format!("{}: couldn't open the device to listen", self.label));
        }
    }

    fn take(heard: &(Mutex<Heard>, Condvar), parse: fn(&[u8]) -> Option<u8>, confirm: usize, report: &[u8]) {
        let Some(percent) = parse(report) else { return };
        let notify = {
            let mut h = heard.0.lock().unwrap_or_else(|e| e.into_inner());
            let mut accept = h.percent.is_none() || h.percent == Some(percent);
            if !accept {
                h.candidate_count = if h.candidate == Some(percent) { h.candidate_count + 1 } else { 1 };
                h.candidate = Some(percent);
                accept = h.candidate_count >= confirm;
            }
            if accept {
                h.candidate = None;
                h.candidate_count = 0;
            }
            let changed = accept && h.percent != Some(percent);
            if accept {
                h.percent = Some(percent);
            }
            h.report = Some(report.to_vec());
            // The device is alive, even if the value hasn't changed.
            h.seen = Some(SystemTime::now());
            h.serial += 1;
            let notify = changed || h.notified.is_none_or(|t| t.elapsed() > STILL_ALIVE_EVERY);
            if notify {
                h.notified = Some(Instant::now());
            }
            notify
        };
        heard.1.notify_all();
        if notify {
            crate::battery::live_changed();
        }
    }

    /// Feeds a report in as if the device had sent it (for tests).
    #[cfg(test)]
    pub(crate) fn on_report(&self, report: &[u8]) {
        Self::take(&self.heard, self.parse, self.confirm, report);
    }

    /// Waits for the next report the parser accepts.
    pub fn wait_for_fresh(&self, timeout: Duration) -> bool {
        // A live update only repeats what is already known: it never waits on a device.
        if !self.is_listening() || LIVE.load(Ordering::Relaxed) {
            return false;
        }
        let h = self.heard.0.lock().unwrap_or_else(|e| e.into_inner());
        let start = h.serial;
        let (h, _) = self.heard.1.wait_timeout_while(h, timeout, |h| h.serial == start).unwrap_or_else(|e| e.into_inner());
        h.serial != start
    }

    pub fn stop(&mut self) {
        self.reader = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(vid: u16, usage_page: u16, usage: u16) -> Collection {
        Collection { path: format!("test-{vid:04x}-{usage_page:04x}"), vid, pid: 1, usage_page, usage, input_len: 8, output_len: 8, feature_len: 8, product: "Test".into(), ..Default::default() }
    }

    #[test]
    fn the_systems_mouse_and_keyboard_are_never_touched() {
        assert!(is_system_reserved(1, 2) && is_system_reserved(1, 6));
        assert!(!is_system_reserved(1, 5) && !is_system_reserved(0xFF00, 2));
        assert!(!can_ask(&col(1, 1, 6)) && !is_vendor(&col(1, 1, 6)));
        assert!(can_ask(&col(1, 0xFF00, 1)) && is_vendor(&col(1, 0xFF00, 1)) && !is_vendor(&col(1, 0x0C, 1)));
        assert!(Reader::open(&col(1, 1, 2), |_| {}).is_none());
    }

    #[test]
    fn questions_need_permission_and_stop_at_the_cap() {
        // Listening only: nothing may be asked, and no brand is left waiting.
        new_reading(true, &[]);
        assert!(!permitted(&col(0xAAA1, 0xFF00, 1)));
        // Allowed brands may be asked; any other is noted as waiting for a yes.
        new_reading(false, &[0xAAA2]);
        assert!(permitted(&col(0xAAA2, 0xFF00, 1)));
        assert!(!permitted(&col(0xAAA3, 0xFF00, 1)));
        assert!(waiting_consent().iter().any(|(v, n)| *v == 0xAAA3 && n == "Test"));
        // Once allowed, it stops waiting.
        new_reading(false, &[0xAAA2, 0xAAA3]);
        assert!(!waiting_consent().iter().any(|(v, _)| *v == 0xAAA3));
        // A live update asks nothing.
        set_live(true);
        assert!(!permitted(&col(0xAAA2, 0xFF00, 1)));
        set_live(false);
        // The cap counts every question of the reading.
        new_reading(false, &[0xAAA2]);
        assert!((0..MAX_ASKS).all(|_| !over_cap()) && over_cap());
        new_reading(true, &[]);
    }

    #[test]
    fn a_listener_believes_a_changed_value_only_once_confirmed() {
        fn parse(r: &[u8]) -> Option<u8> {
            (r.len() >= 2 && r[0] == 0xBB && r[1] <= 100).then(|| r[1])
        }
        let l = Listener::new("test", |_| true, parse, 2);
        assert!(l.last().is_none() && !l.is_listening());
        l.on_report(&[0xBB, 80]);
        assert_eq!(l.last().map(|v| v.0), Some(80));
        // Reports the parser turns down change nothing.
        l.on_report(&[0xAA, 10]);
        l.on_report(&[0xBB, 200]);
        assert_eq!(l.last().map(|v| v.0), Some(80));
        // A different value needs two in a row.
        l.on_report(&[0xBB, 79]);
        assert_eq!(l.last().map(|v| v.0), Some(80));
        l.on_report(&[0xBB, 12]);
        assert_eq!(l.last().map(|v| v.0), Some(80));
        l.on_report(&[0xBB, 12]);
        assert_eq!(l.last().map(|v| v.0), Some(12));
        assert_eq!(l.last_report(), Some(vec![0xBB, 12]));
    }
}
