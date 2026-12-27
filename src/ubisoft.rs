//! Signing in to the Ubisoft account that people send a friend request to when they claim a
//! profile. Padloom's maker does that once, on the Admin page.
//!
//! Ubisoft only takes an email and a password from its own sign-in page: a check for programs turns
//! everything else away. So that page is opened here, in a window of its own, and whoever signs in
//! deals with Ubisoft alone. Padloom never sees the email, the password or a two-step code.
//!
//! What the page keeps for "Keep me logged in" is all that is read from it. That goes to padloom.app,
//! which reads the account's friend requests with it from then on, whether or not this PC is on
//! (worker/ubisoft.js). Nothing of it stays on this PC.

use crate::platform::wide;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{take_pwstr, CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, ExecuteScriptCompletedHandler};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND as WebHwnd, RECT as WebRect};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Where Ubisoft's sign-in page is. Only a page from here is ever read.
const HOME: &str = "https://connect.ubisoft.com";
/// What Ubisoft gives is only good for the application id it was asked for with, so worker/ubisoft.js has the same.
const APP: &str = "4391c956-8943-48eb-8859-07b0778f47b9";
/// The window's size at 100 %: room for the page and for the pictures its check may show.
const SIZE: [i32; 2] = [520, 760];
/// How often the page is looked at, in milliseconds.
const LOOK: u32 = 250;

const UNSHOWN: &str = "Couldn't open Ubisoft's sign-in page. Try again.";
const NO_BROWSER: &str = "Padloom needs Microsoft Edge WebView2 to show Ubisoft's sign-in page. It comes with Windows 11 and with Microsoft Edge.";

/// What is opened, and where. The tests open something else.
struct Page {
    url: String,
    home: String,
    /// Left, top, width and height, without getting in front of anything.
    quietly: Option<[i32; 4]>,
}

/// Opens the page and waits until someone has signed in: what padloom.app is to be given, or
/// nothing where they closed the window.
pub fn sign_in() -> Result<Option<Value>, &'static str> {
    open(Page { url: format!("{HOME}/login?appId={APP}&lang=en-US"), home: HOME.into(), quietly: None })
}

/// Asks a page what it keeps of having signed in. The page writes both at once.
fn question(home: &str) -> String {
    format!(
        "(()=>{{if(location.origin!=={})return null;const r=k=>{{try{{return JSON.parse(localStorage.getItem(k))}}catch{{return null}}}},l=r('PRODloginData'),m=r('PRODrememberMe');\
         return{{lasting:m&&m.rememberMeTicket,ticket:l&&l.ticket,session:l&&l.sessionId}}}})()",
        json!(home)
    )
}

/// What padloom.app is given for that. The lasting one, or without "Keep me logged in" the one that
/// has to be renewed every few hours.
fn given(kept: &Value) -> Option<Value> {
    let text = |k: &str| kept[k].as_str().filter(|t| !t.is_empty());
    match (text("lasting"), text("ticket"), text("session")) {
        (Some(lasting), ..) => Some(json!({ "do": "ubisoft", "remember": lasting })),
        (None, Some(ticket), Some(session)) => Some(json!({ "do": "ubisoft", "ticket": ticket, "session": session })),
        _ => None,
    }
}

/// Whether an address is of the page that signs people in, and the name of where it is.
fn place(url: &str, home: &str) -> (bool, String) {
    let host = url.split_once("://").map_or("", |(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""));
    (url.strip_prefix(home).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#'])), host.to_string())
}

thread_local! {
    /// The browser in this thread's window, for the window to keep it as large as itself.
    static SHOWN: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
}

fn fit(hwnd: HWND) {
    let shown = SHOWN.with(|s| s.borrow().clone());
    if let Some(shown) = shown {
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            GetClientRect(hwnd, &mut r);
            let _ = shown.SetBounds(WebRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom });
        }
    }
}

unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_SIZE => fit(hwnd),
            WM_MOVE => {
                if let Some(shown) = SHOWN.with(|s| s.borrow().clone()) {
                    let _ = shown.NotifyParentWindowPositionChanged();
                }
            }
            WM_SETFOCUS => {
                if let Some(shown) = SHOWN.with(|s| s.borrow().clone()) {
                    let _ = shown.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_DPICHANGED => {
                let r = &*(l as *const RECT);
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
    }
    0
}

/// In the middle of Padloom's own window, and all of it on that screen.
fn middle() -> [i32; 4] {
    unsafe {
        let main = crate::platform::find_main_window() as HWND;
        let mut over: RECT = std::mem::zeroed();
        let mut screen = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        GetMonitorInfoW(MonitorFromWindow(main, MONITOR_DEFAULTTOPRIMARY), &mut screen);
        let work = screen.rcWork;
        if main.is_null() || IsIconic(main) != 0 || GetWindowRect(main, &mut over) == 0 {
            over = work;
        }
        let dpi = if main.is_null() { 96 } else { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(main).max(96) } as i32;
        let [w, h] = [(SIZE[0] * dpi / 96).min(work.right - work.left), (SIZE[1] * dpi / 96).min(work.bottom - work.top)];
        let at = |from: i32, to: i32, size: i32, low: i32, high: i32| ((from + to - size) / 2).clamp(low, high - size);
        [at(over.left, over.right, w, work.left, work.right), at(over.top, over.bottom, h, work.top, work.bottom), w, h]
    }
}

/// A folder the browser wants while it runs. It keeps nothing there that says who signed in, and it
/// goes when the browser has.
struct Folder(PathBuf);

impl Folder {
    const NAME: &str = "padloom-ubisoft-";

    fn new() -> Self {
        // One that couldn't go the last time, because Padloom was closed first.
        for left in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            if left.file_name().to_string_lossy().starts_with(Self::NAME) {
                let _ = std::fs::remove_dir_all(left.path());
            }
        }
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        Folder(std::env::temp_dir().join(format!("{}{}-{since}", Self::NAME, std::process::id())))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let folder = std::mem::take(&mut self.0);
        // The browser takes a moment to end, and one that was still starting makes the folder anew.
        std::thread::spawn(move || {
            for _ in 0..40 {
                let _ = std::fs::remove_dir_all(&folder);
                std::thread::sleep(Duration::from_millis(250));
            }
        });
    }
}

/// What the browser gives once it is ready, or why it didn't.
type Soon<T> = Rc<RefCell<Option<windows::core::Result<T>>>>;

/// Goes on with this thread's messages until something has come. Where the window is closed in the
/// meantime it is still waited for, though not for long, so that the browser can be ended properly.
unsafe fn until<T>(soon: &Soon<T>) -> Option<windows::core::Result<T>> {
    unsafe {
        // So that there is always a next message.
        let tick = SetTimer(std::ptr::null_mut(), 0, 100, None);
        let mut closed: Option<Instant> = None;
        let mut msg: MSG = std::mem::zeroed();
        let got = loop {
            let come = soon.borrow_mut().take();
            if come.is_some() || closed.is_some_and(|at| at.elapsed().as_secs() >= 10) {
                break come;
            }
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                closed.get_or_insert_with(Instant::now);
            }
        };
        KillTimer(std::ptr::null_mut(), tick);
        if closed.is_some() {
            PostQuitMessage(0);
        }
        got
    }
}

/// Starts the browser in a window. It is a private one, which forgets everything once it is closed.
unsafe fn browser(hwnd: HWND, folder: &Path) -> Option<ICoreWebView2Controller> {
    unsafe {
        let soon: Soon<Option<ICoreWebView2Environment>> = Rc::default();
        let to = soon.clone();
        let then = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |how, environment| {
            *to.borrow_mut() = Some(how.map(|()| environment));
            Ok(())
        }));
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &HSTRING::from(folder), None, &then).ok()?;
        let environment = until(&soon)?.ok()??.cast::<ICoreWebView2Environment10>().ok()?;
        let private = environment.CreateCoreWebView2ControllerOptions().ok()?;
        private.SetIsInPrivateModeEnabled(true).ok()?;

        let soon: Soon<Option<ICoreWebView2Controller>> = Rc::default();
        let to = soon.clone();
        let then = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |how, controller| {
            *to.borrow_mut() = Some(how.map(|()| controller));
            Ok(())
        }));
        environment.CreateCoreWebView2ControllerWithOptions(WebHwnd(hwnd), &private, &then).ok()?;
        until(&soon)?.ok()?
    }
}

