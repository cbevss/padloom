//! The Controller page's Overclocking: how many times a second Padloom reads the controller, next
//! to what the controller really sends.

use super::theme::{card, display, figures, lerp_color, pal, rt, section_title, semibold, tr};
use crate::health::{self, Live};
use crate::model::Config;
use eframe::egui::{self, vec2, Align2, FontId, Rounding, Sense, Stroke};
use std::time::Duration;

/// The speeds to choose from, with the time between two readings.
const SPEEDS: [(u32, &str, &str); 4] = [(125, "125 Hz", "every 8 ms"), (250, "250 Hz", "every 4 ms"), (500, "500 Hz", "every 2 ms"), (1000, "1000 Hz", "every 1 ms")];

/// What a controller that has sent `most` readings a second at best means for a speed of `hz`.
fn verdict(most: f32, hz: u32) -> Option<&'static str> {
    let share = most / hz as f32;
    match () {
        _ if most <= 0.0 => None,
        _ if share >= 0.8 && hz >= 1000 => Some("Your controller keeps up at the highest speed."),
        _ if share >= 0.8 => Some("Your controller keeps up with this. Try the next speed."),
        _ if share < 0.6 => Some("Your controller hasn't sent this many yet. If it stays that way while you move a stick quickly, a higher speed won't help. A cable is often faster than Bluetooth."),
        _ => None,
    }
}

fn speed(ui: &mut egui::Ui, on: bool, name: &str, every: &str, tag: Option<&str>) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name));
    let p = pal();
    let fill = if on { lerp_color(p.card_hi, p.accent, 0.16) } else if response.hovered() { p.card_hi } else { p.inset };
    let edge = if on || response.has_focus() { Stroke::new(1.5_f32, p.accent) } else { Stroke::new(1.0_f32, p.border) };
    ui.painter().rect(r, Rounding::same(10.0), fill, edge);
    let left = r.left_top() + vec2(14.0, 0.0);
    let say = |y: f32, text: &str, size: f32, font: egui::FontFamily, colour| {
        ui.painter().text(left + vec2(0.0, y), Align2::LEFT_CENTER, tr(text), FontId::new(size, font), colour);
    };
    say(28.0, name, 22.0, display(), if on { p.accent } else { p.text });
    say(52.0, every, 12.5, egui::FontFamily::Proportional, p.muted);
    if let Some(tag) = tag {
        say(73.0, tag, 12.0, semibold(), if on { p.text } else { p.faint });
    }
    response.clicked()
}

fn figure(ui: &mut egui::Ui, name: &str, value: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let text = if value > 0.0 { format!("{value:.0}") } else { "\u{2013}".into() };
        ui.label(egui::RichText::new(text).size(28.0).family(figures()).color(pal().text));
        ui.add(egui::Label::new(rt(name).size(12.0).color(pal().muted)).wrap());
    });
}

/// Draws the tab. The speed is the same in every profile, so only the settings change here.
pub(super) fn tab(ui: &mut egui::Ui, cfg: &mut Config, made_up: Option<Live>) {
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, "Controller overclocking");
        ui.add(egui::Label::new(rt("How many times a second Padloom reads your controller. The more often, the sooner a press or a stick movement gets to the game.").size(12.5).color(pal().muted)).wrap());
        ui.add_space(8.0);
        let usual = Config::default().poll_hz;
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.columns(SPEEDS.len(), |c| {
            for (ui, (hz, name, every)) in c.iter_mut().zip(SPEEDS) {
                let tag = if hz == usual { Some("Default") } else { (hz == 1000).then_some("Fastest") };
                if speed(ui, cfg.poll_hz == hz, name, every, tag) {
                    cfg.poll_hz = hz;
                }
            }
        });
        ui.add_space(6.0);
        ui.add(egui::Label::new(rt("Higher speeds use a little more of the processor. If a game starts to stutter, go one down.").size(12.0).color(pal().faint)).wrap());
    });
    ui.add_space(12.0);
    let live = made_up.unwrap_or_else(health::live);
    // The most it has sent since the speed was last changed or it was last unplugged.
    let id = egui::Id::new("overclock-most");
    let (hz, most) = ui.data(|d| d.get_temp::<(u32, f32)>(id)).filter(|(hz, _)| *hz == cfg.poll_hz && live.real.is_some()).unwrap_or((cfg.poll_hz, 0.0));
    let most = most.max(live.rate);
    ui.data_mut(|d| d.insert_temp(id, (hz, most)));
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, "Right now");
        if live.real.is_none() {
            ui.label(rt("No controller connected. Plug one in or pair it, and its readings show up here.").color(pal().faint));
        } else {
            ui.columns(3, |c| {
                figure(&mut c[0], "Times a second Padloom reads it", live.reads);
                figure(&mut c[1], "Times a second it sends something new", live.rate);
                figure(&mut c[2], "The most it has sent at this speed", most);
            });
            ui.add_space(6.0);
            match verdict(most, hz) {
                Some(text) => ui.add(egui::Label::new(rt(text).size(12.5).color(pal().text)).wrap()),
                None => ui.label(rt("Move a stick in circles for a second or two to measure it.").size(12.5).color(pal().text)),
            };
        }
        ui.add_space(4.0);
        ui.add(egui::Label::new(rt("This speeds up what goes through Padloom: keys, mouse movement and the virtual controller. It can't make a controller send more than it was built to, and games that read your controller themselves don't notice it.").size(12.0).color(pal().faint)).wrap());
    });
    // The readings move while the tab is open.
    ui.ctx().request_repaint_after(Duration::from_millis(100));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_speed_is_one_of_the_choices_and_stays_250() {
        assert_eq!(Config::default().poll_hz, 250);
        for (hz, name, every) in SPEEDS {
            assert_eq!((name, every), (format!("{hz} Hz").as_str(), format!("every {} ms", 1000 / hz).as_str()));
        }
    }

    #[test]
    fn a_controller_is_measured_against_the_speed_chosen() {
        assert_eq!(verdict(0.0, 250), None);
        assert!(verdict(246.0, 250).unwrap().contains("next speed"));
        assert!(verdict(960.0, 1000).unwrap().contains("highest"));
        assert!(verdict(250.0, 1000).unwrap().contains("won't help"));
        assert_eq!(verdict(700.0, 1000), None);
    }
}
