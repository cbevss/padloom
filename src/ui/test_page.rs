//! Test page: what the controller sends beside what games receive, stick health checks (drift,
//! roundness, how often it reports), and counts of how the controller has been used.

use super::theme::*;
use super::App;
use crate::engine::Status;
use crate::health::{self, Wear};
use crate::mapping::PadSnapshot;
use crate::model::{Btn, Config, ControllerKind, Side};
use eframe::egui::{self, Color32, Rounding, Stroke, pos2, vec2};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Tester,
    Health,
    Usage,
}

/// Directions a stick's reach is kept for.
const SPOKES: usize = 48;
/// How long the drift check watches the resting sticks.
const DRIFT_SECS: f32 = 3.0;

/// What the health checks remember between frames.
#[derive(Clone)]
struct Checks {
    /// Furthest each stick has reached in each direction.
    reach: [[f32; SPOKES]; 2],
    /// The drift check under way: when it began and the furthest each stick has rested from centre.
    drift: Option<(Instant, [f32; 2])>,
    /// The last drift check's answer.
    rest: Option<[f32; 2]>,
}

impl Default for Checks {
    fn default() -> Self {
        Self { reach: [[0.0; SPOKES]; 2], drift: None, rest: None }
    }
}

/// Dev aid: with PADLOOM_SNAPSHOT_TEST set, a made-up controller and made-up counts, for pictures.
fn made_up() -> Option<(health::Live, health::Usage)> {
    #[cfg(debug_assertions)]
    if std::env::var("PADLOOM_SNAPSHOT_TEST").is_ok() {
        let mut real = PadSnapshot { sticks: [[0.42, 0.31], [-0.08, 0.02]], triggers: [0.0, 0.74], ..Default::default() };
        real.buttons[Btn::X.index()] = true;
        real.buttons[Btn::RB.index()] = true;
        let mut sent = real;
        sent.buttons[Btn::X.index()] = false;
        let live = health::Live { real: Some(real), sent: Some(sent), keys: [0x4F, 0x10].into_iter().collect(), rate: 248.0, kind: "DualSense" };
        let mut u = health::Usage { since: "2026-11-02".into(), presses: 184_302, ..Default::default() };
        for (i, b) in Btn::ALL.iter().enumerate() {
            u.buttons.insert(format!("{b:?}"), 31_000 / (i as u64 + 1) + 37 * i as u64);
        }
        u.buttons.insert("RightTrigger".into(), 22_410);
        for (name, secs) in [("Rocket League", 92_300), ("Rainbow Six Siege", 61_200), ("Forza Horizon 5", 18_400), ("Elden Ring", 7_300)] {
            u.games.insert(name.into(), secs);
        }
        for d in 1..=23u64 {
            u.days.insert(format!("2026-12-{d:02}"), 1_200 + (d * 7_919) % 9_000);
        }
        return Some((live, u));
    }
    None
}

fn first_tab() -> Tab {
    // Dev aid: PADLOOM_SNAPSHOT_TEST=health|usage opens the page on that tab.
    #[cfg(debug_assertions)]
    match std::env::var("PADLOOM_SNAPSHOT_TEST").as_deref() {
        Ok("health") => return Tab::Health,
        Ok("usage") => return Tab::Usage,
        _ => {}
    }
    Tab::Tester
}

/// 3h 12m, 12m or 40s.
pub(super) fn span(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, secs / 60 % 60)
    } else if secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

