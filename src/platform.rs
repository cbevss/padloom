//! Win32 helpers: foreground process, startup registration, single instance, window show/hide, key capture.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Lower-cased executable file name of the foreground window's process.
/// Whether the window in front belongs to a game (an exe inside a game library folder).
pub fn foreground_is_game() -> bool {
    foreground_path().is_some_and(|p| game_from_path(&p).is_some())
}

/// The game in front, if what is in front is a game: its program ("game.exe") and its name.
pub fn foreground_game() -> Option<(String, String)> {
    let path = foreground_path()?;
    let name = game_from_path(&path)?;
    Some((path.rsplit(['\\', '/']).next()?.to_lowercase(), name))
}

pub fn foreground_exe() -> Option<String> {
    foreground_path().and_then(|path| path.rsplit(['\\', '/']).next().map(|s| s.to_lowercase()))
}

/// Whether the window in front is one of this Padloom's own. `foreground_exe` says nothing of those.
pub fn foreground_is_ours() -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) != 0 && pid == GetCurrentProcessId() }
}

fn foreground_path() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 || len == 0 || len as usize > buf.len() {
            return None;
        }
        Some(OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned())
    }
}

/// The program a process runs, by its full path.
fn path_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        (ok != 0 && len > 0 && len as usize <= buf.len()).then(|| OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned())
    }
}

/// The window of a running game: the biggest one showing that belongs to a game's program.
/// It need not be in front.
pub fn game_window() -> Option<isize> {
    unsafe extern "system" fn each(hwnd: HWND, best: LPARAM) -> BOOL {
        unsafe {
            let best = &mut *(best as *mut (i64, isize));
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 || pid == GetCurrentProcessId() {
                return 1;
            }
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            let size = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
            if size > best.0 && size >= 320 * 200 && path_of_pid(pid).is_some_and(|p| game_from_path(&p).is_some()) {
                *best = (size, hwnd as isize);
            }
            1
        }
    }
    let mut best = (0i64, 0isize);
    unsafe {
        EnumWindows(Some(each), &mut best as *mut (i64, isize) as LPARAM);
    }
    (best.1 != 0).then_some(best.1)
}

fn process_elevated(h: windows_sys::Win32::Foundation::HANDLE) -> bool {
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::OpenProcessToken;
    unsafe {
        let mut tok = std::ptr::null_mut();
        if OpenProcessToken(h, TOKEN_QUERY, &mut tok) == 0 {
            return false;
        }
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(tok, TokenElevation, &mut e as *mut _ as *mut _, std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len);
        CloseHandle(tok);
        ok != 0 && e.TokenIsElevated != 0
    }
}

/// True when the window in front runs as administrator and Padloom doesn't. Windows then blocks
/// Padloom's keyboard/mouse hooks and injected keys in that window.
pub fn foreground_blocks_kbm() -> bool {
    unsafe {
        if process_elevated(GetCurrentProcess()) {
            return false;
        }
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            // Can't even look at it: that's what an elevated process looks like from here.
            return true;
        }
        let r = process_elevated(h);
        CloseHandle(h);
        r
    }
}

/// Folders games install into (lower case, backslashes).
const GAME_DIRS: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\xboxgames\\",
    "\\riot games\\",
    "\\ea games\\",
    "\\ubisoft game launcher\\games\\",
    "\\gog galaxy\\games\\",
    "\\battle.net\\",
];

/// Launchers and helpers that live in game folders but aren't games.
const NOT_GAMES: &[&str] = &["epicgameslauncher", "epicwebhelper", "unrealcefsubprocess", "crashreportclient", "riotclientservices", "riotclientux", "battle.net", "agent", "eadesktop", "eabackgroundservice", "mcplaceholderstub"];

/// Programs Steam installs beside games that aren't games: Wallpaper Engine (wallpaper32,
/// wallpaper64 and its helpers), SteamVR and Steam's own shared files. And Riot's and Epic's
/// launchers with what they run beside their games, such as Epic's overlay, which stays open
/// after the game has closed.
const NOT_GAME_DIRS: &[&str] = &["\\riot games\\riot client", "\\epic games\\launcher\\", "\\epic games\\epic online services\\", "\\steamapps\\common\\wallpaper_engine\\", "\\steamapps\\common\\steamvr\\", "\\steamapps\\common\\steamworks shared\\", "\\steamapps\\common\\steam controller configs\\"];