/// Whether there is a browser to show the page with.
fn has_browser() -> bool {
    let mut version = PWSTR::null();
    unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }.is_ok() && !take_pwstr(version).is_empty()
}

fn open(page: Page) -> Result<Option<Value>, &'static str> {
    if !has_browser() {
        return Err(NO_BROWSER);
    }
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let class = wide("PadloomUbisoft");
        let module = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: module, lpszClassName: class.as_ptr(), hIcon: LoadIconW(module, 1 as _), hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW), hbrBackground: CreateSolidBrush(0x0D0D0D), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let [x, y, w, h] = page.quietly.unwrap_or_else(middle);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("Sign in to Ubisoft").as_ptr(), WS_OVERLAPPEDWINDOW, x, y, w, h, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null());
        if hwnd.is_null() {
            CoUninitialize();
            return Err(UNSHOWN);
        }
        let dark = 1i32;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const i32 as *const _, 4);
        ShowWindow(hwnd, if page.quietly.is_some() { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if page.quietly.is_none() {
            SetForegroundWindow(hwnd);
        }
        let folder = Folder::new();
        let got = match browser(hwnd, &folder.0) {
            Some(shown) => {
                SHOWN.with(|s| *s.borrow_mut() = Some(shown.clone()));
                fit(hwnd);
                let got = wait(hwnd, &shown, &page);
                SHOWN.with(|s| *s.borrow_mut() = None);
                let _ = shown.Close();
                got
            }
            // They closed the window before there was anything in it.
            None if IsWindow(hwnd) == 0 => Ok(None),
            None => Err(UNSHOWN),
        };
        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
        UnregisterClassW(class.as_ptr(), module);
        DeleteObject(wc.hbrBackground);
        CoUninitialize();
        got
    }
}