/// A stick: its circle, the dead zone ring if given, the reach it has shown, and where it is now.
fn stick_view(ui: &mut egui::Ui, size: f32, at: [f32; 2], reach: Option<&[f32; SPOKES]>, ring: Option<f32>, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let (c, r) = (rect.center(), size / 2.0 - 6.0);
    p.circle(c, r, pal().inset, Stroke::new(1.0_f32, pal().border));
    p.line_segment([c - vec2(r, 0.0), c + vec2(r, 0.0)], Stroke::new(1.0_f32, pal().border));
    p.line_segment([c - vec2(0.0, r), c + vec2(0.0, r)], Stroke::new(1.0_f32, pal().border));
    if let Some(ring) = ring {
        p.circle_stroke(c, r * ring, Stroke::new(1.0_f32, pal().danger.gamma_multiply(0.7)));
    }
    if let Some(reach) = reach.filter(|r| r.iter().any(|v| *v > 0.05)) {
        let pts: Vec<egui::Pos2> = (0..SPOKES)
            .map(|i| {
                let a = i as f32 / SPOKES as f32 * std::f32::consts::TAU;
                c + vec2(a.cos(), -a.sin()) * r * reach[i].min(1.2)
            })
            .collect();
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.5_f32, colour.gamma_multiply(0.6))));
    }
    let dot = c + vec2(at[0], -at[1]) * r;
    p.line_segment([c, dot], Stroke::new(1.0_f32, colour.gamma_multiply(0.5)));
    p.circle_filled(dot, 5.0, colour);
}

fn bar(ui: &mut egui::Ui, w: f32, part: f32, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 8.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, Rounding::same(4.0), pal().inset);
    let mut fill = rect;
    fill.set_width(rect.width() * part.clamp(0.0, 1.0));
    p.rect_filled(fill, Rounding::same(4.0), colour);
}

/// One side of the tester: sticks, triggers and every button, lit when pressed.
fn pad_panel(ui: &mut egui::Ui, snap: &PadSnapshot, kind: ControllerKind, colour: Color32) {
    ui.horizontal(|ui| {
        for side in 0..2 {
            ui.vertical(|ui| {
                stick_view(ui, 120.0, snap.sticks[side], None, None, colour);
                ui.label(rt(format!("{:+.2}  {:+.2}", snap.sticks[side][0], snap.sticks[side][1])).monospace().size(11.5).color(pal().muted));
            });
        }
        ui.add_space(8.0);
        ui.vertical(|ui| {
            for (i, side) in [Side::Left, Side::Right].into_iter().enumerate() {
                ui.label(rt(format!("{}  {:.0}%", kind.trigger_label(side), snap.triggers[i] * 100.0)).size(12.0).color(pal().muted));
                bar(ui, 130.0, snap.triggers[i], colour);
                ui.add_space(4.0);
            }
        });
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for b in Btn::ALL {
            let on = snap.buttons[b.index()];
            let name = kind.label(b);
            if name.is_empty() {
                continue;
            }
            let text = rt(name).size(12.0).color(if on { pal().on_accent } else { pal().muted });
            ui.add(egui::Button::new(tx(text)).fill(if on { colour } else { pal().inset }).stroke(Stroke::NONE).rounding(Rounding::same(6.0)).sense(egui::Sense::hover()));
        }
    });
}

impl App {
    pub(super) fn test_page(&mut self, ctx: &egui::Context, cfg: &mut Config, status: &Status) {
        let tab_id = egui::Id::new("test-tab");
        let checks_id = egui::Id::new("test-checks");
        let mut tab: Tab = ctx.data(|d| d.get_temp(tab_id)).unwrap_or_else(first_tab);
        let mut checks: Checks = ctx.data(|d| d.get_temp(checks_id)).unwrap_or_default();
        if made_up().is_some() && checks.rest.is_none() {
            checks.rest = Some([0.012, 0.085]);
            for i in 0..SPOKES {
                checks.reach[0][i] = 1.0;
                checks.reach[1][i] = if (8..14).contains(&i) { 0.86 } else { 0.99 };
            }
        }
        let live = made_up().map_or_else(health::live, |m| m.0);
        let kind = status.pads.first().map_or(cfg.last_kind, |p| p.kind);

        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Test", cfg);
            segmented(ui, &mut tab, &[(Tab::Tester, "What games see"), (Tab::Health, "Stick health"), (Tab::Usage, "Usage")]);
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match tab {
                Tab::Tester => tester(ui, cfg, &live, kind),
                Tab::Health => health_tab(ui, cfg, &live, &mut checks),
                Tab::Usage => usage_tab(ui, cfg, kind),
            });
        });
        // Live readings: keep drawing while the page is open.
        ctx.request_repaint_after(Duration::from_millis(16));
        ctx.data_mut(|d| {
            d.insert_temp(tab_id, tab);
            d.insert_temp(checks_id, checks);
        });
    }
}