/// Whether a program is Siege, wherever it is installed: Ubisoft's launcher lets everybody choose
/// a folder of their own. Its launcher and helpers ("RainbowSixLauncher.exe") aren't it.
fn siege_itself(path: &str) -> bool {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
    file.strip_suffix(".exe").is_some_and(|f| f == "rainbowsix" || f.starts_with("rainbowsix_"))
}

/// Game name from an executable path, if it's inside a game library folder.
pub fn game_from_path(path: &str) -> Option<String> {
    if siege_itself(path) {
        return Some("Rainbow Six".to_string());
    }
    let p = path.to_lowercase().replace('/', "\\");
    if !GAME_DIRS.iter().any(|d| p.contains(d)) || NOT_GAME_DIRS.iter().any(|d| p.contains(d)) {
        return None;
    }
    let file = path.rsplit(['\\', '/']).next()?;
    let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    let lower = stem.to_lowercase();
    if NOT_GAMES.iter().any(|n| lower == *n) || lower.contains("launcher") || lower.contains("crash") || lower.contains("helper") {
        return None;
    }
    // "RocketLeague" -> "Rocket League", and drop "-Win64-Shipping" style suffixes.
    let base = stem.split(['-', '_']).next().unwrap_or(stem);
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in base.chars() {
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase();
        out.push(ch);
    }
    Some(out)
}

/// Name of a running game, if any (checked at most every two seconds).
pub fn running_game() -> Option<String> {
    running_games().into_iter().next().map(|g| g.0)
}

/// What the game whose program this is would be called while it runs.
pub fn name_of_game(path: &str) -> Option<String> {
    game_from_path(path).map(|g| game_title(path).unwrap_or(g))
}

/// Every game running, each once: its name and its program's path.
pub fn running_games() -> Vec<(String, String)> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    type Found = Option<(Instant, Vec<(String, String)>)>;
    static CACHE: Mutex<Found> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, g)) = c.as_ref() {
        if t.elapsed() < Duration::from_secs(2) {
            return g.clone();
        }
    }
    let found = scan_games();
    *c = Some((Instant::now(), found.clone()));
    found
}

/// The game's name as its store writes it ("Tom Clancy's Rainbow Six Siege"), where the path
/// gives a way to find it: Steam keeps it in a small file beside the library, the Epic Games
/// launcher in a list of its own, and elsewhere the game's own folder is used when it reads like
/// a title. None leaves the name made from the exe.
fn game_title(path: &str) -> Option<String> {
    use std::sync::Mutex;
    static FOUND: Mutex<Vec<(String, Option<String>)>> = Mutex::new(Vec::new());
    let p = path.replace('/', "\\");
    let lower = p.to_lowercase();
    let Some((lib, at)) = GAME_DIRS.iter().find_map(|d| lower.find(d).map(|i| (*d, i))) else {
        return siege_itself(path).then(|| "Tom Clancy's Rainbow Six Siege".to_string());
    };
    let rest = &p[at + lib.len()..];
    let folder = &rest[..rest.find('\\')?];
    let key = lower[..at + lib.len() + folder.len()].to_string();
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, title)) = found.iter().find(|(k, _)| *k == key) {
        return title.clone();
    }
    let title = (lib == "\\steamapps\\common\\")
        .then(|| steam_title(std::path::Path::new(&p[..at]).join("steamapps").as_path(), folder))
        .flatten()
        .or_else(|| (lib == "\\epic games\\").then(|| crate::games::epic_title(&key)).flatten())
        .or_else(|| reads_like_a_title(folder).then(|| folder.to_string()))
        .map(|t| tidy_title(&t));
    if found.len() >= 32 {
        found.clear();
    }
    found.push((key, title.clone()));
    title
}

/// The name Steam gives the game installed in `folder`, from the library's appmanifest files.
fn steam_title(steamapps: &std::path::Path, folder: &str) -> Option<String> {
    std::fs::read_dir(steamapps).ok()?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("appmanifest_")).find_map(|e| {
        let text = std::fs::read_to_string(e.path()).ok()?;
        (acf_value(&text, "installdir")?.eq_ignore_ascii_case(folder)).then(|| acf_value(&text, "name")).flatten()
    })
}

/// One value of a Steam manifest: a line of two quoted words, the key then the value.
fn acf_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut parts = l.trim().split('"');
        (parts.nth(1)? == key).then(|| parts.nth(1).map(str::to_string)).flatten().filter(|v| !v.is_empty())
    })
}