/// Shows the page and looks at it until it keeps something, or the window is closed.
unsafe fn wait(hwnd: HWND, shown: &ICoreWebView2Controller, page: &Page) -> Result<Option<Value>, &'static str> {
    unsafe {
        let web = shown.CoreWebView2().map_err(|_| UNSHOWN)?;
        web.Navigate(&HSTRING::from(&page.url)).map_err(|_| UNSHOWN)?;
        if page.quietly.is_none() {
            let _ = shown.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
        let ask = HSTRING::from(question(&page.home));
        let kept: Rc<RefCell<Option<Value>>> = Rc::default();
        let (mut at, mut back) = (String::new(), 0);
        SetTimer(hwnd, 1, LOOK, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if msg.message != WM_TIMER || msg.hwnd != hwnd {
                continue;
            }
            if let Some(given) = kept.borrow_mut().take() {
                return Ok(Some(given));
            }
            let mut url = PWSTR::null();
            let url = web.Source(&mut url).map(|()| take_pwstr(url)).unwrap_or_default();
            let (home, host) = place(&url, &page.home);
            // Whose page it is, so that nobody has to guess where they type their password.
            if host != at && !host.is_empty() {
                SetWindowTextW(hwnd, wide(&format!("Sign in to Ubisoft \u{2013} {host}")).as_ptr());
                at = host.clone();
            }
            if home {
                let to = kept.clone();
                let _ = web.ExecuteScript(&ask, &ExecuteScriptCompletedHandler::create(Box::new(move |how, said| {
                    if how.is_ok() && let Some(given) = serde_json::from_str::<Value>(&said).ok().as_ref().and_then(given) {
                        *to.borrow_mut() = Some(given);
                    }
                    Ok(())
                })));
            } else if back < 2 && host.ends_with(".ubisoft.com") {
                // Signed in and sent on to another page of Ubisoft's before it was looked at.
                back += 1;
                let _ = web.Navigate(&HSTRING::from(&page.url));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn what_the_page_keeps_is_understood() {
        let all = json!({ "lasting": "r", "ticket": "t", "session": "s" });
        assert_eq!(given(&all), Some(json!({ "do": "ubisoft", "remember": "r" })));
        // Without "Keep me logged in" there is only the short one.
        assert_eq!(given(&json!({ "lasting": null, "ticket": "t", "session": "s" })), Some(json!({ "do": "ubisoft", "ticket": "t", "session": "s" })));
        // Not signed in yet, or halfway, with a two-step code to come.
        for not in [json!({ "lasting": null, "ticket": null, "session": null }), json!({ "lasting": "", "ticket": null, "session": "s" }), json!({ "ticket": "t" }), Value::Null] {
            assert_eq!(given(&not), None);
        }
    }

    #[test]
    fn only_ubisofts_own_page_is_read() {
        for (url, home, host) in [
            ("https://connect.ubisoft.com/login?appId=x", true, "connect.ubisoft.com"),
            ("https://connect.ubisoft.com", true, "connect.ubisoft.com"),
            ("https://www.ubisoft.com/en-us/", false, "www.ubisoft.com"),
            ("https://connect.ubisoft.com.example.test/login", false, "connect.ubisoft.com.example.test"),
            ("https://connect.ubisoft.com@example.test/", false, "connect.ubisoft.com@example.test"),
            ("http://connect.ubisoft.com/login", false, "connect.ubisoft.com"),
            ("about:blank", false, ""),
        ] {
            assert_eq!(place(url, HOME), (home, host.to_string()), "{url}");
        }
    }

    /// A page on this PC that keeps what Ubisoft's does, half a second after it was opened.
    fn pretend() -> String {
        let on = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", on.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in on.incoming() {
                let mut c = c.unwrap();
                let _ = c.read(&mut [0; 4096]);
                let page = "<body style='background:#0d0d0d;color:#fff'>A pretend sign-in page<script>setTimeout(()=>{localStorage.setItem('PRODloginData',JSON.stringify({ticket:'short',sessionId:'s',rememberMeTicket:''}));localStorage.setItem('PRODrememberMe',JSON.stringify({rememberMeTicket:'lasting'}))},500)</script>";
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
            }
        });
        at
    }

    fn quietly() -> Option<[i32; 4]> {
        let at = std::env::var("PADLOOM_TEST_WINDOW").expect("PADLOOM_TEST_WINDOW: left,top,width,height");
        let mut at = at.split(',').map(|n| n.parse().unwrap());
        Some(std::array::from_fn(|_| at.next().unwrap()))
    }

    /// Opens a page as the Admin page does, each on a thread of its own.
    fn opened(url: String, home: &str) -> Result<Option<Value>, &'static str> {
        let page = Page { url, home: home.into(), quietly: quietly() };
        std::thread::spawn(|| open(page)).join().unwrap()
    }

    /// Closes the window after a while, as someone would.
    fn close_after(ms: u64) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            unsafe { PostMessageW(FindWindowW(wide("PadloomUbisoft").as_ptr(), std::ptr::null()), WM_CLOSE, 0, 0) };
        });
    }

    #[test]
    #[ignore = "opens a window"]
    fn the_window_gives_what_the_page_keeps() {
        let at = pretend();
        assert_eq!(opened(format!("{at}/login"), &at), Ok(Some(json!({ "do": "ubisoft", "remember": "lasting" }))));
        // The same kept by a page that isn't Ubisoft's is left alone, and closing the window ends it.
        close_after(4000);
        assert_eq!(opened(pretend(), HOME), Ok(None));
        // So does closing it at once, however far the browser has come.
        for ms in [60, 150, 300, 600] {
            close_after(ms);
            assert_eq!(opened(pretend(), HOME), Ok(None), "{ms}");
        }
        // And nothing of it is left lying about.
        std::thread::sleep(Duration::from_secs(5));
        assert_eq!(std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with(Folder::NAME)).count(), 0);
    }

    /// Ubisoft's real page, for looking at.
    #[test]
    #[ignore = "opens a window"]
    fn ubisofts_page_is_shown() {
        close_after(14_000);
        assert_eq!(opened(format!("{HOME}/login?appId={APP}&lang=en-US"), HOME), Ok(None));
    }
}
