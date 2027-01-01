//! stats.cc, opened beside Siege. Which part of the body a hit landed on is only known from the
//! log its overlay keeps on this PC (see `hitlog`), so where it is installed Padloom opens it
//! when Siege starts, without a window. It is opened again when it crashes; closed by the player
//! it stays closed until the next start of Siege. Where it isn't installed nothing happens, and
//! the setting for it isn't shown.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const PROGRAM: &str = "stats.cc.exe";
/// Where its installer notes what it put where: the same on every PC.
const INSTALLED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\197f8969-5847-5b2a-89d1-d8309cb4af1e";

/// How long it may take to come by itself once Siege runs, as when both start with Windows.
const FIRST: Duration = Duration::from_secs(5);
/// How long it is left alone after it crashed.
const AGAIN: Duration = Duration::from_secs(15);
/// How often it is opened in a row, and how long it has to last for that to be forgotten.
const TRIES: u32 = 3;
const LASTED: Duration = Duration::from_secs(600);
/// How long its windows are kept from coming up after it was opened.
const QUIET: Duration = Duration::from_secs(20);

/// The program named by an installer as its picture: "C:\…\stats.cc.exe,0".
fn named(icon: &str) -> Option<PathBuf> {
    let path = icon.rsplit_once(',').filter(|(_, n)| n.trim().parse::<i32>().is_ok()).map_or(icon, |(p, _)| p);
    let path = PathBuf::from(path.trim().trim_matches('"'));
    (path.is_absolute() && path.file_name().is_some_and(|f| f.eq_ignore_ascii_case(PROGRAM))).then_some(path)
}

/// Where it is installed, if it is. Looked up again now and then.
fn program() -> Option<PathBuf> {
    static FOUND: Mutex<Option<(Instant, Option<PathBuf>)>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, p)) = found.as_ref().filter(|f| f.0.elapsed() < Duration::from_secs(10)) {
        return p.clone();
    }
    let usual = std::env::var_os("ProgramFiles").map(|p| Path::new(&p).join("stats.cc").join(PROGRAM));
    let path = [true, false].into_iter().filter_map(|all| named(&crate::platform::registry_text(all, INSTALLED, "DisplayIcon")?)).chain(usual).find(|p| p.is_file());
    *found = Some((Instant::now(), path.clone()));
    path
}

/// Whether the setting for it means anything on this PC.
pub fn installed() -> bool {
    cfg!(test) || program().is_some()
}

/// What may be opened. A build for trying things out never opens the real one: only what
/// PADLOOM_BESIDE names.
fn opened() -> Option<PathBuf> {
    if cfg!(debug_assertions) { std::env::var_os("PADLOOM_BESIDE").map(PathBuf::from) } else { program() }
}

/// How it is, for the diagnostics.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Runs,
    /// Not running, though it should be.
    Missing,
    /// Not running, and nobody asked for it.
    Off,
    Refused,
}

static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// None where it isn't installed.
pub fn state(c: &super::cfg::Cfg, siege: bool) -> Option<State> {
    let program = program()?;
    Some(match () {
        _ if main_one(&program).is_some() => State::Runs,
        _ if REFUSED.load(std::sync::atomic::Ordering::Relaxed) => State::Refused,
        _ if siege && wanted(c) => State::Missing,
        _ => State::Off,
    })
}

/// Whether there is something to open it for.
fn wanted(c: &super::cfg::Cfg) -> bool {
    c.general.on && c.general.stats_app && (c.report.on || c.board.on)
}

/// Its process: it has many, and the first of them started the others.
fn main_one(program: &Path) -> Option<u32> {
    let all: Vec<_> = crate::platform::running().into_iter().filter(|p| program.file_name().is_some_and(|f| f.eq_ignore_ascii_case(&p.2))).collect();
    all.iter().find(|p| all.iter().all(|o| o.0 != p.1)).map(|p| p.0)
}

/// How it stands as Siege runs.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stands {
    Runs,
    Gone,
    /// It ran a moment ago: whether it crashed, or else was closed.
    Ended { crashed: bool },
}

/// When to open it, over one start of Siege.
#[derive(Default)]
struct Watch {
    tries: u32,
    /// It has run since Siege was started, and was closed by the player.
    seen: bool,
    closed: bool,
    /// Since when it runs, and since when it doesn't.
    runs: Option<Instant>,
    gone: Option<Instant>,
}