/// A folder named the way a title is written, not a short code name like "rocketleague".
fn reads_like_a_title(folder: &str) -> bool {
    folder.contains(' ') && folder.chars().any(|c| c.is_uppercase())
}

/// Trademark signs are dropped: they read oddly in a status.
pub fn tidy_title(t: &str) -> String {
    t.replace(['\u{2122}', '\u{00AE}', '\u{00A9}'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn scan_games() -> Vec<(String, String)> {
    use windows_sys::Win32::System::ProcessStatus::K32EnumProcesses;
    let mut pids = vec![0u32; 4096];
    let mut got = 0u32;
    let mut found: Vec<(String, String)> = Vec::new();
    unsafe {
        if K32EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut got) == 0 {
            return found;
        }
        for &pid in &pids[..got as usize / 4] {
            if pid == 0 {
                continue;
            }
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                continue;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok != 0 && len > 0 && (len as usize) <= buf.len() {
                let path = OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned();
                if let Some(name) = name_of_game(&path).filter(|n| !found.iter().any(|f| f.0 == *n)) {
                    found.push((name, path));
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod game_tests {
    use super::game_from_path;

    #[test]
    fn installed_fonts_are_listed_by_name() {
        assert_eq!(crate::platform::font_name("Arial Bold (TrueType)", "arialbd.ttf").as_deref(), Some("Arial Bold"));
        assert_eq!(crate::platform::font_name("Cambria & Cambria Math (TrueType)", "cambria.ttc").as_deref(), Some("Cambria"));
        assert_eq!(crate::platform::font_name("Bahnschrift (OpenType)", r"C:\Users\me\AppData\Local\Microsoft\Windows\Fonts\b.OTF").as_deref(), Some("Bahnschrift"));
        // Not letters, or not a file that can be drawn with.
        assert_eq!(crate::platform::font_name("Wingdings (TrueType)", "wingding.ttf"), None);
        assert_eq!(crate::platform::font_name("Segoe MDL2 Assets (TrueType)", "segmdl2.ttf"), None);
        assert_eq!(crate::platform::font_name("Courier 10,12,15", "coure.fon"), None);
        // This PC's own: there are some, in order, each once, each a real file.
        let fonts = crate::platform::installed_fonts();
        assert!(fonts.len() > 10, "{}", fonts.len());
        assert!(fonts.windows(2).all(|w| w[0].0.to_lowercase() < w[1].0.to_lowercase()));
        assert!(fonts.iter().filter(|f| f.1.is_file()).count() * 10 >= fonts.len() * 9);
    }

    #[test]
    fn a_game_is_called_what_its_store_calls_it() {
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"359550\"\n\t\"name\"\t\t\"Tom Clancy's Rainbow Six\u{00AE} Siege\"\n\t\"installdir\"\t\t\"Tom Clancy's Rainbow Six Siege\"\n}\n";
        assert_eq!(super::acf_value(acf, "name").map(|n| super::tidy_title(&n)).as_deref(), Some("Tom Clancy's Rainbow Six Siege"));
        assert_eq!(super::acf_value(acf, "installdir").as_deref(), Some("Tom Clancy's Rainbow Six Siege"));
        assert_eq!(super::acf_value(acf, "missing"), None);
        // With no manifest to read, the game's folder is used when it reads like a title.
        assert_eq!(super::game_title(r"Z:\Nowhere\steamapps\common\Tom Clancy's Rainbow Six Siege\RainbowSix.exe").as_deref(), Some("Tom Clancy's Rainbow Six Siege"));
        assert_eq!(super::game_title(r"Z:\Epic Games\rocketleague\Binaries\Win64\RocketLeague.exe"), None, "a code name is left to the exe's name");
        assert_eq!(super::game_title(r"C:\Windows\explorer.exe"), None);
    }

    #[test]
    fn siege_is_found_wherever_it_is_installed() {
        for there in [r"E:\Games\R6\RainbowSix.exe", r"D:\Ubisoft\Tom Clancy's Rainbow Six Siege\RainbowSix_BE.exe", r"C:\Program Files\Epic Games\RainbowSixSiege\RainbowSix_EAC.exe"] {
            assert!(super::name_of_game(there).is_some_and(|n| crate::replay::is_siege(&n)), "{there}");
        }
        assert_eq!(super::name_of_game(r"E:\Games\R6\RainbowSix.exe").as_deref(), Some("Tom Clancy's Rainbow Six Siege"));
        for not in [r"E:\Games\R6\RainbowSixLauncher.exe", r"E:\Games\R6\RainbowSixHelper.exe", r"E:\Games\R6\Notes.exe"] {
            assert_eq!(game_from_path(not), None, "{not}");
        }
    }

    #[test]
    fn names_games_and_skips_launchers() {
        assert_eq!(game_from_path(r"D:\Epic Games\rocketleague\Binaries\Win64\RocketLeague.exe").as_deref(), Some("Rocket League"));
        assert_eq!(game_from_path(r"C:\Program Files (x86)\Steam\steamapps\common\Hades\x64\Hades.exe").as_deref(), Some("Hades"));
        assert_eq!(game_from_path(r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"), None);
        assert_eq!(game_from_path(r"C:\Windows\explorer.exe"), None);
        // Wallpaper Engine comes from Steam but is no game.
        assert_eq!(game_from_path(r"C:\Program Files (x86)\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe"), None);
        assert_eq!(game_from_path(r"D:\SteamLibrary\steamapps\common\wallpaper_engine\bin\webwallpaper32.exe"), None);
        // Riot's launcher runs beside its games, and is none.
        assert_eq!(game_from_path(r"C:\Riot Games\Riot Client\RiotClientElectron\Riot Client.exe"), None);
        for epic in [r"C:\Users\me\AppData\Local\Epic Games\Launcher\Overlay\EOSOverlayRenderer-Win64-Shipping.exe", r"C:\Program Files (x86)\Epic Games\Epic Online Services\EpicOnlineServicesUserHelper.exe"] {
            assert_eq!(game_from_path(epic), None, "{epic}");
        }
        assert_eq!(game_from_path(r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe").as_deref(), Some("VALORANT"));
    }
}

/// A font's name as Windows lists it, tidied for showing: None for anything that isn't a font
/// file egui can draw letters with.
pub fn font_name(listed: &str, file: &str) -> Option<String> {
    let ext = file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
        return None;
    }
    // "Cambria & Cambria Math (TrueType)": the first font in the file, without the kind.
    let name = listed.split(" (").next().unwrap_or(listed).split(" & ").next().unwrap_or(listed).trim();
    let low = name.to_ascii_lowercase();
    let symbols = ["webdings", "wingdings", "marlett", "symbol", "mdl2", "fluent icons", "holomdl", "emoji", "extra", "bookshelf", "ms outlook", "ms reference specialty"];
    (!name.is_empty() && !symbols.iter().any(|s| low.contains(s))).then(|| name.to_string())
}

/// Every font installed on this PC, for everyone and for this user: name and file, by name.
pub fn installed_fonts() -> &'static [(String, std::path::PathBuf)] {
    static FONTS: std::sync::OnceLock<Vec<(String, std::path::PathBuf)>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
        let mut out: Vec<(String, std::path::PathBuf)> = Vec::new();
        let path = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts");
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            unsafe {
                let mut key: HKEY = std::ptr::null_mut();
                if RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS {
                    continue;
                }
                for i in 0.. {
                    let (mut name, mut data) = ([0u16; 512], [0u16; 1024]);
                    let (mut name_len, mut data_len, mut kind) = (name.len() as u32, (data.len() * 2) as u32, 0u32);
                    let rc = RegEnumValueW(key, i, name.as_mut_ptr(), &mut name_len, std::ptr::null(), &mut kind, data.as_mut_ptr().cast(), &mut data_len);
                    if rc == ERROR_NO_MORE_ITEMS {
                        break;
                    }
                    if rc != ERROR_SUCCESS || kind != REG_SZ {
                        continue;
                    }
                    let listed = String::from_utf16_lossy(&name[..name_len as usize]);
                    let file = String::from_utf16_lossy(&data[..(data_len as usize / 2).min(data.len())]);
                    let file = file.trim_end_matches('\0');
                    if let Some(name) = font_name(&listed, file) {
                        let file = std::path::PathBuf::from(file);
                        out.push((name, if file.is_absolute() { file } else { dir.join(file) }));
                    }
                }
                RegCloseKey(key);
            }
        }
        out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        out.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
        out
    })
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Padloom";

pub fn set_launch_at_startup(enable: bool) -> Result<(), String> {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(RUN_KEY);
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_SET_VALUE, &mut key);
        if rc != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed ({rc})"));
        }
        let name = wide(RUN_VALUE);
        let rc = if enable {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = wide(&format!("\"{}\" --minimized", exe.display()));
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, cmd.as_ptr() as *const u8, (cmd.len() * 2) as u32)
        } else {
            let rc = RegDeleteValueW(key, name.as_ptr());
            if rc == ERROR_FILE_NOT_FOUND { ERROR_SUCCESS } else { rc }
        };
        RegCloseKey(key);
        if rc == ERROR_SUCCESS { Ok(()) } else { Err(format!("registry write failed ({rc})")) }
    }
}

/// Holds the named mutex for the process lifetime.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// Returns None when another instance already owns the mutex.
    pub fn acquire() -> Option<Self> {
        unsafe {
            // PADLOOM_TEST_INSTANCE lets a dev build run beside the installed copy.
            let suffix = std::env::var("PADLOOM_TEST_INSTANCE").unwrap_or_default();
            let name = wide(&format!("Local\\PadloomSingleInstance{suffix}"));
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if h.is_null() {
                return Some(Self(h));
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

pub fn find_main_window() -> isize {
    unsafe { FindWindowW(std::ptr::null(), wide(crate::APP_NAME).as_ptr()) as isize }
}

pub fn show_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        ShowWindow(h, SW_SHOW);
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
}

/// Rounded Windows 11 corners, a border in the app's colour and the system shadow for the frameless window.
pub fn style_window(hwnd: isize, border_rgb: [u8; 3]) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
    use windows_sys::Win32::UI::Controls::MARGINS;
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &corner as *const _ as *const _, std::mem::size_of_val(&corner) as u32);
        let colour: u32 = border_rgb[0] as u32 | (border_rgb[1] as u32) << 8 | (border_rgb[2] as u32) << 16;
        DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &colour as *const _ as *const _, 4);
        let m = MARGINS { cxLeftWidth: 1, cxRightWidth: 1, cyTopHeight: 1, cyBottomHeight: 1 };
        DwmExtendFrameIntoClientArea(h, &m);
    }
}

/// For a window that draws its own round corners and edge, with what is behind it between them:
/// Windows adds neither of its own.
pub fn bare_window(hwnd: isize) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute};
    const NO_COLOUR: u32 = 0xFFFF_FFFE;
    unsafe {
        let corner = DWMWCP_DONOTROUND;
        DwmSetWindowAttribute(hwnd as HWND, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &corner as *const _ as *const _, std::mem::size_of_val(&corner) as u32);
        DwmSetWindowAttribute(hwnd as HWND, DWMWA_BORDER_COLOR as u32, &NO_COLOUR as *const _ as *const _, 4);
    }
}

