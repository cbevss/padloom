//! The Clips page: switching clips on, how they are made, and the clips saved so far.

use super::theme::*;
use super::App;
use crate::clips::{self, Clip, Doing, join};
use crate::model::{ClipQuality, Config};
use eframe::egui::{self, RichText, Rounding, Stroke, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A clip's picture and length, once they have been read from its file.
struct Seen {
    info: join::Info,
    tex: Option<egui::TextureHandle>,
}

/// A cut being set up: the clip, and the stretch of it to keep, in seconds.
struct Cut {
    path: PathBuf,
    length: f32,
    from: f32,
    to: f32,
}

#[derive(Default)]
struct Page {
    clips: Vec<Clip>,
    listed: Option<(u64, Instant)>,
    seen: HashMap<PathBuf, Seen>,
    asked: Vec<PathBuf>,
    renaming: Option<(PathBuf, String)>,
    cut: Option<Cut>,
    note: Option<(String, bool)>,
}

static PAGE: Mutex<Option<Page>> = Mutex::new(None);
/// Clips whose picture is wanted, and the pictures made: width, height, dots.
static WANTED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static MADE: Mutex<Vec<(PathBuf, join::Info, usize, usize, Vec<u8>)>> = Mutex::new(Vec::new());
/// What a cut running in the background came to.
static CUT_DONE: Mutex<Option<Result<PathBuf, String>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads clips' lengths and pictures off the UI's thread, one after another.
fn picture_maker() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("padloom-clip-pictures".into()).spawn(|| {
            let _ = clips::video::start_media();
            loop {
                let next = lock(&WANTED).pop();
                let Some(path) = next else {
                    std::thread::sleep(Duration::from_millis(150));
                    continue;
                };
                let info = join::info(&path).unwrap_or_default();
                // A picture from a little way in, made small: the page shows many at once.
                let small = join::picture(&path, (info.length / 3).min(2 * clips::video::SECOND)).ok().and_then(|(w, h, rgba)| {
                    let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
                    let img = image::imageops::crop_imm(&img, 0, 0, info.w.min(w as u32).max(1), info.h.min(h as u32).max(1)).to_image();
                    let to_w = 400.min(img.width()).max(1);
                    let to_h = (img.height() as u64 * to_w as u64 / img.width().max(1) as u64).max(1) as u32;
                    let s = image::imageops::resize(&img, to_w, to_h, image::imageops::FilterType::Triangle);
                    Some((s.width() as usize, s.height() as usize, s.into_raw()))
                });
                let (w, h, rgba) = small.unwrap_or((0, 0, Vec::new()));
                lock(&MADE).push((path, info, w, h, rgba));
            }
        });
    });
}

fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1024.0) } else if mb >= 10.0 { format!("{mb:.0} MB") } else { format!("{mb:.1} MB") }
}

/// How long ago a clip was saved: "just now", "5 minutes ago", "3 days ago".
fn ago(t: std::time::SystemTime) -> String {
    let secs = t.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    let say = |n: u64, what: &str| format!("{n} {what}{} ago", if n == 1 { "" } else { "s" });
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => say(secs / 60, "minute"),
        3600..=86_399 => say(secs / 3600, "hour"),
        _ => say(secs / 86_400, "day"),
    }
}

/// A new name beside `path` that nothing has yet: "name.mp4", "name 2.mp4"…
fn free_name(dir: &Path, name: &str) -> PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{name}.mp4") } else { format!("{name} {n}.mp4") })).find(|p| !p.exists()).unwrap_or_else(|| dir.join(format!("{name}.mp4")))
}