impl Watch {
    /// Whether to open it now.
    fn look(&mut self, stands: Stands, now: Instant) -> bool {
        if stands == Stands::Runs {
            let since = *self.runs.get_or_insert(now);
            if now.duration_since(since) >= LASTED {
                self.tries = 0;
            }
            (self.gone, self.closed, self.seen) = (None, false, true);
            return false;
        }
        self.runs = None;
        if let Stands::Ended { crashed } = stands {
            // From here on it is counted, not from when it was opened.
            (self.gone, self.seen, self.closed) = (Some(now), true, !crashed);
        }
        let gone = *self.gone.get_or_insert(now);
        let wait = if self.seen || self.tries > 0 { AGAIN } else { FIRST };
        if self.closed || self.tries >= TRIES || now.duration_since(gone) < wait {
            return false;
        }
        (self.tries, self.gone) = (self.tries + 1, Some(now));
        true
    }
}

/// A process that is waited for.
struct Held(HANDLE);

impl Held {
    fn of(pid: u32) -> Option<Held> {
        let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then_some(Held(h))
    }

    /// What it ended with, once it has.
    fn ended(&self) -> Option<u32> {
        let mut code = 0;
        unsafe { (WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 && GetExitCodeProcess(self.0, &mut code) != 0).then_some(code) }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Starts looking, the first time the report or the scoreboard is wanted.
pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    if cfg!(test) {
        return;
    }
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-beside".into()).spawn(|| follow(|| crate::replay::running().is_some()));
    });
}

fn follow(siege: fn() -> bool) {
    let mut watch = Watch::default();
    let mut held: Option<Held> = None;
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let Some(path) = (wanted(&super::now()) && siege()).then(opened).flatten() else {
            (watch, held) = (Watch::default(), None);
            continue;
        };
        let ended = held.as_ref().and_then(Held::ended);
        if ended.is_some() {
            held = None;
        }
        let stands = match ended {
            Some(code) => Stands::Ended { crashed: code != 0 },
            None if held.is_some() => Stands::Runs,
            None => match main_one(&path) {
                Some(pid) => {
                    held = Held::of(pid);
                    Stands::Runs
                }
                None => Stands::Gone,
            },
        };
        if watch.look(stands, Instant::now()) {
            let run = open(&path);
            REFUSED.store(run.is_err(), std::sync::atomic::Ordering::Relaxed);
            if let Ok((pid, h)) = run {
                keep_back(pid, &h, QUIET);
                held = Some(h);
            }
        }
    }
}

/// Opens it as a program that comes up without a window. The error is Windows' number for it.
fn open(path: &Path) -> Result<(u32, Held), u32> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (file, folder) = (wide(path.as_os_str()), wide(path.parent().unwrap_or(Path::new("")).as_os_str()));
    let mut line: Vec<u16> = [34].into_iter().chain(path.as_os_str().encode_wide()).chain([34, 0]).collect();
    unsafe {
        let mut how: STARTUPINFOW = std::mem::zeroed();
        how.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        // Windows goes by this at the first window a program shows.
        (how.dwFlags, how.wShowWindow) = (STARTF_USESHOWWINDOW | STARTF_FORCEOFFFEEDBACK, SW_HIDE as u16);
        let mut run: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(file.as_ptr(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, NORMAL_PRIORITY_CLASS, std::ptr::null(), folder.as_ptr(), &how, &mut run) == 0 {
            return Err(GetLastError());
        }
        CloseHandle(run.hThread);
        Ok((run.dwProcessId, Held(run.hProcess)))
    }
}