pub fn hide_window(hwnd: isize) {
    if hwnd != 0 {
        unsafe { ShowWindow(hwnd as HWND, SW_HIDE) };
    }
}

pub fn key_is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

/// Snapshot of which virtual keys are physically down, for the "press a key" capture.
pub fn keys_down() -> Vec<u16> {
    let mut v = Vec::new();
    for vk in 1u16..=0xFE {
        // Generic Shift/Ctrl/Alt are reported alongside their left/right variants; keep the specific ones.
        if matches!(vk, 0x10 | 0x11 | 0x12) {
            continue;
        }
        if unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0 {
            v.push(vk);
        }
    }
    v
}

/// Has the thread that asks give way to everything else the PC does.
pub fn go_quietly() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// The programs running: the number of each, that of the one that started it, and its file's name.
pub fn running() -> Vec<(u32, u32, String)> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            out.push((entry.th32ProcessID, entry.th32ParentProcessID, String::from_utf16_lossy(&entry.szExeFile[..len])));
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// True while the process exists and hasn't exited.
pub fn process_alive(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let alive = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        alive
    }
}

/// Waits (bounded) for a process to exit; used after a self-update so the new exe can take the lock.
pub fn wait_for_pid(pid: u32, timeout_ms: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, timeout_ms);
            CloseHandle(h);
        }
    }
}