impl App {
    pub(super) fn clips_page(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        // Dev aid: a snapshot shows made-up settings and no clips, unless PADLOOM_SNAPSHOT_CLIPS asks for the real folder.
        let snapshot = self.snapshot.is_some() && std::env::var("PADLOOM_SNAPSHOT_CLIPS").is_err();
        let mut demo = crate::model::ClipsCfg { enabled: true, ..Default::default() };
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal().bg).inner_margin(egui::Margin::symmetric(26.0, 20.0))).show(ctx, |ui| {
            self.header(ui, "Clips", cfg);
            ui.label(RichText::new("Padloom can record your game as you play and save the last stretch of it when you press a key. Clips stay on this PC, in your Videos folder.").size(12.0).color(pal().muted));
            ui.add_space(8.0);
            let state = if snapshot { clips::State::default() } else { clips::state() };
            let mut page = lock(&PAGE);
            let page = page.get_or_insert_with(Page::default);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let c = if self.snapshot.is_some() { &mut demo } else { &mut cfg.clips };
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    toggle_row(ui, "Record clips", "Off records nothing at all. On records only while a game is the window in front", &mut c.enabled);
                    if !c.enabled {
                        return;
                    }
                    let (text, col) = match (&state.trouble, state.doing) {
                        (Some(why), _) => (why.clone(), pal().danger),
                        (_, Doing::Recording) if state.long_since.is_some() => (format!("Recording {} in full: {} so far.", state.game.as_deref().unwrap_or("the game"), join::clock(state.long_since.map_or(0, |t| t.elapsed().as_secs() as i64 * clips::video::SECOND))), pal().face_y),
                        (_, Doing::Recording) => (format!("Recording {}. A clip saved now would hold the last {:.0} seconds.", state.game.as_deref().unwrap_or("the game"), state.ready), pal().teal),
                        (_, Doing::Paused) => (format!("{} is running but isn't in front, so nothing is being recorded.", state.game.as_deref().unwrap_or("A game")), pal().muted),
                        (_, Doing::NoGame) | (_, Doing::Off) => ("Waiting for a game to start.".to_string(), pal().muted),
                    };
                    ui.label(RichText::new(text).size(12.0).color(col));
                    ui.add_space(8.0);
                    setting_row(ui, "Save a clip", "A key or controller button that saves the last stretch of the game. During a recording in full it also saves that moment as a clip of its own", |ui| App::hotkey_chip(ui, egui::Id::new("clip-key-save"), &mut c.save_key));
                    setting_row(ui, "Record in full", "A key that starts a recording of everything from then on, and ends it", |ui| App::hotkey_chip(ui, egui::Id::new("clip-key-long"), &mut c.record_key));
                    toggle_row(ui, "Save a clip when I score", "When your side of the score goes up, the moment is saved a few seconds later. It uses the score Padloom already reads for Discord: from the game itself, or off the screen", &mut c.on_score);
                    setting_row(ui, "Clip length", "How much of the game a clip holds", |ui| {
                        segmented(ui, &mut c.seconds, &[(120, "2 min"), (60, "1 min"), (30, "30 s"), (15, "15 s")]);
                    });
                    setting_row(ui, "Size", "Smaller clips are lighter on the PC and on disk", |ui| {
                        segmented(ui, &mut c.max_height, &[(0, "Screen"), (1440, "1440p"), (1080, "1080p"), (720, "720p")]);
                    });
                    setting_row(ui, "Frames a second", "", |ui| {
                        segmented(ui, &mut c.fps, &[(60, "60"), (30, "30")]);
                    });
                    setting_row(ui, "Quality", "Higher looks better and makes bigger files", |ui| {
                        segmented(ui, &mut c.quality, &[(ClipQuality::High, "High"), (ClipQuality::Medium, "Medium"), (ClipQuality::Low, "Low")]);
                    });
                    toggle_row(ui, "Record the PC's sound", "Everything the PC plays: the game, and voice chat with it. Your own microphone is not recorded", &mut c.sound);
                    toggle_row(ui, "Play a sound when a clip is saved", "Windows' own notification sound", &mut c.beep);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let can = state.doing != Doing::Off && state.game.is_some() && !snapshot;
                        if ui.add_enabled(can, primary_button("Save a clip now")).clicked() {
                            clips::save();
                        }
                        if ui.add_enabled(can, ghost_button(if state.long_since.is_some() { "End the recording" } else { "Record in full" })).clicked() {
                            clips::toggle_long();
                        }
                        if let Some((path, when)) = &state.saved {
                            if when.elapsed() < Duration::from_secs(8) {
                                ui.label(RichText::new(format!("Saved {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).size(12.0).color(pal().teal));
                            }
                        }
                    });
                });
                ui.add_space(12.0);

                // The clips folder is read again when a clip is saved, and now and then besides.
                if !snapshot && page.listed.is_none_or(|(n, t)| n != state.changes || t.elapsed() > Duration::from_secs(3)) {
                    page.clips = clips::library();
                    page.listed = Some((state.changes, Instant::now()));
                    page.seen.retain(|p, _| page.clips.iter().any(|c| &c.path == p));
                    page.asked.retain(|p| page.clips.iter().any(|c| &c.path == p));
                }
                for (path, info, w, h, rgba) in lock(&MADE).drain(..) {
                    let tex = (w > 0).then(|| ui.ctx().load_texture(format!("clip:{}", path.display()), egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), egui::TextureOptions::LINEAR));
                    page.seen.insert(path, Seen { info, tex });
                }
                if let Some(done) = lock(&CUT_DONE).take() {
                    page.note = Some(match done {
                        Ok(p) => (format!("Saved {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), false),
                        Err(e) => (format!("The cut could not be saved: {e}"), true),
                    });
                    page.listed = None;
                }

                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        section_title(ui, "Your clips");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(ghost_button("Open the folder")).clicked() {
                                let _ = std::fs::create_dir_all(clips::folder());
                                crate::platform::open_folder(&clips::folder());
                            }
                            let total: u64 = page.clips.iter().map(|c| c.bytes).sum();
                            if !page.clips.is_empty() {
                                ui.label(RichText::new(format!("{} clip{}, {}", page.clips.len(), if page.clips.len() == 1 { "" } else { "s" }, megabytes(total))).size(12.0).color(pal().faint));
                            }
                        });
                    });
                    if let Some((text, bad)) = &page.note {
                        ui.label(RichText::new(text).size(12.0).color(if *bad { pal().danger } else { pal().teal }));
                    }
                    ui.add_space(6.0);
                    if let Some(cut) = &mut page.cut {
                        let mut close = false;
                        egui::Frame::none().fill(pal().card_hi).rounding(Rounding::same(8.0)).inner_margin(egui::Margin::same(12.0)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(format!("Cut {}", cut.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).family(semibold()));
                            ui.label(RichText::new("Keep the stretch between these two times. It is saved as a new clip; the one it is cut from stays. A cut begins on a whole second.").size(11.5).color(pal().faint));
                            ui.add_space(4.0);
                            ui.spacing_mut().slider_width = (ui.available_width() - 170.0).max(120.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("From").color(pal().muted));
                                ui.add(egui::Slider::new(&mut cut.from, 0.0..=(cut.length - 1.0).max(0.0)).step_by(1.0).suffix(" s"));
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("To    ").color(pal().muted));
                                ui.add(egui::Slider::new(&mut cut.to, 1.0f32.min(cut.length)..=cut.length).step_by(0.5).suffix(" s"));
                            });
                            cut.to = cut.to.max(cut.from + 1.0).min(cut.length);
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui.add(primary_button(&format!("Save the {:.0} seconds as a new clip", cut.to - cut.from))).clicked() {
                                    let s = clips::video::SECOND as f32;
                                    let part = join::Part { path: cut.path.clone(), from: (cut.from * s) as i64, to: (cut.to * s) as i64 };
                                    let name = format!("{} cut", cut.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                                    let out = free_name(cut.path.parent().unwrap_or(Path::new(".")), &name);
                                    let _ = std::thread::Builder::new().name("padloom-clip-cut".into()).spawn(move || {
                                        let _ = clips::video::start_media();
                                        let done = join::join(&[part], &out).map(|_| out.clone()).map_err(|e| {
                                            let _ = std::fs::remove_file(&out);
                                            e.message()
                                        });
                                        *lock(&CUT_DONE) = Some(done);
                                    });
                                    close = true;
                                }
                                if ui.add(ghost_button("Cancel")).clicked() {
                                    close = true;
                                }
                            });
                        });
                        if close {
                            page.cut = None;
                        }
                        ui.add_space(8.0);
                    }
                    if page.clips.is_empty() {
                        ui.label(RichText::new(if snapshot { "No clips yet." } else { "No clips yet. Switch clips on, play a game, and press your Save a clip key." }).color(pal().faint));
                        return;
                    }
                    picture_maker();
                    // As many across as fit, each at least 230 wide.
                    let gap = 12.0;
                    let across = ((ui.available_width() + gap) / (230.0 + gap)).floor().max(1.0) as usize;
                    let wide = ((ui.available_width() + gap) / across as f32 - gap).floor();
                    let clips_now = page.clips.clone();
                    for line in clips_now.chunks(across) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for clip in line {
                                ui.allocate_ui_with_layout(vec2(wide, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                    ui.set_width(wide);
                                    let (pic, resp) = ui.allocate_exact_size(vec2(wide, (wide * 9.0 / 16.0).round()), egui::Sense::click());
                                    let p = ui.painter_at(pic);
                                    p.rect_filled(pic, Rounding::same(8.0), pal().card_hi);
                                    match page.seen.get(&clip.path) {
                                        Some(Seen { tex: Some(tex), .. }) => {
                                            // The picture fills the frame, cut to fit rather than squeezed.
                                            let (tw, th) = (tex.size()[0] as f32, tex.size()[1] as f32);
                                            let want = pic.width() / pic.height();
                                            let uv = if tw / th > want { let k = want * th / tw; egui::Rect::from_min_max(egui::pos2(0.5 - k / 2.0, 0.0), egui::pos2(0.5 + k / 2.0, 1.0)) } else { let k = tw / th / want; egui::Rect::from_min_max(egui::pos2(0.0, 0.5 - k / 2.0), egui::pos2(1.0, 0.5 + k / 2.0)) };
                                            egui::Image::new(tex).uv(uv).rounding(Rounding::same(8.0)).paint_at(ui, pic);
                                        }
                                        Some(_) => {}
                                        None => {
                                            if !page.asked.contains(&clip.path) {
                                                page.asked.push(clip.path.clone());
                                                lock(&WANTED).push(clip.path.clone());
                                            }
                                            ui.ctx().request_repaint_after(Duration::from_millis(200));
                                        }
                                    }
                                    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                                    // A play mark over the picture, brighter under the pointer.
                                    let c = pic.center();
                                    p.circle_filled(c, 17.0, egui::Color32::from_black_alpha((110.0 + 90.0 * hover) as u8));
                                    p.add(egui::Shape::convex_polygon(vec![c + vec2(-5.0, -8.0), c + vec2(9.0, 0.0), c + vec2(-5.0, 8.0)], egui::Color32::WHITE, Stroke::NONE));
                                    if let Some(s) = page.seen.get(&clip.path).filter(|s| s.info.length > 0) {
                                        let text = join::clock(s.info.length);
                                        let tag = egui::Rect::from_min_size(pic.right_bottom() - vec2(44.0, 26.0), vec2(38.0, 20.0));
                                        p.rect_filled(tag, Rounding::same(5.0), egui::Color32::from_black_alpha(170));
                                        p.text(tag.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::new(11.5, semibold()), egui::Color32::WHITE);
                                    }
                                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Play it").clicked() {
                                        crate::platform::open_folder(&clip.path);
                                    }
                                    ui.add_space(4.0);
                                    if page.renaming.as_ref().is_some_and(|r| r.0 == clip.path) {
                                        let mut done = false;
                                        if let Some((_, name)) = &mut page.renaming {
                                            let r = ui.add(egui::TextEdit::singleline(name).desired_width(wide));
                                            done = r.lost_focus();
                                            if !r.has_focus() && !done {
                                                r.request_focus();
                                            }
                                        }
                                        if done {
                                            if let Some((from, name)) = page.renaming.take() {
                                                let name = clips::file_name(&name);
                                                if from.file_stem().is_some_and(|s| s.to_string_lossy() != name) {
                                                    let to = free_name(from.parent().unwrap_or(Path::new(".")), &name);
                                                    if std::fs::rename(&from, &to).is_err() {
                                                        page.note = Some(("That clip could not be renamed: it may be open in a player.".into(), true));
                                                    }
                                                    page.listed = None;
                                                }
                                            }
                                        }
                                    } else {
                                        ui.add(egui::Label::new(RichText::new(&clip.name).family(semibold()).size(12.5)).truncate());
                                    }
                                    ui.add(egui::Label::new(RichText::new(format!("{} · {}", megabytes(clip.bytes), ago(clip.modified))).size(11.5).color(pal().faint)).truncate());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if ui.add(ghost_button("Cut")).on_hover_text("Keep just part of it, as a new clip").clicked() {
                                            let length = page.seen.get(&clip.path).map_or(0.0, |s| s.info.length as f32 / clips::video::SECOND as f32);
                                            if length >= 2.0 {
                                                page.cut = Some(Cut { path: clip.path.clone(), length, from: 0.0, to: length });
                                            }
                                        }
                                        if ui.add(ghost_button("Rename")).clicked() {
                                            page.renaming = Some((clip.path.clone(), clip.name.clone()));
                                        }
                                        if ui.add(ghost_button("Show")).on_hover_text("Show it in its folder").clicked() {
                                            clips::reveal(&clip.path);
                                        }
                                        if ui.add(ghost_button("Delete")).on_hover_text("Moves it to the Recycle Bin").clicked() {
                                            if !clips::bin(&clip.path) {
                                                page.note = Some(("That clip could not be deleted: it may be open in a player.".into(), true));
                                            }
                                            page.listed = None;
                                        }
                                    });
                                });
                            }
                        });
                        ui.add_space(14.0);
                    }
                });
                // While recording, the line saying so keeps up with the clock.
                if state.doing == Doing::Recording {
                    ui.ctx().request_repaint_after(Duration::from_millis(500));
                }
            });
        });
    }
}
