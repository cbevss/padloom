//! "What's new": the first time a new version runs, its release notes are shown once.

use super::theme::*;
use super::{App, chrome};
use crate::model::Config;
use crate::{platform, updater};
use eframe::egui::{self, Stroke, vec2};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The notes once they have arrived: the text, or None when they couldn't be fetched.
static NOTES: Mutex<Option<Option<String>>> = Mutex::new(None);
static ASKED: AtomicBool = AtomicBool::new(false);

/// Release notes as lines to show: one sentence each, so a paragraph reads as a list.
pub fn lines(notes: &str) -> Vec<String> {
    let mut out = Vec::new();
    for para in notes.lines().map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim()).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.contains("Full Changelog")) {
        let mut from = 0;
        let bytes = para.as_bytes();
        for i in 0..bytes.len() {
            // A sentence ends at ". " before a capital letter.
            if bytes[i] == b'.' && bytes.get(i + 1) == Some(&b' ') && bytes.get(i + 2).is_some_and(|c| c.is_ascii_uppercase()) {
                out.push(para[from..=i].trim().to_string());
                from = i + 2;
            }
        }
        if from < para.len() {
            out.push(para[from..].trim().to_string());
        }
    }
    out
}

fn fetch(ctx: egui::Context, version: String) {
    std::thread::spawn(move || {
        let url = format!("https://api.github.com/repos/{}/releases/tags/v{version}", updater::REPO);
        let body = updater::agent().ok().and_then(|a| a.get(&url).set("Accept", "application/vnd.github+json").call().ok()).and_then(|r| r.into_json::<serde_json::Value>().ok()).and_then(|v| v["body"].as_str().map(str::to_string)).filter(|b| !b.trim().is_empty());
        *NOTES.lock().unwrap_or_else(|e| e.into_inner()) = Some(body);
        ctx.request_repaint();
    });
}

impl App {
    pub(super) fn whats_new_ui(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let version = updater::current_version();
        // Dev aid: PADLOOM_SNAPSHOT_NEW=<notes> shows the popup with those notes.
        #[cfg(debug_assertions)]
        let made_up = std::env::var("PADLOOM_SNAPSHOT_NEW").ok();
        #[cfg(not(debug_assertions))]
        let made_up: Option<String> = None;
        if made_up.is_none() {
            if cfg.seen_version == version || self.snapshot.is_some() {
                return;
            }
            // A fresh install has nothing new to hear about, and neither does anyone still on the welcome.
            if !cfg.welcomed {
                if cfg.seen_version.is_empty() {
                    cfg.seen_version = version.to_string();
                }
                return;
            }
            if !ASKED.swap(true, Ordering::Relaxed) {
                fetch(ctx.clone(), version.to_string());
            }
        }
        let notes = made_up.map(Some).or_else(|| NOTES.lock().unwrap_or_else(|e| e.into_inner()).clone());
        let mut done = false;
        egui::Area::new(egui::Id::new("whats-new")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, chrome::TITLE_H / 2.0)).show(ctx, |ui| {
            card().stroke(Stroke::new(1.0_f32, pal().accent)).inner_margin(egui::Margin::same(24.0)).show(ui, |ui| {
                ui.set_width(460.0);
                ui.label(rt(tf!("What's new in Padloom {version}")).size(22.0).family(super::theme::display()).color(pal().text));
                ui.add_space(6.0);
                match &notes {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(rt("Getting the notes…").color(pal().muted));
                        });
                    }
                    Some(None) => {
                        ui.label(rt("The notes couldn't be fetched just now. They are on Padloom's releases page.").color(pal().muted));
                    }
                    Some(Some(text)) => {
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for line in lines(text) {
                                ui.horizontal_top(|ui| {
                                    ui.label(egui::RichText::new("•").color(pal().accent));
                                    ui.add(egui::Label::new(egui::RichText::new(line).color(pal().text)).wrap());
                                });
                            }
                        });
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(primary_button("Got it")).clicked() {
                        done = true;
                    }
                    if ui.add(ghost_button("All releases")).clicked() {
                        platform::open_url(&format!("https://github.com/{}/releases", updater::REPO));
                    }
                });
            });
        });
        if done {
            cfg.seen_version = version.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn notes_become_one_line_a_sentence() {
        let got = super::lines("Rebinds can send the button too. Rocket League is set up already, in overtime too.\n\n- A fix.\n**Full Changelog**: x");
        assert_eq!(got, ["Rebinds can send the button too.", "Rocket League is set up already, in overtime too.", "A fix."]);
    }
}