/// One of two columns side by side.
fn col(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui)) {
    f(ui)
}

fn no_pad(ui: &mut egui::Ui) {
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(rt("No controller connected. Plug one in or pair it, and its readings show up here.").color(pal().faint));
    });
}

fn tester(ui: &mut egui::Ui, cfg: &Config, live: &health::Live, kind: ControllerKind) {
    ui.label(rt("On the left is what your controller itself reports. On the right is what a game receives once Padloom's rebinds have been applied. If a game does something you didn't expect, the right side shows why.").size(12.0).color(pal().muted));
    ui.add_space(8.0);
    let Some(real) = live.real else {
        no_pad(ui);
        return;
    };
    ui.columns(2, |cols| {
        col(&mut cols[0], |ui| {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Your controller sends");
                pad_panel(ui, &real, kind, pal().accent);
            });
        });
        col(&mut cols[1], |ui| {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Games receive");
                match &live.sent {
                    Some(sent) => pad_panel(ui, sent, kind, pal().teal),
                    None => {
                        ui.label(rt("The virtual controller is off, so games see the controller exactly as it is on the left, with the keys below pressed on top of it. Turn the virtual controller on to hide rebound buttons from games.").size(12.0).color(pal().muted));
                    }
                }
                ui.add_space(8.0);
                ui.label(rt("Keys and mouse buttons Padloom is holding").size(12.0).color(pal().muted));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                    if live.keys.is_empty() {
                        ui.label(rt("None right now").size(12.0).color(pal().faint));
                    }
                    for vk in &live.keys {
                        ui.add(egui::Button::new(egui::RichText::new(crate::keys::name(*vk)).size(12.0).color(pal().on_accent)).fill(pal().teal).stroke(Stroke::NONE).rounding(Rounding::same(6.0)).sense(egui::Sense::hover()));
                    }
                });
            });
        });
    });
    if !cfg.enabled {
        ui.add_space(6.0);
        ui.label(rt("Mapping is off, so nothing is being rebound right now.").size(12.0).color(pal().teal));
    }
}