fn file_dialog(save: bool, owner: isize, default_name: &str, filter: &str, ext: &str) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut buf = [0u16; 1024];
    for (i, c) in default_name.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = c;
    }
    let ext = wide(ext);
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as HWND;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrDefExt = ext.as_ptr();
    ofn.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
    let ok = unsafe { if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) } };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(std::path::PathBuf::from(OsString::from_wide(&buf[..len])))
}

/// Opens either profile format.
pub fn open_profile_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", "Profiles (*.padloom;*.amgp;*.xml;*.vdf)\0*.padloom;*.amgp;*.xml;*.vdf\0Padloom profile (*.padloom)\0*.padloom\0AntiMicroX profile (*.amgp)\0*.amgp\0DS4Windows profile (*.xml)\0*.xml\0Steam Input layout (*.vdf)\0*.vdf\0All files (*.*)\0*.*\0\0", "padloom")
}

pub fn open_program_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", "Programs (*.exe;*.bat;*.cmd;*.lnk)\0*.exe;*.bat;*.cmd;*.lnk\0All files (*.*)\0*.*\0\0", "exe")
}

pub fn open_image_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", "Images (*.png;*.jpg;*.jpeg;*.webp)\0*.png;*.jpg;*.jpeg;*.webp\0All files (*.*)\0*.*\0\0", "png")
}

