//! The Controller page's Options: everything about the controller that isn't a button's mapping.

use super::*;

impl App {
    /// Draws the options. Returns whether the profile being edited changed.
    pub(super) fn controller_options(&mut self, ui: &mut egui::Ui, cfg: &mut Config) -> bool {
        let mut profile_changed = false;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Virtual controller");
            toggle_row(ui, "Virtual controller", "Games see a virtual controller. Unbound buttons pass through, as do rebinds set to send the button too, and turbo on an unbound button repeats that button", &mut cfg.virtual_pad);
            if cfg.virtual_pad {
                toggle_row(
                    ui,
                    "PlayStation controllers as PS4",
                    "DualSense and DualShock 4 show up as a virtual PS4 controller, so games show PlayStation buttons. Others show up as Xbox",
                    &mut cfg.virtual_ps4,
                );
                let progress = self.drivers.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if self.driver_status.is_none() || progress == crate::drivers::Progress::Done {
                    self.driver_status = Some(crate::drivers::status());
                    if progress == crate::drivers::Progress::Done {
                        *self.drivers.lock().unwrap_or_else(|e| e.into_inner()) = crate::drivers::Progress::Idle;
                        // Retry the driver now that it's installed.
                        self.shared.set_config(cfg.clone());
                    }
                }
                let (vigem, hidhide) = self.driver_status.unwrap_or_default();
                let (text, colour) = match (&self.shared.status().virt, vigem) {
                    (_, false) => ("The drivers aren't installed yet.", pal().danger),
                    (crate::engine::VirtState::NoDriver, true) => ("ViGEmBus is installed but not running. Restart your PC, then try again.", pal().danger),
                    (crate::engine::VirtState::On(0), _) => ("Ready. Connect a controller.", pal().muted),
                    (crate::engine::VirtState::On(_), _) if !hidhide => ("Running. Install HidHide too so games don't see your controller twice.", pal().muted),
                    (crate::engine::VirtState::On(_), _) => match &self.shared.status().hide {
                        crate::hidhide::HideState::Hidden(n) if *n > 0 => ("Running. Your real controller is hidden from games (replug it once if a game still sees it).", pal().muted),
                        crate::hidhide::HideState::Failed(_) => ("Running, but your real controller couldn't be hidden.", pal().danger),
                        crate::hidhide::HideState::Working => ("Running. Hiding your real controller…", pal().muted),
                        _ => ("Running.", pal().muted),
                    },
                    (crate::engine::VirtState::Off, _) => ("Starting…", pal().muted),
                };
                ui.label(rt(text).size(12.0).color(colour));
                if let crate::hidhide::HideState::Failed(e) = &self.shared.status().hide {
                    ui.label(rt(e).size(12.0).color(pal().faint));
                }
                ui.horizontal(|ui| {
                    match &progress {
                        crate::drivers::Progress::Working(m) => {
                            ui.spinner();
                            ui.label(rt(m).size(12.0).color(pal().muted));
                        }
                        _ if vigem && hidhide => {
                            ui.label(rt("ViGEmBus and HidHide are installed.").size(12.0).color(pal().faint));
                        }
                        _ => {
                            let missing = match (vigem, hidhide) {
                                (false, false) => "Install drivers",
                                (false, true) => "Install ViGEmBus",
                                _ => "Install HidHide",
                            };
                            if ui.button(tx(missing)).on_hover_text(tx("Downloads the official installers from GitHub and runs them. Windows asks once for admin permission.")).clicked() {
                                crate::drivers::install(self.drivers.clone(), ui.ctx().clone());
                            }
                            if let crate::drivers::Progress::Failed(e) = &progress {
                                ui.label(rt(e).size(12.0).color(pal().danger));
                            }
                        }
                    }
                });
            }
            {
                let st = self.shared.status();
                let (vigem, hidhide) = *self.driver_status.get_or_insert_with(crate::drivers::status);
                let progress = guide::Progress {
                    vigem,
                    hidhide,
                    running: cfg.virtual_pad && matches!(st.virt, crate::engine::VirtState::On(n) if n > 0),
                    hidden: matches!(st.hide, crate::hidhide::HideState::Hidden(n) if n > 0),
                    ps4_output: cfg.virtual_ps4,
                    game: crate::platform::running_game(),
                };
                ui.add_space(4.0);
                guide::virtual_guide(ui, st.pads.first().map(|p| p.kind), &progress);
            }
        });
        ui.add_space(12.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Sticks and timing");
            toggle_row(ui, "Turn off Padloom dead zone", "Sticks are read raw: no Padloom dead zone or filtering, only the controller's own", &mut cfg.raw_sticks);
            setting_row(ui, "Polling rate", "How often Padloom reads the controller", |ui| {
                segmented(ui, &mut cfg.poll_hz, &[(1000, "1000 Hz"), (500, "500 Hz"), (250, "250 Hz"), (125, "125 Hz")]);
            });
            setting_row(ui, "Wheel repeat", &tf!("How fast a button bound to the mouse wheel scrolls while held, in the {} profile", self.edit.name), |ui| {
                profile_changed |= ui.add(egui::Slider::new(&mut self.edit.wheel_rate, 1.0..=60.0).suffix(" notches/s").max_decimals(0)).changed();
            });
        });
        ui.add_space(12.0);
        profile_changed |= self.easy_card(ui);
        ui.add_space(12.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "On-screen keyboard");
            ui.add(egui::Label::new(rt("Type with the controller: in a chat box, a launcher or a login. It has the keys of your own keyboard layout, and nothing else sees the controller while it is up. Click the box you want to type in first.").size(12.0).color(pal().faint)).wrap());
            setting_row(ui, "Opens with", "In every profile. You can also put it on a button of one profile: add the action \"On-screen keyboard\" to it", |ui| {
                Self::hotkey_chip(ui, egui::Id::new("osk-key"), &mut cfg.keyboard_key);
            });
        });
        ui.add_space(12.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "PlayStation vibration and triggers");
            let h = &mut cfg.haptics;
            setting_row(ui, "Vibration intensity", "Vibration from games using the virtual controller", |ui| {
                if ui.add_enabled(h.vibration != Level::Off, ghost_button("Test")).clicked() {
                    self.shared.test_vibration.store(true, Ordering::Relaxed);
                }
                segmented(ui, &mut h.vibration, &[(Level::Strong, "Strong"), (Level::Medium, "Medium"), (Level::Weak, "Weak"), (Level::Off, "Off")]);
            });
            trigger_rows(ui, &mut h.triggers);
            if h.triggers != [TriggerFx::Off; 2] {
                setting_row(ui, "Trigger intensity", "How strong the L2 and R2 effects are", |ui| {
                    segmented(ui, &mut h.trigger_level, &[(Level::Strong, "Strong"), (Level::Medium, "Medium"), (Level::Weak, "Weak")]);
                });
            }
            let note = if cfg.virtual_pad {
                "Works over a cable or Bluetooth. Trigger effects need a DualSense. They come from Padloom: games can't send their own through the virtual controller."
            } else {
                "Works over a cable or Bluetooth. Trigger effects need a DualSense. Turn on Virtual controller above to get vibration from games here; with it off, games that support your controller handle it themselves."
            };
            ui.add(egui::Label::new(rt(note).size(12.0).color(pal().faint)).wrap());
            toggle_row(ui, "Pulse the light bar when the battery is low", "Red, while a controller's battery is at or under the level set on the Battery page. Over USB, with battery levels on", &mut cfg.haptics.low_pulse);
        });
        profile_changed
    }

    /// One-handed play, and buttons that need no holding, in the profile being edited. Returns
    /// whether anything changed.
    fn easy_card(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::model::Side;
        let kind = self.kind;
        let name = self.edit.name.clone();
        let easy = &mut self.edit.easy;
        let before = easy.clone();
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "One hand, and less holding");
            ui.add(egui::Label::new(rt(tf!("For the {name} profile, whatever it binds: keys, the virtual controller and the on-screen keyboard all follow.")).size(12.0).color(pal().faint)).wrap());
            setting_row(ui, "Play with", "One hand reaches everything: a click of its stick swaps the inputs it holds for the other side's", |ui| {
                if segmented(ui, &mut easy.hand, &[(Some(Side::Right), "Right hand"), (Some(Side::Left), "Left hand"), (None, "Both hands")]) && before.hand.is_none() {
                    // The two things nearly every game needs with one hand: to turn while
                    // walking, and to aim while pressing something else.
                    easy.steer = true;
                    if easy.latch.is_empty() {
                        easy.latch.push(PadTarget::LeftTrigger);
                    }
                }
            });
            if let Some(hand) = easy.hand {
                let b = |b: Btn| crate::lang::tr(kind.label(b)).to_string();
                let word = |t: &str| crate::lang::tr(t).to_string();
                let trigger = |s: Side| word(kind.trigger_label(s));
                let face = [Btn::Y, Btn::B, Btn::A, Btn::X].map(b).join(" ");
                // What each input at the left stands for once the sides are swapped; the other
                // way round for the right hand.
                let pairs = [(word("Left stick"), word("Right stick")), (word("D-pad"), face), (b(Btn::LB), b(Btn::RB)), (trigger(Side::Left), trigger(Side::Right)), (b(Btn::Back), b(Btn::Start))];
                egui::Frame::none().fill(pal().inset).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::symmetric(12.0, 9.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let how = if hand == Side::Left { "Click the left stick to swap sides, and again to swap back. For a click of the stick itself, hold it in for a moment. Swapped:" } else { "Click the right stick to swap sides, and again to swap back. For a click of the stick itself, hold it in for a moment. Swapped:" };
                    ui.add(egui::Label::new(rt(how).size(12.5).color(pal().muted)).wrap());
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(18.0, 4.0);
                        for (left, right) in pairs {
                            let (from, to) = if hand == Side::Left { (left, right) } else { (right, left) };
                            let mut job = egui::text::LayoutJob::default();
                            let mut put = |t: &str, color| job.append(t, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color, ..Default::default() });
                            put(&from, pal().muted);
                            put("  \u{2192}  ", pal().accent);
                            put(&to, pal().text);
                            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
                        }
                    });
                });
                toggle_row(ui, "Walk and turn with the one stick", "Forward and back moves you, to the sides turns you. Swapped, the stick looks around freely", &mut easy.steer);
            }
            setting_row(ui, "Press once instead of holding", "Pick the buttons that should stay down by themselves until you press them again: aiming, crouching or sprinting, say", |_| {});
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for t in PadTarget::all() {
                    // The click that swaps the sides has a job already.
                    if easy.hand.is_some_and(|h| t == PadTarget::Button(crate::easy::swap_button(h))) {
                        continue;
                    }
                    let on = easy.latch.contains(&t);
                    let text = rt(t.label(kind)).size(13.0).color(if on { pal().text } else { pal().muted });
                    if ui.add(egui::Button::new(text).fill(if on { pal().accent_dim } else { pal().inset }).stroke(Stroke::new(1.0_f32, if on { pal().accent } else { pal().border })).rounding(Rounding::same(7.0)).min_size(vec2(44.0, 30.0))).clicked() {
                        if on {
                            easy.latch.retain(|x| *x != t);
                        } else {
                            easy.latch.push(t);
                        }
                    }
                }
            });
            if !easy.latch.is_empty() {
                toggle_row(ui, "Let go after the next button", "Like sticky keys: the button comes up by itself once you have pressed another one with it", &mut easy.sticky);
            }
        });
        self.edit.easy != before
    }

    /// Motion aiming and the light bar's colour, for the configuration being edited. Returns
    /// whether anything changed.
    pub(super) fn controller_motion(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let kind = self.kind;
        let title = set_title(&self.edit.sets[self.edit_set].name, self.edit_set);
        let set = &mut self.edit.sets[self.edit_set];
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Motion aiming");
            let g = &mut set.gyro;
            changed |= toggle_row(ui, "Aim by moving the controller", &tf!("Turning the controller moves the mouse, in {title}. For PlayStation controllers, which have the sensor for it; pair it with a stick for big turns"), &mut g.enabled);
            if !g.enabled {
                return;
            }
            // The page watches the sensor too, so the meter below moves before you are in a game.
            crate::motion::want();
            setting_row(ui, "When", "Aiming all the time is tiring: most people aim only while a button is held", |ui| {
                changed |= segmented(ui, &mut g.when, &[(GyroWhen::UnlessHeld, "Unless held"), (GyroWhen::WhileHeld, "While held"), (GyroWhen::Always, "Always")]);
            });
            if g.when != GyroWhen::Always {
                setting_row(ui, "Button", if g.when == GyroWhen::WhileHeld { "Motion aims while this is held. It still does whatever else it is set to" } else { "Motion stops while this is held, so you can bring your hands back level" }, |ui| {
                    egui::ComboBox::from_id_salt("gyro-key").width(170.0).selected_text(tx(g.key.label(kind))).show_ui(ui, |ui| {
                        for k in GyroKey::all() {
                            changed |= ui.selectable_value(&mut g.key, k, tx(k.label(kind))).changed();
                        }
                    });
                });
            }
            setting_row(ui, "Sensitivity", "Mouse movement for each degree you turn the controller", |ui| {
                changed |= ui.add(egui::Slider::new(&mut g.sensitivity, 2.0..=200.0).logarithmic(true).max_decimals(0)).changed();
            });
            setting_row(ui, "Up and down", "As a share of side to side. Most people like it a little lower", |ui| {
                changed |= ui.add(egui::Slider::new(&mut g.vertical, 0.0..=1.5).max_decimals(2).suffix("×")).changed();
            });
            setting_row(ui, "Turn by", "Yaw is turning the controller flat on a table. Roll is tilting it like a steering wheel", |ui| {
                changed |= segmented(ui, &mut g.turn, &[(GyroTurn::Both, "Both"), (GyroTurn::Roll, "Roll"), (GyroTurn::Yaw, "Yaw")]);
            });
            setting_row(ui, "Steady hands", "Turning slower than this is damped, so a resting hand doesn't drift the aim", |ui| {
                changed |= ui.add(egui::Slider::new(&mut g.steady, 0.0..=5.0).max_decimals(1).suffix("°/s")).changed();
            });
            changed |= toggle_row(ui, "Invert side to side", "", &mut g.invert_x);
            changed |= toggle_row(ui, "Invert up and down", "", &mut g.invert_y);
            // What the sensor reads right now: a dot that moves with the controller.
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), egui::Sense::hover());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, Rounding::same(8.0), pal().inset);
            match crate::motion::speed() {
                Some([up, right, _]) => {
                    let c = rect.center();
                    p.hline(rect.left() + 10.0..=rect.right() - 10.0, c.y, Stroke::new(1.0_f32, pal().border));
                    p.vline(c.x, rect.top() + 8.0..=rect.bottom() - 8.0, Stroke::new(1.0_f32, pal().border));
                    let at = c + vec2((right / 200.0).clamp(-1.0, 1.0) * (rect.width() / 2.0 - 14.0), (-up / 200.0).clamp(-1.0, 1.0) * (rect.height() / 2.0 - 8.0));
                    p.circle_filled(at, 6.0, pal().teal);
                    p.text(rect.left_top() + vec2(10.0, 6.0), egui::Align2::LEFT_TOP, ts("The sensor, live: turn the controller"), egui::FontId::proportional(11.5), pal().faint);
                }
                None => {
                    p.text(rect.center(), egui::Align2::CENTER_CENTER, ts("No motion sensor is being read. Connect a DualSense or DualShock 4."), egui::FontId::proportional(12.0), pal().faint);
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        });
        ui.add_space(12.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Triggers");
            let mut on = set.trigger_fx.is_some();
            if toggle_row(ui, "Give this configuration its own trigger feel", &tf!("L2 and R2 push back or shake this way while {title} is in use: a gun trigger for one game, nothing for another. Off uses the effects on the Options tab. DualSense over USB"), &mut on) {
                set.trigger_fx = on.then_some([TriggerFx::Off, TriggerFx::Click]);
                changed = true;
            }
            if let Some(fx) = &mut set.trigger_fx {
                changed |= trigger_rows(ui, fx);
            }
        });
        ui.add_space(12.0);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section_title(ui, "Light bar");
            let mut on = set.light.is_some();
            if toggle_row(ui, "Give this configuration a colour", &tf!("The light bar shows it while {title} is in use, so a glance at the controller says which one you are on. PlayStation controllers, on a cable or Bluetooth. Off leaves the light as it is"), &mut on) {
                set.light = on.then_some([0x7C, 0x6C, 0xFF]);
                changed = true;
            }
            if let Some(colour) = &mut set.light {
                let fx = &mut set.light_fx;
                // The light bar as it will look, running the effect with made-up button presses,
                // sound and so on where the effect follows those.
                let t = ui.input(|i| i.time);
                let [r, g, b] = crate::lighting::colour_at(*colour, fx, t, &crate::lighting::Live::demo(t));
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), egui::Sense::hover());
                let strip = egui::Rect::from_center_size(bar.center(), vec2(bar.width().min(360.0), 8.0));
                for (grow, alpha) in [(9.0, 14), (6.0, 26), (3.0, 48)] {
                    ui.painter().rect_filled(strip.expand(grow), 4.0 + grow, Color32::from_rgba_unmultiplied(r, g, b, alpha));
                }
                ui.painter().rect_filled(strip, 4.0, Color32::from_rgb(r, g, b));
                if fx.mode != LightMode::Solid {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                }
                setting_row(ui, "Effect", fx.mode.hint(), |ui| {
                    egui::ComboBox::from_id_salt("light-effect").width(170.0).height(420.0).selected_text(tx(fx.mode.name())).show_ui(ui, |ui| {
                        for mode in LightMode::ALL {
                            changed |= ui.selectable_value(&mut fx.mode, mode, tx(mode.name())).on_hover_text(tx(mode.hint())).changed();
                        }
                    });
                });
                if !fx.mode.own_colours() {
                    setting_row(ui, "Colour", "Pick one, or click the square for any colour", |ui| changed |= colour_picks(ui, colour));
                }
                if fx.mode.two_colours() {
                    setting_row(ui, "Second colour", "The colour the effect moves to", |ui| changed |= colour_picks(ui, &mut fx.second));
                }
                if fx.mode.has_speed() {
                    setting_row(ui, "Speed", "How fast the effect runs", |ui| {
                        changed |= ui.add(egui::Slider::new(&mut fx.speed, 1..=10)).changed();
                    });
                }
                setting_row(ui, "Brightness", "How bright the light bar gets", |ui| {
                    changed |= ui.add(egui::Slider::new(&mut fx.brightness, 10..=100).suffix("%")).changed();
                });
                changed |= toggle_row(ui, "Player lights join in", "The five small lights under the DualSense's touchpad fill up as the light bar gets brighter and empty as it dims. Off shows the middle one, as usual", &mut fx.player_lights);
            }
        });
        changed
    }
}