fn health_tab(ui: &mut egui::Ui, cfg: &Config, live: &health::Live, checks: &mut Checks) {
    ui.label(rt("Checks for the things that wear out: sticks that no longer rest in the middle, sticks that no longer reach all the way round, and a connection that reports less often than it should.").size(12.0).color(pal().muted));
    ui.add_space(8.0);
    let Some(real) = live.real else {
        no_pad(ui);
        return;
    };
    // Reach: the furthest the stick has been in each direction.
    for side in 0..2 {
        let [x, y] = real.sticks[side];
        let far = health::offset([x, y]);
        if far > 0.3 {
            let spoke = ((y.atan2(x).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * SPOKES as f32).round() as usize) % SPOKES;
            checks.reach[side][spoke] = checks.reach[side][spoke].max(far);
        }
    }
    // Drift: the furthest each stick strays while it is left alone.
    let mut left = None;
    if let Some((began, worst)) = &mut checks.drift {
        for side in 0..2 {
            worst[side] = worst[side].max(health::offset(real.sticks[side]));
        }
        let gone = began.elapsed().as_secs_f32();
        if gone >= DRIFT_SECS {
            checks.rest = Some(*worst);
            checks.drift = None;
        } else {
            left = Some(DRIFT_SECS - gone);
        }
    }

    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, "Drift");
        ui.horizontal(|ui| {
            match left {
                Some(t) => {
                    ui.add_enabled(false, primary_button("Checking…"));
                    ui.label(rt(tf!("Hands off both sticks: {:.0} seconds left", t.ceil())).color(pal().teal));
                }
                None => {
                    if ui.add(primary_button("Check for drift")).on_hover_text(tx("Let go of both sticks first. It watches them for three seconds")).clicked() {
                        checks.drift = Some((Instant::now(), [0.0; 2]));
                    }
                    ui.label(rt("Let go of both sticks, then press it. A stick that rests away from the middle is drifting.").size(12.0).color(pal().muted));
                }
            }
        });
        if !cfg.raw_sticks {
            ui.label(rt("For the truest reading, switch on Turn off Padloom dead zone in the controller's options first: with it off, small movement near the middle is already filtered out before it gets here.").size(12.0).color(pal().faint));
        }
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            for (side, name) in ["Left stick", "Right stick"].into_iter().enumerate() {
                ui.vertical(|ui| {
                    ui.label(rt(name).family(semibold()));
                    let ring = checks.rest.map(|r| health::dead_zone_for(r[side]) as f32 / 100.0);
                    stick_view(ui, 190.0, real.sticks[side], Some(&checks.reach[side]), ring, if side == 0 { pal().accent } else { pal().teal });
                    ui.label(rt(tf!("Now {:.1}% from the middle", health::offset(real.sticks[side]) * 100.0)).size(12.0).color(pal().muted));
                    if let Some(rest) = checks.rest {
                        let (text, colour) = match health::wear(rest[side]) {
                            Wear::Good => ("Rests in the middle: no drift", pal().teal),
                            Wear::Slight => ("Rests a little off the middle", pal().face_y),
                            Wear::Drifting => ("Drifting", pal().danger),
                        };
                        ui.label(rt(text).family(semibold()).color(colour));
                        ui.label(rt(tf!("Rested up to {:.1}% out. A dead zone of {}% hides it.", rest[side] * 100.0, health::dead_zone_for(rest[side]))).size(12.0).color(pal().muted));
                    }
                    match health::roundness(&checks.reach[side]) {
                        Some((mean, short)) => {
                            let fine = short < 0.08;
                            ui.label(rt(if fine { "Reaches all the way round" } else { "Falls short in places" }).family(semibold()).color(if fine { pal().teal } else { pal().face_y }));
                            ui.label(rt(tf!("Average reach {:.0}%, weakest direction {:.0}% short", mean * 100.0, short * 100.0)).size(12.0).color(pal().muted));
                        }
                        None => {
                            ui.label(rt("Roll the stick slowly round its edge to measure its reach.").size(12.0).color(pal().faint));
                        }
                    }
                });
                ui.add_space(24.0);
            }
        });
        ui.add_space(4.0);
        if ui.add(ghost_button("Start the measurements again")).clicked() {
            *checks = Checks::default();
        }
    });
    ui.add_space(8.0);
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, "How often it reports");
        if live.rate > 0.0 {
            ui.label(rt(tf!("About {:.0} times a second", live.rate)).size(20.0).family(semibold()).color(pal().text));
            ui.label(rt(tf!("That is a new reading every {:.1} ms.", 1000.0 / live.rate)).size(12.0).color(pal().muted));
        } else {
            ui.label(rt("Move a stick in circles for a second or two to measure it.").color(pal().faint));
        }
        ui.label(rt(tf!("Padloom reads the controller {} times a second (Settings), so the number can't go above that. A wired controller usually reports 250 to 1000 times a second and Bluetooth 60 to 250. Much less than that, or a number that jumps about, points to a weak connection.", cfg.poll_hz)).size(12.0).color(pal().muted));
    });
}

