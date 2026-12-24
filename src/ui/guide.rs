//! Step-by-step setup for the virtual controller, written for the controller that's connected.

use super::theme::*;
use crate::model::ControllerKind;
use eframe::egui;

/// Where the person is in setup, used to tick off finished steps.
pub struct Progress {
    pub vigem: bool,
    pub hidhide: bool,
    pub running: bool,
    pub hidden: bool,
    pub ps4_output: bool,
    /// A game that's running right now, if any.
    pub game: Option<String>,
}

fn step(ui: &mut egui::Ui, n: usize, done: bool, title: &str, body: &str) {
    ui.horizontal_top(|ui| {
        // A filled badge: the step number, or a drawn tick once it's done (the font has no tick glyph).
        let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        let c = rect.center();
        let p = ui.painter();
        if done {
            p.circle_filled(c, 9.0, pal().teal.gamma_multiply(0.22));
            let tick = vec![c + egui::vec2(-4.0, 0.2), c + egui::vec2(-1.2, 3.0), c + egui::vec2(4.2, -3.2)];
            p.add(egui::Shape::line(tick, egui::Stroke::new(1.8_f32, pal().teal)));
        } else {
            p.circle_filled(c, 9.0, pal().accent.gamma_multiply(0.22));
            p.text(c, egui::Align2::CENTER_CENTER, ts(n.to_string()), egui::FontId::proportional(11.0), pal().accent);
        }
        ui.vertical(|ui| {
            ui.label(rt(title).size(13.0).color(if done { pal().muted } else { pal().text }));
            if !body.is_empty() {
                ui.label(rt(body).size(12.0).color(pal().faint));
            }
        });
    });
    ui.add_space(4.0);
}

/// Draws the guide. `kind` is the connected controller, if any.
pub fn virtual_guide(ui: &mut egui::Ui, kind: Option<ControllerKind>, p: &Progress) {
    let name = match kind {
        Some(ControllerKind::PlayStation) => "DualSense",
        Some(ControllerKind::PlayStation4) => "DualShock 4",
        Some(ControllerKind::Nintendo) => "Switch Pro controller",
        Some(ControllerKind::Xbox) => "Xbox controller",
        None => "controller",
    };
    let name = crate::lang::tr(name);
    let playstation = matches!(kind, Some(ControllerKind::PlayStation | ControllerKind::PlayStation4));
    let shows_as = if playstation && p.ps4_output { "a PS4 controller" } else { "an Xbox 360 controller" };
    let shows_as = crate::lang::tr(shows_as);
    let header = match kind {
        Some(_) => tf!("Setup guide for your {name}"),
        None => "Setup guide".to_string(),
    };
    egui::CollapsingHeader::new(rt(header).size(13.0).color(pal().text))
        .id_salt("virtual_guide")
        .default_open(!(p.running && p.hidden))
        .show(ui, |ui| {
            if kind.is_none() {
                ui.label(rt("Connect a controller to see the steps for it.").size(12.0).color(pal().muted));
                ui.add_space(4.0);
            }
            let mut n = 0;
            let mut next = || {
                n += 1;
                n
            };
            step(
                ui,
                next(),
                p.vigem,
                "Install ViGEmBus",
                "Lets Padloom create the virtual controller. There's nothing to set up afterwards: just let the installer finish, and restart your PC if it asks.",
            );
            step(
                ui,
                next(),
                p.hidhide,
                "Install HidHide",
                "Hides your real controller from games so they only see the virtual one. Padloom sets it up for you. Don't open HidHide's own app: while it's open, Padloom can't change anything.",
            );
            step(ui, next(), p.running, "Turn on Virtual controller", &tf!("Your {name} will show up in games as {shows_as}."));
            let replug = match kind {
                Some(ControllerKind::Xbox) => "Unplug it and plug it back in. On the wireless adapter, pull the adapter out and back in. On Bluetooth, hold the Xbox button to turn it off, then turn it on again.",
                Some(ControllerKind::Nintendo) => "Unplug it and plug it back in. On Bluetooth, press the small sync button to turn it off, then press Home to reconnect.",
                Some(_) => "Unplug it and plug it back in. On Bluetooth, hold the PS button for 10 seconds to turn it off, then press it again.",
                None => "Unplug it and plug it back in, or turn it off and on if it's wireless.",
            };
            let replug = crate::lang::tr(replug);
            step(ui, next(), p.hidden, &tf!("Reconnect your {name} once"), &tf!("HidHide only hides a controller after it reconnects. {replug}"));
            match kind {
                Some(ControllerKind::PlayStation | ControllerKind::PlayStation4) => {
                    step(
                        ui,
                        next(),
                        false,
                        "Close other PlayStation controller tools",
                        "Apps like DS4Windows or DSX also convert or hide the controller. Close them, and turn off PlayStation controller support in your game launcher, so the controller isn't handled twice.",
                    );
                    let tip = if p.ps4_output {
                        "Games show PlayStation buttons. If a game ignores the controller, turn off \"PlayStation controllers as PS4\" to use Xbox instead."
                    } else {
                        "Games show Xbox buttons. Turn on \"PlayStation controllers as PS4\" for PlayStation buttons."
                    };
                    step(ui, next(), false, "Check the button prompts", tip);
                }
                Some(ControllerKind::Nintendo) => {
                    step(
                        ui,
                        next(),
                        false,
                        "Turn off Switch Pro support in your game launcher",
                        "Otherwise the launcher may also read the controller and double up presses.",
                    );
                    step(
                        ui,
                        next(),
                        false,
                        "Expect Xbox positions",
                        "Buttons follow their position, not their label: the bottom button (B on your controller) is A in games, and the right button (A) is B.",
                    );
                }
                Some(ControllerKind::Xbox) => {
                    step(
                        ui,
                        next(),
                        false,
                        "Make sure hiding worked",
                        "Every game sees Xbox controllers, so without hiding you'd get two. If presses double up, reconnect the controller again.",
                    );
                }
                None => {}
            }
            match &p.game {
                Some(g) => step(
                    ui,
                    next(),
                    false,
                    &tf!("Restart {g}"),
                    &tf!("{g} is open. Games only look for controllers when they start, so close it and open it again to pick up the virtual one."),
                ),
                None => step(
                    ui,
                    next(),
                    false,
                    "Open your game",
                    "Start it after the steps above. Games only look for controllers when they start, so if one was already open, restart it.",
                ),
            }
            step(ui, next(), false, "Test it", "Open a game or Windows' \"Set up USB game controllers\" (joy.cpl). Only one controller should be listed, and turbo buttons should flicker on and off.");
        });
}