/// A row of ready colours and a square that opens any colour. Laid out from the right, as
/// the controls of a setting row are. Returns whether the colour changed.
fn colour_picks(ui: &mut egui::Ui, colour: &mut [u8; 3]) -> bool {
    ui.spacing_mut().item_spacing.x = 4.0;
    let mut changed = ui.color_edit_button_srgb(colour).on_hover_text(tx("Any colour")).changed();
    for c in [[0xFF, 0xFF, 0xFF], [0xFF, 0x4D, 0xC4], [0xFF, 0x3B, 0x4E], [0xFF, 0x7A, 0x1E], [0xFF, 0xC0, 0x1E], [0x2E, 0xD0, 0x6E], [0x1F, 0xC8, 0xE0], [0x2E, 0x7B, 0xFF], [0x7C, 0x6C, 0xFF]] {
        let (r, resp) = ui.allocate_exact_size(vec2(CTL_H - 6.0, CTL_H - 4.0), egui::Sense::click());
        ui.painter().circle_filled(r.center(), 9.0, Color32::from_rgb(c[0], c[1], c[2]));
        if *colour == c {
            ui.painter().circle_stroke(r.center(), 12.0, Stroke::new(2.0_f32, pal().text));
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *colour = c;
            changed = true;
        }
    }
    changed
}

/// The two rows that choose what L2 and R2 feel like. Returns whether either changed.
fn trigger_rows(ui: &mut egui::Ui, fx: &mut [TriggerFx; 2]) -> bool {
    let mut changed = false;
    for (i, name) in ["L2 effect", "R2 effect"].into_iter().enumerate() {
        let text = match fx[i] {
            TriggerFx::Off => "Left to the game",
            TriggerFx::Resistance => "Steady push back",
            TriggerFx::Click => "Firm, then gives way like a gun trigger",
            TriggerFx::Buzz => "Shakes while you pull it",
            TriggerFx::Game => "Shakes along with the game's vibration",
        };
        setting_row(ui, name, text, |ui| {
            changed |= segmented(ui, &mut fx[i], &[(TriggerFx::Game, "Game"), (TriggerFx::Buzz, "Buzz"), (TriggerFx::Click, "Click"), (TriggerFx::Resistance, "Resistance"), (TriggerFx::Off, "Off")]);
        });
    }
    changed
}
