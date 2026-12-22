//! System tray icon and menu. Handlers run on the UI thread's message loop, so they work while the window is hidden.

use crate::engine::Shared;
use crate::{icon, platform, storage};
use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub struct Tray {
    _icon: TrayIcon,
    enabled: CheckMenuItem,
    last_enabled: Option<bool>,
}

impl Tray {
    pub fn sync_enabled(&mut self, enabled: bool) {
        if self.last_enabled != Some(enabled) {
            self.enabled.set_checked(enabled);
            self.last_enabled = Some(enabled);
        }
    }
}

pub fn create(shared: Arc<Shared>, hwnd: Arc<AtomicIsize>, ctx: egui::Context) -> Result<Tray, String> {
    let enabled_now = shared.config().enabled;
    let open = MenuItem::with_id("open", crate::lang::tr("Open Padloom"), true, None);
    let enabled = CheckMenuItem::with_id("enabled", crate::lang::tr("Mapping enabled"), true, enabled_now, None);
    let quit = MenuItem::with_id("quit", crate::lang::tr("Quit"), true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &enabled, &PredefinedMenuItem::separator(), &quit]).map_err(|e| e.to_string())?;

    let rgba = icon::render(32);
    let ico = tray_icon::Icon::from_rgba(rgba, 32, 32).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_tooltip(crate::APP_NAME)
        .with_icon(ico)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())?;

    {
        let hwnd = hwnd.clone();
        let ctx = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            let show = matches!(
                ev,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } | TrayIconEvent::DoubleClick { .. }
            );
            if show {
                platform::show_window(hwnd.load(Ordering::Relaxed));
                ctx.request_repaint();
            }
        }));
    }
    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| match ev.id.0.as_str() {
        "open" => {
            platform::show_window(hwnd.load(Ordering::Relaxed));
            ctx.request_repaint();
        }
        "enabled" => {
            let mut c = shared.config();
            c.enabled = !c.enabled;
            let _ = storage::save_config(&c);
            shared.set_config(c);
            ctx.request_repaint();
        }
        "quit" => crate::shutdown_and_exit(&shared),
        _ => {}
    }));

    Ok(Tray { _icon: tray, enabled, last_enabled: Some(enabled_now) })
}