pub fn open_music_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", "Music (*.mp3;*.m4a;*.wav;*.flac;*.wma;*.aac)\0*.mp3;*.m4a;*.wav;*.flac;*.wma;*.aac\0All files (*.*)\0*.*\0\0", "mp3")
}

pub fn open_video_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", "Videos (*.mp4;*.mov;*.m4v)\0*.mp4;*.mov;*.m4v\0All files (*.*)\0*.*\0\0", "mp4")
}

/// Puts a file on the clipboard, as copying it in Explorer does, so it can be pasted into a
/// chat or a folder. Says whether it worked.
pub fn copy_file(path: &std::path::Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    const CF_HDROP: u32 = 15;
    // A header saying where the names start and that they are wide text, then the one name,
    // then an empty name to end the list.
    const HEAD: usize = 20;
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, HEAD + name.len() * 2);
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::write_bytes(p, 0, HEAD);
        (p as *mut u32).write_unaligned(HEAD as u32);
        (p.add(16) as *mut u32).write_unaligned(1);
        std::ptr::copy_nonoverlapping(name.as_ptr() as *const u8, p.add(HEAD), name.len() * 2);
        GlobalUnlock(h);
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(h);
            return false;
        }
        EmptyClipboard();
        // Once the clipboard has it, it is the clipboard's to free.
        let taken = !SetClipboardData(CF_HDROP, h).is_null();
        if !taken {
            GlobalFree(h);
        }
        CloseClipboard();
        taken
    }
}

/// Puts words on the clipboard. Says whether it worked.
pub fn copy_text(text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().filter(|c| *c != 0).chain([0]).collect();
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() || OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        GlobalUnlock(h);
        EmptyClipboard();
        // Once the clipboard has it, it is the clipboard's to free.
        let taken = !SetClipboardData(CF_UNICODETEXT, h).is_null();
        if !taken {
            GlobalFree(h);
        }
        CloseClipboard();
        taken
    }
}

/// Text currently on the clipboard.
pub fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let out = if h.is_null() {
            None
        } else {
            let p = GlobalLock(h) as *const u16;
            if p.is_null() {
                None
            } else {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                GlobalUnlock(h);
                Some(s)
            }
        };
        CloseClipboard();
        out
    }
}

pub fn open_script_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", "Scripts (*.luau;*.lua;*.py;*.js;*.mjs;*.ps1;*.mcfunction;*.cfg;*.txt)\0*.luau;*.lua;*.py;*.js;*.mjs;*.ps1;*.mcfunction;*.cfg;*.txt\0All files (*.*)\0*.*\0\0", "lua")
}

/// Asks for a folder. None if the dialog was closed without choosing one.
pub fn pick_folder(owner: isize, title: &str) -> Option<std::path::PathBuf> {
    // Declared here: windows-sys keeps these behind a feature nothing else in Padloom needs.
    #[repr(C)]
    struct BrowseInfo {
        owner: isize,
        root: *const core::ffi::c_void,
        display_name: *mut u16,
        title: *const u16,
        flags: u32,
        callback: *const core::ffi::c_void,
        param: isize,
        image: i32,
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHBrowseForFolderW(info: *const BrowseInfo) -> *mut core::ffi::c_void;
        fn SHGetPathFromIDListW(item: *const core::ffi::c_void, path: *mut u16) -> i32;
    }
    const BIF_RETURNONLYFSDIRS: u32 = 0x1;
    const BIF_NEWDIALOGSTYLE: u32 = 0x40;
    let title = wide(title);
    let mut name = [0u16; 260];
    let info = BrowseInfo { owner, root: std::ptr::null(), display_name: name.as_mut_ptr(), title: title.as_ptr(), flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE, callback: std::ptr::null(), param: 0, image: 0 };
    unsafe {
        let item = SHBrowseForFolderW(&info);
        if item.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let ok = SHGetPathFromIDListW(item, buf.as_mut_ptr()) != 0;
        windows_sys::Win32::System::Com::CoTaskMemFree(item as _);
        let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
        (ok && len > 0).then(|| std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len])))
    }
}

