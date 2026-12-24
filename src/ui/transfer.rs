//! Profile import/export: the export options popup, both file formats, and files opened from Explorer.

use super::theme::*;
use super::{App, unique_name};
use crate::engine::Status;
use crate::model::*;
use crate::{amgp, bundle, platform, storage, updater};
use eframe::egui::{self, Color32, Rounding, Stroke, vec2};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format {
    Padloom,
    Amgp,
}

pub struct ExportDialog {
    pub profile: String,
    pub file_name: String,
    pub format: Format,
    pub include: bundle::Include,
}

impl ExportDialog {
    pub fn new(profile: &str) -> Self {
        Self { profile: profile.to_string(), file_name: profile.to_string(), format: Format::Padloom, include: bundle::Include { macros: true, button_setup: true, auto_rules: true } }
    }
}

impl App {
    fn profile_by_name(&self, name: &str) -> Option<Profile> {
        if name == self.edit.name {
            Some(self.edit.clone())
        } else {
            self.shared.profiles.lock().ok().and_then(|m| m.get(name).map(|p| (**p).clone()))
        }
    }

    pub(super) fn import_dialog(&mut self, cfg: &mut Config) {
        if let Some(path) = platform::open_profile_dialog(self.hwnd.load(Ordering::Relaxed)) {
            self.import_path(cfg, &path);
        }
    }