fn usage_tab(ui: &mut egui::Ui, cfg: &mut Config, kind: ControllerKind) {
    let u = made_up().map_or_else(health::usage, |m| m.1);
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        toggle_row(ui, "Count how the controller is used", "Presses of each button and time played, kept in a file on this PC. Nothing is sent anywhere", &mut cfg.usage_stats);
        let played: u64 = u.days.values().sum();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (value, label) in [(crate::tracker::count(u.presses as f64), "Presses"), (span(played), "With a controller in hand"), (u.days.len().to_string(), "Days played")] {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(value).size(24.0).family(semibold()).color(pal().text));
                    ui.label(rt(label).size(12.0).color(pal().muted));
                });
                ui.add_space(28.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(u != health::Usage::default(), ghost_button("Clear the counts")).clicked() {
                    health::clear_usage();
                }
            });
        });
        if !u.since.is_empty() {
            ui.label(rt(tf!("Counting since {}", u.since)).size(12.0).color(pal().faint));
        }
    });
    if u.presses == 0 && u.days.is_empty() {
        ui.add_space(8.0);
        ui.label(rt("Nothing counted yet. Play with a controller connected and the numbers fill in.").color(pal().faint));
        return;
    }
    ui.add_space(8.0);
    ui.columns(2, |cols| {
        col(&mut cols[0], |ui| {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Most pressed");
                let mut rows: Vec<(&String, &u64)> = u.buttons.iter().collect();
                rows.sort_by(|a, b| b.1.cmp(a.1));
                let top = rows.first().map_or(1, |r| *r.1).max(1);
                for (key, n) in rows.into_iter().take(12) {
                    let name = match key.as_str() {
                        "LeftTrigger" => kind.trigger_label(Side::Left).to_string(),
                        "RightTrigger" => kind.trigger_label(Side::Right).to_string(),
                        k => Btn::ALL.iter().find(|b| format!("{b:?}") == k).map_or_else(|| k.to_string(), |b| kind.label(*b).to_string()),
                    };
                    ui.horizontal(|ui| {
                        ui.add_sized([110.0, 18.0], egui::Label::new(rt(name).size(12.5)).truncate());
                        bar(ui, (ui.available_width() - 70.0).max(40.0), *n as f32 / top as f32, pal().accent);
                        ui.label(egui::RichText::new(crate::tracker::count(*n as f64)).monospace().size(12.0).color(pal().muted));
                    });
                }
            });
        });
        col(&mut cols[1], |ui| {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Time in each game");
                let mut rows: Vec<(&String, &u64)> = u.games.iter().collect();
                rows.sort_by(|a, b| b.1.cmp(a.1));
                if rows.is_empty() {
                    ui.label(rt("No game has been in front with a controller connected yet.").size(12.0).color(pal().faint));
                }
                let top = rows.first().map_or(1, |r| *r.1).max(1);
                for (name, secs) in rows.into_iter().take(12) {
                    ui.horizontal(|ui| {
                        ui.add_sized([150.0, 18.0], egui::Label::new(egui::RichText::new(name).size(12.5)).truncate());
                        bar(ui, (ui.available_width() - 80.0).max(40.0), *secs as f32 / top as f32, pal().teal);
                        ui.label(egui::RichText::new(span(*secs)).monospace().size(12.0).color(pal().muted));
                    });
                }
            });
        });
    });
    ui.add_space(8.0);
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        section_title(ui, "The last 30 days");
        let days: Vec<(&String, &u64)> = u.days.iter().rev().take(30).collect();
        let top = days.iter().map(|d| *d.1).max().unwrap_or(1).max(1);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 90.0), egui::Sense::hover());
        let p = ui.painter_at(rect);
        let slot = rect.width() / 30.0;
        for (i, (day, secs)) in days.iter().rev().enumerate() {
            let h = (**secs as f32 / top as f32) * (rect.height() - 16.0);
            let x = rect.left() + (30 - days.len() + i) as f32 * slot;
            let col = egui::Rect::from_min_max(pos2(x + 2.0, rect.bottom() - 14.0 - h.max(2.0)), pos2(x + slot - 2.0, rect.bottom() - 14.0));
            p.rect_filled(col, Rounding::same(3.0), pal().accent);
            if i == 0 || i + 1 == days.len() {
                p.text(pos2(col.center().x, rect.bottom()), egui::Align2::CENTER_BOTTOM, &day[5.min(day.len())..], egui::FontId::proportional(10.5), pal().faint);
            }
        }
        ui.label(rt(tf!("Longest day: {}", span(top))).size(12.0).color(pal().muted));
    });
}
