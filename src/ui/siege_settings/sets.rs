//! Whole sets of settings: the ones every Padloom has and one's own, kept under names, and given
//! to others as a file. `Cfg` does the keeping; nothing of an account is ever in one.

use super::super::theme::*;
use super::super::tracker_look::*;
use super::controls::{hair, headed, heading, said_row, ring, sheet};
use super::{Sure, Ui};
use crate::platform;
use crate::siege::cfg::{Cfg, STARTERS};
use eframe::egui::{self, Align, Layout, vec2};

/// A name that is being written: for a new set, or for the one in use.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Naming {
    New(String),
    Again(String),
}

fn about(name: &str) -> &'static str {
    match name {
        "Default" => "As Padloom comes.",
        "Competitive" => "Nothing moves, solid panels, the report goes by itself.",
        "Minimal" => "Small and short: only what matters most.",
        "Detailed" => "More columns and longer lists.",
        "Streaming" => "Streamer mode on, no messages.",
        _ => "",
    }
}

fn is_built_in(name: &str) -> bool {
    STARTERS.contains(&name)
}

/// The name of a set, the ones every Padloom has in the language that is shown.
pub(super) fn said(name: &str) -> String {
    if is_built_in(name) { ts(name) } else { name.to_string() }
}

/// Takes one of the player's own sets away, whether it is the one in use or not.
pub(super) fn delete(c: &mut Cfg, name: &str) {
    if name == c.active {
        c.delete();
    } else if !is_built_in(name) {
        c.saved.retain(|s| s.name != name);
    }
}

/// A set's name as one of a file.
fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' }).collect();
    format!("{}.padloom-siege", if safe.trim().is_empty() { "Siege" } else { safe.trim() })
}

/// Reads a set out of a file. Anything that isn't one changes nothing.
fn bring_in(c: &mut Cfg, path: &std::path::Path) -> Result<String, String> {
    // Far larger than any set: not even read.
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 1 << 20) {
        return Err(tr("This isn't a set of Padloom's Siege settings.").to_string());
    }
    let words = std::fs::read(path).map_err(|_| tr("The file couldn't be read.").to_string())?;
    let words = String::from_utf8_lossy(&words);
    c.import(words.trim_start_matches('\u{feff}')).map_err(|why| tr(why).to_string())
}

pub(super) fn show(ui: &mut egui::Ui, c: &mut Cfg, st: &mut Ui, owner: isize) {
    heading(ui, "The set in use");
    sheet(ui, |ui| {
        ui.add_space(4.0);
        said_row(ui, &said(&c.active), if c.is_own() { "One of your own. What you change is kept in it." } else { "One every Padloom has. What you change is kept in it, and can be reset." }, 0.0, |_| {});
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let r = ui.add(primary_button("New set from these settings"));
            ring(ui, &r, 9.0);
            if r.clicked() {
                st.naming = Some(Naming::New(String::new()));
            }
            let button = |ui: &mut egui::Ui, name: &str, tip: &str| {
                let r = ui.add(ghost_button(name));
                ring(ui, &r, 9.0);
                r.on_hover_text(tx(tip)).clicked()
            };
            if button(ui, "Duplicate", "The same settings again under another name, to change without losing these.") {
                let name = c.add(&c.active.clone());
                st.say(tf!("{} is in use now", name), false);
            }
            if c.is_own() && button(ui, "Rename", "Give this set another name.") {
                st.naming = Some(Naming::Again(c.active.clone()));
            }
            if button(ui, "Export to a file…", "To give to somebody else, or to keep. Nothing of your account is in it.") && let Some(to) = platform::save_siege_dialog(owner, &file_name(&c.active)) {
                match std::fs::write(&to, c.export()) {
                    Ok(()) => st.say(tr("The set was written to the file"), false),
                    Err(_) => st.say(tr("The file couldn't be written."), true),
                }
            }
            if c.is_own() && button(ui, "Delete", "Take this set away.") {
                st.sure = Some(Sure::Set(c.active.clone()));
            }
        });
        naming(ui, c, st);
        ui.add_space(12.0);
    });
    headed(ui, "All sets", |ui| {
        let r = ui.add(ghost_button("Import from a file…"));
        ring(ui, &r, 9.0);
        if r.clicked()
            && let Some(from) = platform::open_siege_dialog(owner)
        {
            match bring_in(c, &from) {
                Ok(name) => st.say(tf!("{} was imported and is in use now", name), false),
                Err(why) => st.say(why, true),
            }
        }
    });
    sheet(ui, |ui| {
        for (n, name) in c.names().into_iter().enumerate() {
            if n > 0 {
                hair(ui);
            }
            let own = !is_built_in(&name);
            let on = name == c.active;
            said_row(ui, &said(&name), if own { "One of your own." } else { about(&name) }, 130.0, |ui| {
                if on {
                    chip(ui, tr("In use"), accent());
                } else {
                    let r = ui.add(ghost_button("Use"));
                    ring(ui, &r, 9.0);
                    if r.clicked() {
                        c.switch(&name);
                        st.naming = None;
                    }
                    if own && super::controls::link(ui, "Delete") {
                        st.sure = Some(Sure::Set(name.clone()));
                    }
                }
            });
        }
    });
}