/// Hides each window it brings up in its first while, once: one that is asked for again after
/// that, by its picture beside the clock, stays.
fn keep_back(pid: u32, held: &Held, time: Duration) {
    let (began, mut hidden) = (Instant::now(), Vec::new());
    while began.elapsed() < time && held.ended().is_none() {
        for w in windows(pid) {
            if !hidden.contains(&w) {
                unsafe { ShowWindowAsync(w as HWND, SW_HIDE) };
                hidden.push(w);
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// The ordinary windows of a process that are on screen: not what it lays over a game.
fn windows(pid: u32) -> Vec<isize> {
    unsafe extern "system" fn each(w: HWND, to: LPARAM) -> i32 {
        unsafe {
            let (pid, found) = &mut *(to as *mut (u32, Vec<isize>));
            let mut of = 0;
            GetWindowThreadProcessId(w, &mut of);
            if of == *pid && IsWindowVisible(w) != 0 {
                let (style, more) = (GetWindowLongPtrW(w, GWL_STYLE) as u32, GetWindowLongPtrW(w, GWL_EXSTYLE) as u32);
                if style & WS_CAPTION == WS_CAPTION && more & (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0 {
                    found.push(w as isize);
                }
            }
            1
        }
    }
    let mut to = (pid, Vec::new());
    unsafe { EnumWindows(Some(each), &mut to as *mut (u32, Vec<isize>) as LPARAM) };
    to.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use Stands::*;

    /// Looks every three seconds, and says at which of them it was opened.
    fn over(w: &mut Watch, from: Instant, at: std::ops::Range<u64>, stands: impl Fn(u64) -> Stands) -> Vec<u64> {
        at.step_by(3).filter(|s| w.look(stands(*s), from + Duration::from_secs(*s))).collect()
    }

    #[test]
    fn it_is_opened_with_siege_unless_it_runs_already() {
        let t = Instant::now();
        assert!(over(&mut Watch::default(), t, 0..300, |_| Runs).is_empty());
        // It comes by itself a moment after Siege.
        assert!(over(&mut Watch::default(), t, 0..300, |s| if s < 4 { Gone } else { Runs }).is_empty());
        let mut w = Watch::default();
        assert_eq!(over(&mut w, t, 0..9, |_| Gone), [6]);
        assert!(over(&mut w, t, 9..300, |_| Runs).is_empty());
    }

    #[test]
    fn a_crash_brings_it_back_and_closing_it_doesnt() {
        let t = Instant::now();
        let mut w = Watch::default();
        let told = |crashed| move |s| if s < 30 { Runs } else if s == 30 { Ended { crashed } } else { Gone };
        assert_eq!(over(&mut w, t, 0..48, told(true)), [45]);
        let mut w = Watch::default();
        assert!(over(&mut w, t, 0..900, told(false)).is_empty());
        // So it is when it crashes right after it was opened.
        let soon = |s| if s == 12 { Ended { crashed: true } } else { Gone };
        assert_eq!(over(&mut Watch::default(), t, 0..30, soon), [6, 27]);
        // Opened again by the player, a crash counts as before.
        assert_eq!(over(&mut w, t, 900..945, |s| if s < 920 { Runs } else if s < 922 { Ended { crashed: true } } else { Gone }).len(), 1);
    }

    #[test]
    fn what_keeps_crashing_is_left_alone() {
        let t = Instant::now();
        let mut w = Watch::default();
        assert_eq!(over(&mut w, t, 0..900, |_| Gone).len(), TRIES as usize);
        // Having lasted for a while it gets its tries back.
        assert!(over(&mut w, t, 900..1560, |_| Runs).is_empty());
        assert_eq!(over(&mut w, t, 1560..2400, |_| Gone).len(), TRIES as usize);
    }

    #[test]
    fn the_program_is_read_off_what_its_installer_noted() {
        let there = Some(PathBuf::from(r"C:\Program Files\stats.cc\stats.cc.exe"));
        assert_eq!(named(r"C:\Program Files\stats.cc\stats.cc.exe,0"), there);
        assert_eq!(named(r#""C:\Program Files\stats.cc\stats.cc.exe""#), there);
        for no in ["", ",0", "stats.cc.exe", r"C:\Program Files\stats.cc\Uninstall stats.cc.exe,0", r"C:\Windows\System32\cmd.exe"] {
            assert_eq!(named(no), None, "{no}");
        }
    }

    #[test]
    fn it_is_only_wanted_for_what_it_helps() {
        let mut c = super::super::cfg::Cfg::default();
        assert!(wanted(&c));
        c.report.on = false;
        assert!(wanted(&c));
        c.board.on = false;
        assert!(!wanted(&c));
        c.report.on = true;
        c.general.stats_app = false;
        assert!(!wanted(&c));
        (c.general.stats_app, c.general.on) = (true, false);
        assert!(!wanted(&c));
    }

    /// PADLOOM_BESIDE=program: opens it the way Siege's start does, and says what was to be seen
    /// of its windows.
    #[test]
    #[ignore]
    fn nothing_of_it_is_seen_when_it_is_opened() {
        let (pid, held) = open(Path::new(&std::env::var("PADLOOM_BESIDE").unwrap())).unwrap();
        let watch = std::thread::spawn(move || {
            let (began, mut seen) = (Instant::now(), 0);
            while began.elapsed() < Duration::from_secs(7) {
                seen += usize::from(!windows(pid).is_empty());
                std::thread::sleep(Duration::from_millis(5));
            }
            seen
        });
        keep_back(pid, &held, Duration::from_secs(5));
        let seen = watch.join().unwrap();
        println!("seen in {seen} looks 5 ms apart, in front: {}, ended: {:?}", crate::platform::foreground_exe().is_some_and(|f| f.contains("standin")), held.ended());
        assert!(seen < 20, "{seen}");
    }

    /// PADLOOM_BESIDE=program: follows it for a little over a minute as if Siege ran, and says
    /// when it was there.
    #[test]
    #[ignore]
    fn it_comes_with_siege_and_back_after_a_crash() {
        let path = opened().unwrap();
        std::thread::spawn(|| follow(|| true));
        let (began, mut was) = (Instant::now(), None);
        while began.elapsed() < Duration::from_secs(72) {
            let now = main_one(&path);
            if now != was {
                println!("{:>5.1} s: {}", began.elapsed().as_secs_f32(), if now.is_some() { "there" } else { "gone" });
                was = now;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