pub fn save_backup_dialog(owner: isize, default_name: &str) -> Option<std::path::PathBuf> {
    file_dialog(true, owner, default_name, "Padloom backup (*.padloom-backup)\0*.padloom-backup\0\0", "padloom-backup")
}

pub fn open_backup_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", "Padloom backup (*.padloom-backup)\0*.padloom-backup\0All files (*.*)\0*.*\0\0", "padloom-backup")
}

/// A set of the settings of what is shown over Siege.
const SIEGE_SET: &str = "Padloom Siege settings (*.padloom-siege)\0*.padloom-siege\0";

pub fn save_siege_dialog(owner: isize, default_name: &str) -> Option<std::path::PathBuf> {
    file_dialog(true, owner, default_name, &format!("{SIEGE_SET}\0"), "padloom-siege")
}

pub fn open_siege_dialog(owner: isize) -> Option<std::path::PathBuf> {
    file_dialog(false, owner, "", &format!("{SIEGE_SET}All files (*.*)\0*.*\0\0"), "padloom-siege")
}

pub fn save_padloom_dialog(owner: isize, default_name: &str) -> Option<std::path::PathBuf> {
    file_dialog(true, owner, default_name, "Padloom profile (*.padloom)\0*.padloom\0\0", "padloom")
}

pub fn save_amgp_dialog(owner: isize, default_name: &str) -> Option<std::path::PathBuf> {
    file_dialog(true, owner, default_name, "AntiMicroX profile (*.amgp)\0*.amgp\0\0", "amgp")
}

fn set_reg_string(root: HKEY, path: &str, name: Option<&str>, value: &str) -> bool {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let p = wide(path);
        if RegCreateKeyExW(root, p.as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &mut key, std::ptr::null_mut()) != ERROR_SUCCESS {
            return false;
        }
        let n = name.map(wide);
        let v = wide(value);
        let rc = RegSetValueExW(key, n.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
        RegCloseKey(key);
        rc == ERROR_SUCCESS
    }
}

fn read_reg_string(root: HKEY, path: &str) -> Option<String> {
    unsafe {
        let p = wide(path);
        let mut buf = [0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        if RegGetValueW(root, p.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

/// A text a program noted in the registry, for everybody on this PC or for whoever is signed in.
pub fn registry_text(everybody: bool, path: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let root = if everybody { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    let read = unsafe { RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    (read == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())]))
}

/// "Windows 11 (build 26100)", as far as Windows says.
pub fn windows_name() -> String {
    let value = |name: &str| unsafe {
        let (path, name) = (wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), wide(name));
        let mut buf = [0u16; 64];
        let mut size = (buf.len() * 2) as u32;
        (RegGetValueW(HKEY_LOCAL_MACHINE, path.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())]))
    };
    match value("CurrentBuild").and_then(|b| b.parse::<u32>().ok()) {
        Some(build) => format!("Windows {} (build {build})", if build >= 22000 { "11" } else { "10" }),
        None => "Windows".to_string(),
    }
}

const FILE_CLASS: &str = "Padloom.Profile";

/// Makes double-clicking a .padloom file open it in this (installed) copy. Per user, no admin needed.
pub fn register_file_type() {
    if !is_installed_copy() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.display().to_string();
    let classes = "Software\\Classes";
    let command = format!("\"{exe}\" --import \"%1\"");
    if read_reg_string(HKEY_CURRENT_USER, &format!("{classes}\\{FILE_CLASS}\\shell\\open\\command")).as_deref() == Some(command.as_str()) {
        return;
    }
    let ok = set_reg_string(HKEY_CURRENT_USER, &format!("{classes}\\.padloom"), None, FILE_CLASS)
        & set_reg_string(HKEY_CURRENT_USER, &format!("{classes}\\{FILE_CLASS}"), None, "Padloom profile")
        & set_reg_string(HKEY_CURRENT_USER, &format!("{classes}\\{FILE_CLASS}\\DefaultIcon"), None, &format!("\"{exe}\",0"))
        & set_reg_string(HKEY_CURRENT_USER, &format!("{classes}\\{FILE_CLASS}\\shell\\open\\command"), None, &command);
    if ok {
        unsafe { windows_sys::Win32::UI::Shell::SHChangeNotify(windows_sys::Win32::UI::Shell::SHCNE_ASSOCCHANGED as i32, 0, std::ptr::null(), std::ptr::null()) };
    }
}