    /// Imports a .padloom or .amgp file and makes it the active profile.
    pub(super) fn import_path(&mut self, cfg: &mut Config, path: &Path) {
        let text = match std::fs::read(path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => return self.notify(tf!("Can't read {}: {e}", path.display()), true),
        };
        let names = self.profile_names();
        let is_padloom = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(bundle::EXTENSION)) || text.trim_start_matches('\u{feff}').trim_start().starts_with('{');
        if !is_padloom {
            return self.import_amgp_text(cfg, path, &text, &names);
        }
        self.import_padloom_text(cfg, &text);
    }

    /// Imports a share code from the clipboard: a profile somebody copied as one line of text.
    pub(super) fn import_code(&mut self, cfg: &mut Config) {
        let pasted = platform::clipboard_text().unwrap_or_default();
        match bundle::from_code(&pasted) {
            Some(text) => self.import_padloom_text(cfg, &text),
            None if pasted.trim().starts_with(bundle::CODE_PREFIX) => self.notify("That share code is damaged or cut short. Ask for it again.", true),
            None => self.notify("Copy a share code first: it starts with padloom:", true),
        }
    }

    /// Imports a profile from a .padloom file's text and makes it the active profile.
    pub(super) fn import_padloom_text(&mut self, cfg: &mut Config, text: &str) {
        let names = self.profile_names();
        let mut file = match bundle::parse(text) {
            Ok(f) => f,
            Err(e) => return self.notify(e, true),
        };
        let name = unique_name(&names, if file.profile.name.trim().is_empty() { "Imported" } else { file.profile.name.trim() });
        let old_name = std::mem::replace(&mut file.profile.name, name.clone());
        let mut notes: Vec<String> = Vec::new();
        // A profile from somebody else can start programs: that is said, so it gets looked at.
        let runs = bundle::programs_run(&file.profile);
        if runs > 0 {
            notes.push(tf!("{runs} action{} that start{} a program (look at {} before you use it)", if runs == 1 { "" } else { "s" }, if runs == 1 { "s" } else { "" }, if runs == 1 { "it" } else { "them" }));
        }
        let added = match self.shared.macros.lock() {
            Ok(mut lib) => bundle::merge_macros(&mut file, &mut lib),
            Err(_) => 0,
        };
        if added > 0 {
            self.mac.dirty = Some(Instant::now());
            notes.push(format!("{added} macro{}", if added == 1 { "" } else { "s" }));
        }
        if let Some(codes) = &file.button_setup {
            let mut n = 0;
            for (k, v) in codes {
                if !cfg.extra_codes.contains_key(k) {
                    cfg.extra_codes.insert(k.clone(), *v);
                    n += 1;
                }
            }
            if n > 0 {
                notes.push(tf!("{n} button setup entr{}", if n == 1 { "y" } else { "ies" }));
            }
        }
        let mut rules = 0;
        for r in &file.auto_rules {
            let exe = r.exe.to_lowercase();
            if !cfg.rules.iter().any(|x| x.exe.to_lowercase() == exe) {
                cfg.rules.push(AutoRule { exe: r.exe.clone(), profile: name.clone() });
                rules += 1;
            }
        }
        if rules > 0 {
            notes.push(tf!("{rules} auto-switch rule{}", if rules == 1 { "" } else { "s" }));
        }
        if let Err(e) = storage::save_profile(&file.profile) {
            return self.notify(tf!("Could not save: {e}"), true);
        }
        self.shared.put_profile(file.profile);
        self.switch_profile(cfg, &name);
        let renamed = if name != old_name { format!(" as {name}") } else { String::new() };
        if notes.is_empty() {
            self.notify(tf!("Imported {old_name}{renamed}"), false);
        } else {
            self.notify(tf!("Imported {old_name}{renamed} with {}", notes.join(", ")), false);
        }
    }

    fn import_amgp_text(&mut self, cfg: &mut Config, path: &Path, text: &str, names: &[String]) {
        let base = amgp::profile_name_from_path(path);
        // A Steam Input layout has a format of its own, and a DS4Windows profile is XML too: each
        // says so at the top.
        let read = if crate::steamcfg::looks_like(text) {
            let base = self.steam_name.take().or_else(|| crate::steamcfg::name_for(text, path)).unwrap_or(base);
            crate::steamcfg::import(text, &unique_name(names, &base))
        } else if crate::ds4win::looks_like(text) { crate::ds4win::import(text, &unique_name(names, &base)) } else { amgp::import(text, &unique_name(names, &base)) };
        match read {
            Ok(r) => {
                let name = r.profile.name.clone();
                let made_for = r.controller_name.as_deref().map(|c| tf!(" (made for {c})")).unwrap_or_default();
                if let Err(e) = storage::save_profile(&r.profile) {
                    return self.notify(tf!("Could not save: {e}"), true);
                }
                self.shared.put_profile(r.profile);
                self.switch_profile(cfg, &name);
                if r.warnings.is_empty() {
                    self.notify(tf!("Imported {name}{made_for}"), false);
                } else {
                    self.notify(tf!("Imported {name} with {} note(s): {}", r.warnings.len(), r.warnings.join("; ")), false);
                }
            }
            Err(e) => self.notify(e, true),
        }
    }

    /// Picks up a file double-clicked in Explorer (handed over by a second `--import` launch).
    pub(super) fn poll_pending_import(&mut self, cfg: &mut Config) {
        if self.snapshot.is_some() || self.import_checked.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        self.import_checked = Some(Instant::now());
        let pending = storage::pending_import_path();
        let Ok(text) = std::fs::read_to_string(&pending) else { return };
        let _ = std::fs::remove_file(&pending);
        let path = std::path::PathBuf::from(text.trim());
        if !path.as_os_str().is_empty() {
            self.page = super::Page::Profiles;
            self.import_path(cfg, &path);
        }
    }

    fn run_export(&mut self, d: &ExportDialog, cfg: &Config, status: &Status) {
        let Some(prof) = self.profile_by_name(&d.profile) else { return };
        let stem: String = d.file_name.trim().chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
        let stem = if stem.is_empty() { d.profile.clone() } else { stem };
        let owner = self.hwnd.load(Ordering::Relaxed);
        let lib = self.shared.macros.lock().map(|m| m.clone()).unwrap_or_default();
        let (path, text, warnings) = match d.format {
            Format::Padloom => {
                let Some(path) = platform::save_padloom_dialog(owner, &format!("{stem}.padloom")) else { return };
                (path, bundle::export(&prof, &lib, cfg, d.include, updater::current_version()), Vec::new())
            }
            Format::Amgp => {
                let Some(path) = platform::save_amgp_dialog(owner, &format!("{stem}.gamecontroller.amgp")) else { return };
                let ex = amgp::export(&prof, status.pads.first().map(|p| p.name.as_str()), &lib);
                (path, ex.xml, ex.warnings)
            }
        };
        match std::fs::write(&path, text) {
            Ok(()) if warnings.is_empty() => self.notify(tf!("Exported {}", path.display()), false),
            Ok(()) => self.notify(tf!("Exported with {} note(s): {}", warnings.len(), warnings.join("; ")), false),
            Err(e) => self.notify(tf!("Could not write file: {e}"), true),
        }
    }

    pub(super) fn export_dialog_ui(&mut self, ctx: &egui::Context, cfg: &Config, status: &Status) {
        let Some(mut d) = self.export_dlg.take() else { return };
        let Some(prof) = self.profile_by_name(&d.profile) else { return };
        let used = bundle::used_macro_names(&prof);
        let rules = cfg.rules.iter().filter(|r| r.profile == d.profile).count();
        let setup = cfg.extra_codes.len();

        // Dim the app behind the popup and swallow clicks on it.
        let screen = ctx.screen_rect();
        let mut close = egui::Area::new(egui::Id::new("export_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let r = ui.allocate_rect(screen, egui::Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                r.clicked()
            })
            .inner;
        let mut export = false;

        egui::Area::new(egui::Id::new("export_dialog")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            egui::Frame::none()
                .fill(pal().card)
                .stroke(Stroke::new(1.0_f32, pal().border))
                .rounding(Rounding::same(14.0))
                .inner_margin(egui::Margin::same(22.0))
                .shadow(egui::epaint::Shadow { offset: vec2(0.0, 12.0), blur: 40.0, spread: 0.0, color: Color32::from_black_alpha(140) })
                .show(ui, |ui| {
                    ui.set_width(520.0f32.min(ui.ctx().screen_rect().width() - 80.0));
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.horizontal(|ui| {
                        ui.label(rt("Export profile").size(20.0).family(super::theme::display()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::click());
                            let hot = resp.hovered();
                            if hot {
                                ui.painter().rect_filled(r, Rounding::same(7.0), pal().card_hi);
                            }
                            let (c, s) = (r.center(), Stroke::new(1.5_f32, if hot { pal().text } else { pal().muted }));
                            ui.painter().line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
                            ui.painter().line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], s);
                            if resp.on_hover_text(tx("Cancel")).clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.label(rt(&d.profile).color(pal().accent).family(semibold()));
                    ui.add_space(6.0);

                    ui.label(rt("Format").size(12.0).color(pal().muted));
                    segmented(ui, &mut d.format, &[(Format::Padloom, "Padloom (.padloom)"), (Format::Amgp, "AntiMicroX (.amgp)")]);
                    ui.label(
                        rt(match d.format {
                            Format::Padloom => "Keeps everything. Double-click the file to import it into Padloom.",
                            Format::Amgp => "Opens in AntiMicroX. Saved macros are written out in full, and anything AntiMicroX can't store is listed after exporting.",
                        })
                        .size(12.0)
                        .color(pal().faint),
                    );
                    ui.add_space(6.0);

                    if d.format == Format::Padloom {
                        // Only offer what this profile actually has.
                        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
                        if !used.is_empty() || setup > 0 || rules > 0 {
                            ui.label(rt("Include").size(12.0).color(pal().muted));
                        }
                        if !used.is_empty() {
                            toggle_row(ui, "Saved macros it uses", &plural(used.len(), "macro", "macros"), &mut d.include.macros);
                        }
                        if setup > 0 {
                            toggle_row(ui, "Button setup", &tf!("{} this PC learnt for your controller", plural(setup, "button", "buttons")), &mut d.include.button_setup);
                        }
                        if rules > 0 {
                            toggle_row(ui, "Auto-switch rules", &plural(rules, "rule", "rules"), &mut d.include.auto_rules);
                        }
                        ui.add_space(6.0);
                    }

                    ui.label(rt("File name").size(12.0).color(pal().muted));
                    ui.horizontal(|ui| {
                        let ext = match d.format {
                            Format::Padloom => ".padloom",
                            Format::Amgp => ".gamecontroller.amgp",
                        };
                        let w = ui.available_width() - ui.fonts(|f| f.layout_no_wrap(ext.into(), egui::FontId::proportional(14.0), pal().muted).size().x) - 8.0;
                        let r = ui.add(egui::TextEdit::singleline(&mut d.file_name).desired_width(w));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            export = true;
                        }
                        ui.label(rt(ext).color(pal().muted));
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(primary_button("Export…")).clicked() {
                                export = true;
                            }
                            if d.format == Format::Padloom && ui.add(ghost_button("Copy share code")).on_hover_text(tx("One line of text to paste to a friend. They choose Paste code on the Profiles page")).clicked() {
                                let lib = self.shared.macros.lock().map(|m| m.clone()).unwrap_or_default();
                                // A code is for somebody else: what this PC learnt and its own rules stay out.
                                let inc = bundle::Include { macros: d.include.macros, button_setup: false, auto_rules: false };
                                ui.ctx().copy_text(bundle::to_code(&bundle::export(&prof, &lib, cfg, inc, updater::current_version())));
                                self.notify(tf!("Copied a share code for {}", d.profile), false);
                                close = true;
                            }
                            if d.format == Format::Padloom && ui.add(ghost_button("Offer to the gallery")).on_hover_text(tx("Opens Padloom's GitHub page in your browser with this profile's share code filled in, for you to describe and submit. It needs a GitHub account, and nothing is sent until you press Submit there")).clicked() {
                                let lib = self.shared.macros.lock().map(|m| m.clone()).unwrap_or_default();
                                let inc = bundle::Include { macros: d.include.macros, button_setup: false, auto_rules: false };
                                let code = bundle::to_code(&bundle::export(&prof, &lib, cfg, inc, updater::current_version()));
                                ui.ctx().copy_text(code.clone());
                                platform::open_url(&crate::gallery::offer_url(&d.profile, &code));
                                self.notify("Opened the gallery offer in your browser. The share code is on your clipboard too.", false);
                                close = true;
                            }
                            if ui.add(ghost_button("Cancel")).clicked() {
                                close = true;
                            }
                        });
                    });
                });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if export {
            self.run_export(&d, cfg, status);
        } else if !close {
            self.export_dlg = Some(d);
        }
    }
}