/// The field for a name, while one is wanted.
fn naming(ui: &mut egui::Ui, c: &mut Cfg, st: &mut Ui) {
    let Some(mut naming) = st.naming.take() else { return };
    let (new, text) = match &mut naming {
        Naming::New(t) => (true, t),
        Naming::Again(t) => (false, t),
    };
    ui.add_space(12.0);
    ui.label(plain(tr(if new { "A new set with the settings as they are now" } else { "Another name for this set" })).size(12.5).color(muted()));
    ui.add_space(4.0);
    let (mut done, mut stay) = (false, true);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let wide = (ui.available_width() - 220.0).clamp(120.0, 260.0);
            let field = ui.add(egui::TextEdit::singleline(text).char_limit(32).desired_width(wide).margin(egui::Margin::symmetric(10.0, 7.0)).hint_text(plain(tr("Name")).color(faint())));
            if text.is_empty() && !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ok = !text.trim().is_empty();
            let r = ui.add_enabled(ok, primary_button(if new { "Create" } else { "Rename" }));
            ring(ui, &r, 9.0);
            done = ok && (r.clicked() || enter);
            let r = ui.add(ghost_button("Cancel"));
            ring(ui, &r, 9.0);
            stay = !(r.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)));
        });
    });
    if done {
        if new {
            let name = c.add(text);
            st.say(tf!("{} is in use now", name), false);
        } else {
            c.rename(text);
        }
    } else if stay {
        st.naming = Some(naming);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_goes_out_to_a_file_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("padloom-siege-set-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Cfg::default();
        c.add("Evenings: with/friends");
        assert_eq!(file_name(&c.active), "Evenings_ with_friends.padloom-siege");
        c.looks.report.scale = 1.3;
        let file = dir.join(file_name(&c.active));
        std::fs::write(&file, c.export()).unwrap();
        let mut other = Cfg::default();
        assert_eq!(bring_in(&mut other, &file).as_deref(), Ok("Evenings: with/friends"));
        assert_eq!((other.looks.clone(), other.names().len()), (c.looks.clone(), STARTERS.len() + 1));
        // What isn't one, or isn't there, changes nothing.
        let was = other.clone();
        std::fs::write(&file, "{\"a\":1}").unwrap();
        assert!(bring_in(&mut other, &file).is_err() && bring_in(&mut other, &dir.join("none")).is_err());
        std::fs::write(&file, vec![b' '; (1 << 20) + 1]).unwrap();
        assert!(bring_in(&mut other, &file).is_err() && other == was);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_ones_own_sets_can_be_deleted() {
        let mut c = Cfg::default();
        c.add("One");
        c.add("Two");
        delete(&mut c, "One");
        assert_eq!((c.active.as_str(), c.names().len()), ("Two", STARTERS.len() + 1));
        delete(&mut c, "Minimal");
        delete(&mut c, "Two");
        assert_eq!((c.active.as_str(), c.names().len()), ("Default", STARTERS.len()));
        delete(&mut c, "Default");
        assert_eq!(c.names().len(), STARTERS.len());
    }
}