fn unregister_file_type() {
    unsafe {
        for k in ["Software\\Classes\\.padloom", "Software\\Classes\\Padloom.Profile"] {
            let k = wide(k);
            RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr());
        }
        windows_sys::Win32::UI::Shell::SHChangeNotify(windows_sys::Win32::UI::Shell::SHCNE_ASSOCCHANGED as i32, 0, std::ptr::null(), std::ptr::null());
    }
}

pub fn open_url(url: &str) {
    if url.starts_with("https://") {
        // Asked of Windows itself, so a long link with & and % in it arrives whole.
        let (verb, link) = (wide("open"), wide(url));
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), link.as_ptr(), std::ptr::null(), std::ptr::null(), windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
        }
    }
}

const QUIT_EVENT: &str = "Local\\PadloomQuit";
const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Padloom";

/// Lets the installer ask a running copy to quit cleanly. Calls `on_quit` on a background thread.
pub fn listen_for_quit(on_quit: impl FnOnce() + Send + 'static) {
    unsafe {
        let name = wide(QUIT_EVENT);
        let h = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
        if h.is_null() {
            return;
        }
        let h = h as usize;
        std::thread::spawn(move || {
            if WaitForSingleObject(h as HANDLE, INFINITE) == WAIT_OBJECT_0 {
                on_quit();
            }
        });
    }
}

pub fn signal_quit() {
    unsafe {
        let name = wide(QUIT_EVENT);
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !h.is_null() {
            SetEvent(h);
            CloseHandle(h);
        }
    }
}

fn known_folder(id: &windows_sys::core::GUID) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        if SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) != 0 || p.is_null() {
            return None;
        }
        let len = (0..).take_while(|i| *p.add(*i) != 0).count();
        let s = OsString::from_wide(std::slice::from_raw_parts(p, len));
        windows_sys::Win32::System::Com::CoTaskMemFree(p as *const _);
        Some(std::path::PathBuf::from(s))
    }
}

pub fn install_dir() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_default().join("Programs").join("Padloom")
}

pub fn is_installed_copy() -> bool {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_string_lossy().to_lowercase())) == Some(install_dir().to_string_lossy().to_lowercase())
}

/// Keeps Apps & Features showing the right version after a self-update.
pub fn refresh_installed_version(version: &str) {
    if !is_installed_copy() {
        return;
    }
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(UNINSTALL_KEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_SET_VALUE, &mut key) == ERROR_SUCCESS {
            let name = wide("DisplayVersion");
            let v = wide(version);
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
            RegCloseKey(key);
        }
    }
}

fn message_box(text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Padloom").as_ptr(), flags) }
}

/// Removes the per-user install. Profiles are kept unless the user chooses to delete them.
pub fn uninstall(quiet: bool) -> i32 {
    if !quiet && message_box("Uninstall Padloom from this PC?", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return 1;
    }
    let wipe_data = !quiet && message_box("Also delete your profiles, macros and settings?\n\nChoose No to keep them for a future install.", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES;

    signal_quit();
    std::thread::sleep(std::time::Duration::from_millis(1500));

    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs};
    for folder in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        if let Some(dir) = known_folder(folder) {
            let _ = std::fs::remove_file(dir.join("Padloom.lnk"));
        }
    }
    let _ = set_launch_at_startup(false);
    unregister_file_type();
    unsafe {
        let k = wide(UNINSTALL_KEY);
        RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr());
    }
    if wipe_data {
        let _ = std::fs::remove_dir_all(crate::storage::root());
    }

    // The running exe can't delete itself; a detached shell removes the folder once this process exits.
    let dir = install_dir();
    if is_installed_copy() && dir.ends_with("Programs\\Padloom") {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd")
            .raw_arg(format!("/C ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display()))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    if !quiet {
        message_box("Padloom was uninstalled.", MB_OK | MB_ICONINFORMATION);
    }
    0
}

pub fn open_folder(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}
